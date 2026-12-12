mod e2ee;
use bandito_core::tombstones::{Tombstones, PATH as LOG};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use e2ee::Key;
pub(crate) mod events;
#[path = "cloud_storage.rs"]
pub(super) mod storage;

use super::{with_services, Result, Shared};
use bandito_cloud::{
    client::{CloudClient, Error, PushResult},
    model::{Device, Login, Me, Push, Register, SignedIn},
};
use bandito_core::{
    model::{Note, Topic, VaultSettings, VaultSnapshot},
    Vault, VaultFileGuard,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tauri::State;

const DEFAULT_SERVER: &str = "https://api.bandito.dev";
pub(super) const CALENDARS: &str = ".bandito/calendars.json";
pub(super) const GOOGLE_ACCOUNTS: &str = ".bandito/google-accounts.json";
const SESSION: &str = ".bandito/cloud-session.json";
const OWNER_EMAIL: &str = ".bandito/owner-email.txt";
const ACCOUNTS_DIR: &str = "BanditoVault-accounts";
const SESSION_ERROR: &str = "Не удалось открыть данные входа в облако.";
const CONFLICT: &str = "Копии памяти различаются. Изменения на этом устройстве и в облаке сохранены. Проверьте обе копии перед синхронизацией.";
const GIT_ERROR: &str = "Не удалось исключить локальные данные доступа из резервной копии Git.";
const READ_ERROR: &str = "Не удалось прочитать локальную память.";
const INVALID_COPY: &str = "Не удалось прочитать копию памяти в облаке.";

#[derive(Deserialize, Serialize)]
struct Session {
    server_url: String,
    token: String,
    email: String,
    display_name: String,
    last_version: u64,
    // Digest of the last shared contents, independent of the device and its path.
    #[serde(default)]
    last_digest: Option<String>,
    #[serde(default)]
    encrypted: bool,
    #[serde(default)]
    file_digests: Option<BTreeMap<String, String>>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    devices: Vec<Device>,
}

#[derive(Serialize)]
pub(super) struct CloudSessionStatus {
    signed_in: bool,
    server_url: String,
    email: Option<String>,
    display_name: Option<String>,
    devices: Vec<Device>,
    sync_version: u64,
    updated_at: Option<String>,
}

impl CloudSessionStatus {
    fn signed_out() -> Self {
        Self {
            signed_in: false,
            server_url: DEFAULT_SERVER.into(),
            email: None,
            display_name: None,
            devices: vec![],
            sync_version: 0,
            updated_at: None,
        }
    }
}

impl Session {
    fn cached(self) -> CloudSessionStatus {
        CloudSessionStatus {
            signed_in: true,
            server_url: self.server_url,
            email: Some(self.email),
            display_name: Some(self.display_name),
            devices: self.devices,
            sync_version: self.last_version,
            updated_at: self.updated_at,
        }
    }

    fn online(&self, me: Me) -> CloudSessionStatus {
        CloudSessionStatus {
            signed_in: true,
            server_url: self.server_url.clone(),
            email: Some(me.user.email),
            display_name: Some(me.user.display_name),
            devices: me.devices,
            sync_version: me.sync_version,
            updated_at: me.updated_at,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Pushed,
    Pulled,
    UpToDate,
}

#[derive(Serialize)]
pub(super) struct CloudSyncResult {
    action: Action,
    version: u64,
    updated_at: Option<String>,
}

fn api_error(error: Error) -> String {
    match error {
        Error::InvalidEndpoint => {
            "Укажите адрес HTTPS. Для локального сервера можно использовать HTTP."
        }
        Error::Api { status, error } => match error.as_str() {
            "email_already_registered" => "Эта почта уже зарегистрирована. Войдите в аккаунт.",
            "invalid_email" => "Проверьте адрес электронной почты.",
            "invalid_password_length" => {
                "Пароль должен содержать от 8 символов и занимать не более 1024 байт."
            }
            "invalid_name" => "Проверьте имя профиля.",
            "payload_too_large" => "Размер памяти превышает лимит облачной копии.",
            _ if status.as_u16() == 401 => "Не удалось подтвердить вход. Проверьте почту и пароль.",
            _ => "Сервер не смог выполнить операцию. Попробуйте ещё раз.",
        },
        Error::Transport(_) => "Не удалось связаться с облаком. Проверьте сеть и адрес сервера.",
    }
    .into()
}

fn expired(error: &Error) -> bool {
    matches!(error, Error::Api { status, .. } if status.as_u16() == 401)
}

// A separate interprocess lock serializes session changes across app windows
// and processes. The vault stays available to editors during HTTP requests.
struct Access {
    root: PathBuf,
    _guard: File,
}

impl Access {
    fn open(root: PathBuf) -> Result<Self> {
        bandito_core::prepare_metadata(&root).map_err(|_| SESSION_ERROR)?;
        let path = storage::safe_path(&root, Path::new(".bandito/index.db-cloud-lock"))
            .map_err(|_| SESSION_ERROR)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| SESSION_ERROR)?;
        file.lock().map_err(|_| SESSION_ERROR)?;
        Ok(Self { root, _guard: file })
    }

    fn load(&self) -> Result<Option<Session>> {
        let path = storage::safe_path(&self.root, Path::new(SESSION)).map_err(|_| SESSION_ERROR)?;
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| SESSION_ERROR.into()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SESSION_ERROR.into()),
        }
    }

    fn save(&self, session: &Session) -> Result<()> {
        let _guard = VaultFileGuard::acquire(&self.root).map_err(|_| SESSION_ERROR)?;
        prepare_ignore(&self.root)?;
        let bytes = serde_json::to_vec(session).map_err(|_| SESSION_ERROR)?;
        storage::replace(&self.root, Path::new(SESSION), &bytes).map_err(|_| SESSION_ERROR.into())
    }

    fn clear(&self) -> Result<()> {
        let _guard = VaultFileGuard::acquire(&self.root).map_err(|_| SESSION_ERROR)?;
        let path = storage::safe_path(&self.root, Path::new(SESSION)).map_err(|_| SESSION_ERROR)?;
        match fs::remove_file(path) {
            Ok(()) => {
                storage::sync_dir(&self.root.join(".bandito")).map_err(|_| SESSION_ERROR.into())
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err(SESSION_ERROR.into()),
        }
    }
}

fn check_git(root: &Path, preparing: bool) -> Result<()> {
    // A vault may itself be inside a larger Git working tree.
    if !root.ancestors().any(|p| p.join(".git").exists()) {
        return Ok(());
    }
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.current_dir(root)
            .args(args)
            .output()
            .map_err(|_| GIT_ERROR)
    };
    let exposed = git(&[
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "--",
        SESSION,
        e2ee::KEY,
        LOG,
        ".bandito/password-lock.json",
        OWNER_EMAIL,
        CALENDARS,
        GOOGLE_ACCOUNTS,
        ".bandito/linked",
        ".bandito/linked-maps",
        ".bandito/linked-repos.json",
        ".bandito/index.db-cloud-*",
        ".kora/cloud-session.json",
        ".kora/calendars.json",
        ".kora/index.db-cloud-*",
    ])?;
    if !exposed.status.success() || !exposed.stdout.is_empty() {
        return Err(GIT_ERROR.into());
    }
    for (path, owner) in [
        (SESSION, SESSION),
        (e2ee::KEY, e2ee::KEY),
        (LOG, LOG),
        (".bandito/password-lock.json", ".bandito/password-lock.json"),
        (OWNER_EMAIL, OWNER_EMAIL),
        (CALENDARS, CALENDARS),
        (GOOGLE_ACCOUNTS, GOOGLE_ACCOUNTS),
        (".bandito/linked/probe", ".bandito/linked"),
        (".bandito/linked-maps/probe", ".bandito/linked-maps"),
        (".bandito/linked-repos.json", ".bandito/linked-repos.json"),
        (".bandito/index.db-cloud-lock", SESSION),
    ] {
        // Older vaults may contain a cloud session but no calendar subscriptions.
        let owner_path = storage::safe_path(root, Path::new(owner)).map_err(|_| GIT_ERROR)?;
        if !preparing && !owner_path.try_exists().map_err(|_| GIT_ERROR)? {
            continue;
        }
        if !git(&["check-ignore", "--quiet", "--no-index", "--", path])?
            .status
            .success()
        {
            return Err(GIT_ERROR.into());
        }
    }
    Ok(())
}

pub(super) fn verify_local_files_ignored(root: &Path) -> Result<()> {
    check_git(root, false)
}

pub(super) fn prepare_ignore(root: &Path) -> Result<()> {
    bandito_core::prepare_metadata(root).map_err(|_| GIT_ERROR)?;
    check_git(root, true)
}

async fn access(state: &State<'_, Shared>) -> Result<Access> {
    let root = with_services(state.clone(), |s| Ok(s.vault.root().to_owned())).await?;
    tauri::async_runtime::spawn_blocking(move || Access::open(root))
        .await
        .map_err(|_| SESSION_ERROR.to_owned())?
}

pub(super) fn google_session(root: &Path) -> Result<Option<(String, String)>> {
    Ok(Access::open(root.to_owned())?
        .load()?
        .map(|s| (s.server_url, s.token)))
}

fn device_name() -> String {
    match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
    .into()
}

fn normalize_email(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ActiveAccount {
    email: String,
    vault_path: PathBuf,
}

fn active_account_pointer_path() -> Option<PathBuf> {
    dirs::config_dir()
        .map(|dir| dir.join("Bandito").join("active-account.json"))
        .or_else(|| dirs::home_dir().map(|dir| dir.join(".bandito-active-account.json")))
}

fn load_active_account_at(pointer_path: &Path) -> Option<ActiveAccount> {
    let bytes = fs::read(pointer_path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_active_account_at(pointer_path: &Path, account: &ActiveAccount) -> Result<()> {
    if let Some(parent) = pointer_path.parent() {
        fs::create_dir_all(parent).map_err(|_| SESSION_ERROR)?;
    }
    let bytes = serde_json::to_vec_pretty(account).map_err(|_| SESSION_ERROR)?;
    let parent = pointer_path.parent().ok_or(SESSION_ERROR)?;
    let mut tmp = tempfile::Builder::new()
        .prefix("active-account-")
        .tempfile_in(parent)
        .map_err(|_| SESSION_ERROR)?;
    std::io::Write::write_all(&mut tmp, &bytes).map_err(|_| SESSION_ERROR)?;
    tmp.as_file().sync_all().map_err(|_| SESSION_ERROR)?;
    tmp.persist(pointer_path).map_err(|_| SESSION_ERROR)?;
    let _ = storage::sync_dir(parent);
    Ok(())
}

fn clear_active_account_at(pointer_path: &Path) -> Result<()> {
    match fs::remove_file(pointer_path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SESSION_ERROR.into()),
    }
}

fn account_vault_dir(default_root: &Path, email: &str) -> PathBuf {
    let normalized = normalize_email(email);
    let digest = format!("{:x}", Sha256::digest(normalized.as_bytes()));
    let hash16 = &digest[..16];
    default_root
        .parent()
        .unwrap_or(default_root)
        .join(ACCOUNTS_DIR)
        .join(hash16)
}

fn read_owner_email(root: &Path) -> Option<String> {
    if let Ok(path) = storage::safe_path(root, Path::new(OWNER_EMAIL)) {
        if let Ok(text) = fs::read_to_string(path) {
            let normalized = normalize_email(&text);
            if !normalized.is_empty() {
                return Some(normalized);
            }
        }
    }
    if let Ok(path) = storage::safe_path(root, Path::new(SESSION)) {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(session) = serde_json::from_slice::<Session>(&bytes) {
                let normalized = normalize_email(&session.email);
                if !normalized.is_empty() {
                    return Some(normalized);
                }
            }
        }
    }
    None
}

fn write_owner_email(root: &Path, email: &str) -> Result<()> {
    let normalized = normalize_email(email);
    if normalized.is_empty() {
        return Ok(());
    }
    let _guard = VaultFileGuard::acquire(root).map_err(|_| SESSION_ERROR)?;
    prepare_ignore(root)?;
    storage::replace(root, Path::new(OWNER_EMAIL), normalized.as_bytes())
        .map_err(|_| SESSION_ERROR.into())
}

fn is_vault_pristine(root: &Path) -> bool {
    if !root.exists() {
        return true;
    }
    let Ok(vault) = Vault::open(root) else {
        return false;
    };
    let Ok(snapshot) = vault.snapshot() else {
        return false;
    };
    let Ok(workspace_files) = storage::read_workspace_files(root) else {
        return false;
    };
    workspace_files.is_empty() && storage::pristine(&snapshot).unwrap_or(false)
}

fn resolve_vault_for_account(default_root: &Path, email: &str) -> PathBuf {
    let normalized = normalize_email(email);
    match read_owner_email(default_root) {
        Some(owner) if owner == normalized => default_root.to_path_buf(),
        None if is_vault_pristine(default_root) => default_root.to_path_buf(),
        _ => account_vault_dir(default_root, &normalized),
    }
}

fn stamp_owner_if_missing(root: &Path, email: &str) {
    let owner_path = storage::safe_path(root, Path::new(OWNER_EMAIL));
    if owner_path.is_ok_and(|p| !p.exists()) {
        let _ = write_owner_email(root, email);
    }
}

pub(super) fn resolve_startup_vault_at(
    default_root: &Path,
    pointer_path: Option<&Path>,
) -> PathBuf {
    if let Some(ptr) = pointer_path {
        if let Some(active) = load_active_account_at(ptr) {
            if active.vault_path.is_dir() {
                if let Ok(path) = storage::safe_path(&active.vault_path, Path::new(SESSION)) {
                    if let Ok(bytes) = fs::read(path) {
                        if let Ok(session) = serde_json::from_slice::<Session>(&bytes) {
                            if normalize_email(&session.email) == normalize_email(&active.email) {
                                stamp_owner_if_missing(&active.vault_path, &session.email);
                                return active.vault_path;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(path) = storage::safe_path(default_root, Path::new(SESSION)) {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(session) = serde_json::from_slice::<Session>(&bytes) {
                stamp_owner_if_missing(default_root, &session.email);
            }
        }
    }
    default_root.to_path_buf()
}

pub(super) fn resolve_startup_vault(default_root: &Path) -> PathBuf {
    resolve_startup_vault_at(default_root, active_account_pointer_path().as_deref())
}

async fn status(access: &Access) -> Result<CloudSessionStatus> {
    let Some(session) = access.load()? else {
        return Ok(CloudSessionStatus::signed_out());
    };
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    match client.me(&session.token).await {
        Ok(me) => Ok(session.online(me)),
        Err(e) if expired(&e) => {
            access.clear()?;
            if let Some(ptr) = active_account_pointer_path() {
                let _ = clear_active_account_at(&ptr);
            }
            Ok(CloudSessionStatus::signed_out())
        }
        Err(Error::Transport(_)) => Ok(session.cached()),
        Err(e) => Err(api_error(e)),
    }
}

#[tauri::command]
pub(super) async fn cloud_status(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
) -> Result<CloudSessionStatus> {
    let result = status(&access(&state).await?).await?;
    if !result.signed_in {
        events::stop(&app);
    }
    Ok(result)
}

enum Auth {
    Login(Login),
    Legacy(Login, String),
    Register(Register),
}

#[cfg(test)]
async fn sign_in(access: &Access, server_url: String, auth: Auth) -> Result<CloudSessionStatus> {
    if access.load()?.is_some() {
        return Err("Сначала выйдите из текущего аккаунта.".into());
    }
    let server_url = server_url.trim().to_owned();
    let client = CloudClient::new(&server_url).map_err(api_error)?;
    {
        let _guard = VaultFileGuard::acquire(&access.root).map_err(|_| SESSION_ERROR)?;
        prepare_ignore(&access.root)?;
    }
    let (auth, key) = tauri::async_runtime::spawn_blocking(move || Key::prepare(auth))
        .await
        .map_err(|_| SESSION_ERROR)??;
    let SignedIn {
        token,
        user,
        devices,
    } = match auth {
        Auth::Login(request) | Auth::Legacy(request, _) => client.login(&request).await,
        Auth::Register(request) => client.register(&request).await,
    }
    .map_err(api_error)?;
    let session = Session {
        server_url,
        token,
        email: user.email,
        display_name: user.display_name,
        last_version: 0,
        last_digest: None,
        encrypted: false,
        file_digests: None,
        updated_at: None,
        devices,
    };
    key.save(&access.root)?;
    if let Err(error) = access.save(&session) {
        let _ = client.logout(&session.token).await;
        return Err(error);
    }
    match client.me(&session.token).await {
        Ok(me) => Ok(session.online(me)),
        Err(e) if expired(&e) => {
            access.clear()?;
            Err(api_error(e))
        }
        Err(_) => Ok(session.cached()),
    }
}

async fn sign_in_isolated(
    services: Arc<std::sync::Mutex<crate::Services>>,
    pointer_path: Option<PathBuf>,
    server_url: String,
    auth: Auth,
) -> Result<CloudSessionStatus> {
    let (current_root, default_root) = {
        let s = Arc::clone(&services);
        tauri::async_runtime::spawn_blocking(move || {
            let guard = s.lock().map_err(|_| "Хранилище занято".to_owned())?;
            Ok::<_, String>((guard.vault.root().to_owned(), guard.default_root.clone()))
        })
        .await
        .map_err(|_| SESSION_ERROR.to_owned())??
    };
    let already_signed_in = {
        let root = current_root.clone();
        tauri::async_runtime::spawn_blocking(move || {
            Access::open(root)?.load().map(|s| s.is_some())
        })
        .await
        .map_err(|_| SESSION_ERROR.to_owned())??
    };
    if already_signed_in {
        return Err("Сначала выйдите из текущего аккаунта.".into());
    }

    let server_url = server_url.trim().to_owned();
    let client = CloudClient::new(&server_url).map_err(api_error)?;
    let (auth, key) = tauri::async_runtime::spawn_blocking(move || Key::prepare(auth))
        .await
        .map_err(|_| SESSION_ERROR)??;
    let SignedIn {
        token,
        user,
        devices,
    } = match auth {
        Auth::Login(request) | Auth::Legacy(request, _) => client.login(&request).await,
        Auth::Register(request) => client.register(&request).await,
    }
    .map_err(api_error)?;

    let email = user.email.clone();
    let session = Session {
        server_url,
        token,
        email: user.email,
        display_name: user.display_name,
        last_version: 0,
        last_digest: None,
        encrypted: false,
        file_digests: None,
        updated_at: None,
        devices,
    };

    let target_root = {
        let default = default_root.clone();
        let email_for_resolve = email.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let target = resolve_vault_for_account(&default, &email_for_resolve);
            Vault::open(&target).map_err(|_| SESSION_ERROR.to_owned())?;
            Ok::<_, String>(target)
        })
        .await
        .map_err(|_| SESSION_ERROR.to_owned())??
    };

    let save_result = {
        let target = target_root.clone();
        let email_for_owner = email.clone();
        let session_bytes = serde_json::to_vec(&session).map_err(|_| SESSION_ERROR)?;
        tauri::async_runtime::spawn_blocking(move || {
            let target_access = Access::open(target.clone())?;
            write_owner_email(&target, &email_for_owner)?;
            let parsed: Session =
                serde_json::from_slice(&session_bytes).map_err(|_| SESSION_ERROR)?;
            key.save(&target)?;
            target_access.save(&parsed)?;
            Ok::<_, String>(())
        })
        .await
        .map_err(|_| SESSION_ERROR.to_owned())?
    };

    if let Err(error) = save_result {
        let _ = client.logout(&session.token).await;
        return Err(error);
    }

    let switch_result = {
        let s = Arc::clone(&services);
        let target = target_root.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = s.lock().map_err(|_| "Хранилище занято".to_owned())?;
            guard.switch_vault(&target)
        })
        .await
        .map_err(|_| SESSION_ERROR.to_owned())?
    };

    if let Err(error) = switch_result {
        let target = target_root.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            if let Ok(a) = Access::open(target) {
                let _ = a.clear();
            }
        })
        .await;
        let _ = client.logout(&session.token).await;
        return Err(error);
    }

    if let Some(ptr) = pointer_path {
        let active = ActiveAccount {
            email: normalize_email(&email),
            vault_path: target_root.clone(),
        };
        let _ = tauri::async_runtime::spawn_blocking(move || save_active_account_at(&ptr, &active))
            .await;
    }

    match client.me(&session.token).await {
        Ok(me) => Ok(session.online(me)),
        Err(e) if expired(&e) => {
            let target = target_root.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if let Ok(a) = Access::open(target) {
                    let _ = a.clear();
                }
            })
            .await;
            Err(api_error(e))
        }
        Err(_) => Ok(session.cached()),
    }
}

#[tauri::command]
pub(super) async fn cloud_register(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    server_url: String,
    email: String,
    password: String,
    display_name: Option<String>,
) -> Result<CloudSessionStatus> {
    let request = Register {
        email,
        password,
        display_name,
        device_name: Some(device_name()),
        platform: Some(std::env::consts::OS.into()),
    };
    let result = sign_in_isolated(
        Arc::clone(&state),
        active_account_pointer_path(),
        server_url,
        Auth::Register(request),
    )
    .await?;
    events::start(&app);
    Ok(result)
}

#[tauri::command]
pub(super) async fn cloud_login(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
    server_url: String,
    email: String,
    password: String,
    legacy_phrase: Option<String>,
) -> Result<CloudSessionStatus> {
    let request = Login {
        email,
        password,
        device_name: Some(device_name()),
        platform: Some(std::env::consts::OS.into()),
    };
    let result = sign_in_isolated(
        Arc::clone(&state),
        active_account_pointer_path(),
        server_url,
        match legacy_phrase {
            Some(phrase) => Auth::Legacy(request, phrase),
            None => Auth::Login(request),
        },
    )
    .await?;
    events::start(&app);
    Ok(result)
}

async fn logout_with_pointer(
    access: &Access,
    pointer_path: Option<&Path>,
) -> Result<CloudSessionStatus> {
    if let Ok(Some(session)) = access.load() {
        stamp_owner_if_missing(&access.root, &session.email);
        if let Ok(client) = CloudClient::new(&session.server_url) {
            let _ = client.logout(&session.token).await;
        }
    }
    access.clear()?;
    if let Some(ptr) = pointer_path {
        let _ = clear_active_account_at(ptr);
    }
    Ok(CloudSessionStatus::signed_out())
}

#[cfg(test)]
async fn logout(access: &Access) -> Result<CloudSessionStatus> {
    logout_with_pointer(access, None).await
}

#[tauri::command]
pub(super) async fn cloud_logout(
    app: tauri::AppHandle,
    state: State<'_, Shared>,
) -> Result<CloudSessionStatus> {
    let ptr = active_account_pointer_path();
    let result = logout_with_pointer(&access(&state).await?, ptr.as_deref()).await?;
    if !result.signed_in {
        events::stop(&app);
        state.lock().map_err(|_| SESSION_ERROR)?.unlocked = None;
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CloudPayload {
    #[serde(flatten)]
    snapshot: VaultSnapshot,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    workspace_files: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password_key: Option<String>,
}

fn contents(
    snapshot: VaultSnapshot,
    workspace_files: BTreeMap<String, String>,
) -> Result<(String, String)> {
    let mut workspace_files = workspace_files;
    let payload_doc = CloudPayload {
        password_key: workspace_files.remove(storage::SECRETS_MASTER_KEY),
        snapshot: storage::portable(snapshot),
        workspace_files,
    };
    let payload = serde_json::to_string(&payload_doc).map_err(|_| READ_ERROR)?;
    let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
    Ok((payload, digest))
}

fn decode_payload(root: &Path, email: &str, json: &str) -> Result<(CloudPayload, bool)> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(default)]
        bandito_e2ee: Option<u8>,
    }
    let legacy = serde_json::from_str::<Header>(json)
        .map_err(|_| INVALID_COPY)?
        .bandito_e2ee
        .is_none();
    let clear;
    let data = if legacy {
        json
    } else {
        clear = Key::load(root, email)?.decrypt(json)?;
        &clear
    };
    let mut doc: CloudPayload = serde_json::from_str(data).map_err(|_| INVALID_COPY)?;
    if let Some(key) = doc.password_key.take() {
        if legacy
            || doc
                .workspace_files
                .insert(storage::SECRETS_MASTER_KEY.into(), key)
                .is_some()
        {
            return Err(INVALID_COPY.into());
        }
    }
    storage::validate_workspace_files(&doc.workspace_files).map_err(|_| INVALID_COPY)?;
    Ok((doc, legacy))
}

fn cmp_timestamp(a: &str, b: &str) -> std::cmp::Ordering {
    match (
        chrono::DateTime::parse_from_rfc3339(a),
        chrono::DateTime::parse_from_rfc3339(b),
    ) {
        (Ok(ta), Ok(tb)) => ta.cmp(&tb),
        _ => a.cmp(b),
    }
}

fn merge_topic(local: &Topic, remote: &Topic) -> Topic {
    let local_newer =
        cmp_timestamp(&local.updated_at, &remote.updated_at) == std::cmp::Ordering::Greater;
    let mut merged = if local_newer {
        local.clone()
    } else {
        remote.clone()
    };

    // Merge notes by note.id: keep notes from both sides; on collision pick newer updated_at (tie-break: remote).
    let mut notes_by_id: BTreeMap<String, Note> = remote
        .notes
        .iter()
        .cloned()
        .map(|n| (n.id.clone(), n))
        .collect();
    for local_note in &local.notes {
        match notes_by_id.get(&local_note.id) {
            None => {
                notes_by_id.insert(local_note.id.clone(), local_note.clone());
            }
            Some(remote_note) => {
                if cmp_timestamp(&local_note.updated_at, &remote_note.updated_at)
                    == std::cmp::Ordering::Greater
                {
                    notes_by_id.insert(local_note.id.clone(), local_note.clone());
                }
            }
        }
    }
    merged.notes = notes_by_id.into_values().collect();

    // Merge tasks by task.id: keep tasks from both sides without losing concurrent additions.
    let (primary_tasks, secondary_tasks) = if local_newer {
        (&local.tasks, &remote.tasks)
    } else {
        (&remote.tasks, &local.tasks)
    };
    let mut merged_tasks = primary_tasks.clone();
    for task in secondary_tasks {
        if !merged_tasks.iter().any(|existing| existing.id == task.id) {
            merged_tasks.push(task.clone());
        }
    }
    merged.tasks = merged_tasks;

    if cmp_timestamp(&local.updated_at, &remote.updated_at) == std::cmp::Ordering::Greater {
        merged.updated_at = local.updated_at.clone();
    } else {
        merged.updated_at = remote.updated_at.clone();
    }
    merged
}

fn merge_settings(local: &VaultSettings, remote: &VaultSettings) -> VaultSettings {
    let mut merged = remote.clone();
    for conn in &local.ai_connections {
        if !merged.ai_connections.iter().any(|c| c.id == conn.id) {
            merged.ai_connections.push(conn.clone());
        }
    }
    for src in &local.app_sources {
        if !merged.app_sources.iter().any(|s| s.id == src.id) {
            merged.app_sources.push(src.clone());
        }
    }
    for dev in &local.devices {
        if !merged.devices.iter().any(|d| d.id == dev.id) {
            merged.devices.push(dev.clone());
        }
    }
    if merged.avatar_data_url.is_none() {
        merged.avatar_data_url = local.avatar_data_url.clone();
    }
    merged
}

fn file_digests(files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, data)| (path.clone(), B64.encode(Sha256::digest(data.as_bytes()))))
        .collect()
}

fn merge_payloads(
    local: &CloudPayload,
    remote: &CloudPayload,
    base: Option<&BTreeMap<String, String>>,
) -> Result<CloudPayload> {
    let local_topics: BTreeMap<&str, &Topic> = local
        .snapshot
        .topics
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();
    let remote_topics: BTreeMap<&str, &Topic> = remote
        .snapshot
        .topics
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();

    let mut all_ids: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    all_ids.extend(local_topics.keys().copied());
    all_ids.extend(remote_topics.keys().copied());

    let mut merged_topics = Vec::with_capacity(all_ids.len());
    for id in all_ids {
        match (local_topics.get(id), remote_topics.get(id)) {
            (Some(l), Some(r)) => merged_topics.push(merge_topic(l, r)),
            (Some(l), None) => merged_topics.push((*l).clone()),
            (None, Some(r)) => merged_topics.push((*r).clone()),
            (None, None) => {}
        }
    }

    let merged_settings = merge_settings(&local.snapshot.settings, &remote.snapshot.settings);

    // Compare opaque files to their last shared hashes. Two different edits
    // to the same encrypted database require explicit conflict resolution.
    let mut merged_files = BTreeMap::new();
    let left = file_digests(&local.workspace_files);
    let right = file_digests(&remote.workspace_files);
    for path in left
        .keys()
        .chain(right.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        if path == LOG {
            continue;
        }
        let old = base.and_then(|map| map.get(path));
        let chosen = if left.get(path) == right.get(path) || right.get(path) == old {
            local.workspace_files.get(path)
        } else if left.get(path) == old {
            remote.workspace_files.get(path)
        } else {
            return Err(CONFLICT.into());
        };
        if let Some(data) = chosen {
            merged_files.insert(path.clone(), data.clone());
        }
    }

    let mut log = Tombstones::default();
    for doc in [local, remote] {
        if let Some(encoded) = doc.workspace_files.get(LOG) {
            let other = Tombstones::parse(&B64.decode(encoded).map_err(|_| INVALID_COPY)?)
                .map_err(|_| INVALID_COPY)?;
            for (entries, incoming) in [
                (&mut log.deleted_topics, other.deleted_topics),
                (&mut log.deleted_notes, other.deleted_notes),
            ] {
                for (id, time) in incoming {
                    if entries
                        .get(&id)
                        .is_none_or(|old| cmp_timestamp(&time, old).is_gt())
                    {
                        entries.insert(id, time);
                    }
                }
            }
        }
    }
    if left.contains_key(LOG) || right.contains_key(LOG) {
        merged_files.insert(
            LOG.into(),
            B64.encode(serde_json::to_vec(&log).map_err(|_| INVALID_COPY)?),
        );
    }
    merged_topics.retain(|t| {
        t.id == "today"
            || log
                .deleted_topics
                .get(&t.id)
                .is_none_or(|d| cmp_timestamp(&t.updated_at, d).is_gt())
    });
    for topic in &mut merged_topics {
        topic.notes.retain(|n| {
            log.deleted_notes
                .get(&n.id)
                .is_none_or(|d| cmp_timestamp(&n.updated_at, d).is_gt())
        });
    }
    if let (Some(a), Some(b)) = (
        local.workspace_files.get(storage::SECRETS_MASTER_KEY),
        remote.workspace_files.get(storage::SECRETS_MASTER_KEY),
    ) {
        if a != b {
            return Err(CONFLICT.into());
        }
    }
    Ok(CloudPayload {
        password_key: None,
        snapshot: storage::portable(VaultSnapshot {
            vault_path: String::new(),
            topics: merged_topics,
            settings: merged_settings,
        }),
        workspace_files: merged_files,
    })
}

// Read files and documents under the same lock. A deletion during the
// HTTP pull must not pair a stale note with its fresh tombstone.
async fn capture_files(
    root: PathBuf,
    expected: &VaultSnapshot,
) -> Result<BTreeMap<String, String>> {
    let snapshot = expected.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let guard = VaultFileGuard::acquire(&root).map_err(|_| READ_ERROR)?;
        if guard.backup_snapshot().map_err(|_| READ_ERROR)? != snapshot {
            return Err(CONFLICT.into());
        }
        storage::private_files(&root).map_err(|_| READ_ERROR.into())
    })
    .await
    .map_err(|_| READ_ERROR)?
}

#[derive(Debug, PartialEq)]
enum SyncStep {
    Pull,
    Push,
    UpToDate,
}

fn sync_step(session: &Session, server_version: u64, digest: &str) -> SyncStep {
    if server_version != session.last_version || session.last_digest.is_none() {
        SyncStep::Pull
    } else if session.encrypted && session.last_digest.as_deref() == Some(digest) {
        SyncStep::UpToDate
    } else {
        // A legacy plaintext snapshot still needs one encrypted push at the same base.
        SyncStep::Push
    }
}

async fn synchronize(access: &Access, local: VaultSnapshot) -> Result<CloudSyncResult> {
    let mut session = access
        .load()?
        .ok_or("Войдите в облако, чтобы синхронизировать память.")?;
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    let me = client.me(&session.token).await.map_err(api_error)?;
    let local_workspace_files = capture_files(access.root.clone(), &local).await?;
    let (payload, local_digest) = contents(local.clone(), local_workspace_files.clone())?;
    let step = sync_step(&session, me.sync_version, &local_digest);
    if step == SyncStep::UpToDate {
        return Ok(CloudSyncResult {
            action: Action::UpToDate,
            version: me.sync_version,
            updated_at: me.updated_at,
        });
    }
    let mut next_files = file_digests(&local_workspace_files);
    let (version, updated_at, remote_payload, remote_digest, legacy) = if step == SyncStep::Push {
        // The server checks base_version atomically if another device races our push.
        (
            me.sync_version,
            me.updated_at,
            None,
            session.last_digest.clone(),
            !session.encrypted,
        )
    } else {
        let remote = client.pull(&session.token).await.map_err(api_error)?;
        let mut legacy = false;
        let (remote_payload, remote_digest) = match (remote.version, remote.payload_json) {
            (0, None) => (None, None),
            (1.., Some(json)) if json.len() <= bandito_cloud::MAX_PAYLOAD_BYTES => {
                let (parsed, plain) = decode_payload(&access.root, &session.email, &json)?;
                if session.encrypted && plain {
                    return Err(INVALID_COPY.into());
                }
                legacy = plain;
                let (_, digest) =
                    contents(parsed.snapshot.clone(), parsed.workspace_files.clone())?;
                (Some(parsed), Some(digest))
            }
            _ => return Err(INVALID_COPY.into()),
        };
        (
            remote.version,
            remote.updated_at,
            remote_payload,
            remote_digest,
            legacy,
        )
    };
    if version < session.last_version {
        return Err(CONFLICT.into());
    }
    let (result, next_digest) = if remote_digest.as_ref() == Some(&local_digest)
        && !(legacy && version == session.last_version)
    {
        (
            CloudSyncResult {
                action: Action::UpToDate,
                version,
                updated_at,
            },
            Some(local_digest),
        )
    } else if version > session.last_version {
        let unchanged = match session.last_digest.as_ref() {
            Some(base) => *base == local_digest,
            None => {
                local_workspace_files.is_empty()
                    && storage::pristine(&local).map_err(|_| READ_ERROR)?
            }
        };
        if unchanged {
            let next = remote_payload.ok_or(INVALID_COPY)?;
            next_files = file_digests(&next.workspace_files);
            let root = access.root.clone();
            tauri::async_runtime::spawn_blocking(move || {
                storage::apply_checked(
                    &root,
                    &local,
                    next.snapshot,
                    next.workspace_files,
                    &local_workspace_files,
                )
            })
            .await
            .map_err(|_| CONFLICT)?
            .map_err(|_| CONFLICT)?;
            (
                CloudSyncResult {
                    action: Action::Pulled,
                    version,
                    updated_at,
                },
                remote_digest,
            )
        } else if session.last_version == 0 {
            // Uninitialized foreign vault with non-pristine local data: keep explicit
            // conflict so it never silently merges into or overwrites the cloud.
            return Err(CONFLICT.into());
        } else {
            // Both devices share history on the same account: deterministic lossless smart merge.
            let remote_doc = remote_payload.ok_or(INVALID_COPY)?;
            let local_doc = CloudPayload {
                password_key: None,
                snapshot: storage::portable(local.clone()),
                workspace_files: local_workspace_files.clone(),
            };
            let merged = merge_payloads(&local_doc, &remote_doc, session.file_digests.as_ref())?;
            next_files = file_digests(&merged.workspace_files);
            let (merged_json, merged_digest) =
                contents(merged.snapshot.clone(), merged.workspace_files.clone())?;
            if merged_json.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
                return Err("Размер памяти превышает лимит облачной копии.".into());
            }
            let root = access.root.clone();
            let merged_snapshot = merged.snapshot.clone();
            let merged_files = merged.workspace_files.clone();
            let confirmed = if !legacy && remote_digest.as_ref() == Some(&merged_digest) {
                (
                    CloudSyncResult {
                        action: Action::Pulled,
                        version,
                        updated_at,
                    },
                    Some(merged_digest),
                )
            } else {
                let update = Push {
                    base_version: version,
                    device_name: device_name(),
                    payload_json: Key::load(&access.root, &session.email)?.encrypt(&merged_json)?,
                    force: false,
                };
                let PushResult::Saved(saved) = client
                    .push(&session.token, &update)
                    .await
                    .map_err(api_error)?
                else {
                    return Err(CONFLICT.into());
                };
                (
                    CloudSyncResult {
                        action: Action::Pulled,
                        version: saved.version,
                        updated_at: Some(saved.updated_at),
                    },
                    Some(merged_digest),
                )
            };
            tauri::async_runtime::spawn_blocking(move || {
                storage::apply_checked(
                    &root,
                    &local,
                    merged_snapshot,
                    merged_files,
                    &local_workspace_files,
                )
            })
            .await
            .map_err(|_| CONFLICT)?
            .map_err(|_| CONFLICT)?;
            confirmed
        }
    } else {
        if session.last_digest.is_some() && session.last_digest != remote_digest {
            return Err(CONFLICT.into());
        }
        if payload.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
            return Err("Размер памяти превышает лимит облачной копии.".into());
        }
        let update = Push {
            base_version: version,
            device_name: device_name(),
            payload_json: Key::load(&access.root, &session.email)?.encrypt(&payload)?,
            force: false,
        };
        let PushResult::Saved(saved) = client
            .push(&session.token, &update)
            .await
            .map_err(api_error)?
        else {
            return Err(CONFLICT.into());
        };
        (
            CloudSyncResult {
                action: Action::Pushed,
                version: saved.version,
                updated_at: Some(saved.updated_at),
            },
            Some(local_digest),
        )
    };
    session.encrypted = !legacy || result.version > version;
    session.file_digests = Some(next_files);
    session.last_digest = next_digest;
    session.last_version = result.version;
    session.updated_at.clone_from(&result.updated_at);
    access.save(&session)?;
    Ok(result)
}

#[tauri::command]
pub(super) async fn cloud_recovery(
    state: State<'_, Shared>,
    code: Option<String>,
) -> Result<String> {
    let root = crate::protected(state, None, |s| Ok(s.vault.root().to_owned())).await?;
    let access = tauri::async_runtime::spawn_blocking(move || Access::open(root))
        .await
        .map_err(|_| SESSION_ERROR)??;
    let session = access.load()?.ok_or(SESSION_ERROR)?;
    if let Some(input) = code {
        let key = Key::recover(&session.email, &input)?;
        let client = CloudClient::new(&session.server_url).map_err(api_error)?;
        let remote = client.pull(&session.token).await.map_err(api_error)?;
        key.decrypt(&remote.payload_json.ok_or(INVALID_COPY)?)?;
        key.save(&access.root)?;
        return Ok(String::new());
    }
    Ok(Key::load(&access.root, &session.email)?.recovery())
}

#[tauri::command]
pub(super) async fn cloud_sync_now(state: State<'_, Shared>) -> Result<CloudSyncResult> {
    let access = access(&state).await?;
    let snapshot =
        with_services(state, |s| s.vault.snapshot().map_err(|_| READ_ERROR.into())).await?;
    synchronize(&access, snapshot).await
}

#[tauri::command]
pub(super) async fn cloud_sync_resolve(
    state: State<'_, Shared>,
    direction: String,
) -> Result<CloudSyncResult> {
    let access = access(&state).await?;
    let local = with_services(state, |s| s.vault.snapshot().map_err(|_| READ_ERROR.into())).await?;
    let mut session = access
        .load()?
        .ok_or("Войдите в облако, чтобы синхронизировать память.")?;
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    let remote = client.pull(&session.token).await.map_err(api_error)?;
    let local_workspace_files = capture_files(access.root.clone(), &local).await?;
    let (payload, local_digest) = contents(local.clone(), local_workspace_files.clone())?;
    let result = match direction.as_str() {
        "push" => {
            // A wrong recovery phrase must never overwrite an encrypted backup.
            if let Some(json) = remote.payload_json.as_deref() {
                let (_, legacy) = decode_payload(&access.root, &session.email, json)?;
                if legacy && session.encrypted {
                    return Err(INVALID_COPY.into());
                }
            }
            if payload.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
                return Err("Размер памяти превышает лимит облачной копии.".into());
            }
            let update = Push {
                base_version: remote.version,
                device_name: device_name(),
                payload_json: Key::load(&access.root, &session.email)?.encrypt(&payload)?,
                force: true,
            };
            let PushResult::Saved(saved) = client
                .push(&session.token, &update)
                .await
                .map_err(api_error)?
            else {
                return Err(CONFLICT.into());
            };
            session.encrypted = true;
            session.file_digests = Some(file_digests(&local_workspace_files));
            session.last_digest = Some(local_digest);
            session.last_version = saved.version;
            session.updated_at = Some(saved.updated_at.clone());
            CloudSyncResult {
                action: Action::Pushed,
                version: saved.version,
                updated_at: Some(saved.updated_at),
            }
        }
        "pull" => {
            let Some(json) = remote
                .payload_json
                .filter(|j| j.len() <= bandito_cloud::MAX_PAYLOAD_BYTES)
            else {
                return Err(INVALID_COPY.into());
            };
            let (next, legacy) = decode_payload(&access.root, &session.email, &json)?;
            if session.encrypted && legacy {
                return Err(INVALID_COPY.into());
            }
            session.encrypted = !legacy;
            session.file_digests = Some(file_digests(&next.workspace_files));
            let (_, remote_digest) = contents(next.snapshot.clone(), next.workspace_files.clone())?;
            let root = access.root.clone();
            tauri::async_runtime::spawn_blocking(move || {
                storage::apply_checked(
                    &root,
                    &local,
                    next.snapshot,
                    next.workspace_files,
                    &local_workspace_files,
                )
            })
            .await
            .map_err(|_| CONFLICT)?
            .map_err(|_| CONFLICT)?;
            session.last_digest = Some(remote_digest);
            session.last_version = remote.version;
            session.updated_at.clone_from(&remote.updated_at);
            CloudSyncResult {
                action: Action::Pulled,
                version: remote.version,
                updated_at: remote.updated_at,
            }
        }
        _ => return Err("Неизвестное направление синхронизации.".into()),
    };
    access.save(&session)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bandito_core::Vault;
    use tempfile::TempDir;

    fn vault() -> (TempDir, Vault, Access) {
        let root = tempfile::tempdir().unwrap();
        let vault = Vault::open(root.path()).unwrap();
        let access = Access::open(vault.root().into()).unwrap();
        (root, vault, access)
    }

    #[test]
    fn only_unknown_or_changed_remote_versions_need_a_pull() {
        let mut session: Session = serde_json::from_value(serde_json::json!({
            "server_url":"https://example.org", "token":"fixture", "email":"demo@example.org",
            "display_name":"Demo", "last_version":7, "encrypted":true
        }))
        .unwrap();
        assert_eq!(sync_step(&session, 7, "local"), SyncStep::Pull);
        session.last_digest = Some("base".into());
        assert_eq!(sync_step(&session, 8, "local"), SyncStep::Pull);
        assert_eq!(sync_step(&session, 7, "base"), SyncStep::UpToDate);
        assert_eq!(sync_step(&session, 7, "local"), SyncStep::Push);
        session.encrypted = false;
        assert_eq!(sync_step(&session, 7, "base"), SyncStep::Push);
    }

    #[test]
    fn recovery_and_encrypted_migration_keep_keys_off_the_wire() {
        let (_dir, v, _access) = vault();
        let email = "test@example.org";
        let (_, key) = Key::prepare(Auth::Login(Login {
            email: email.into(),
            password: "test-password".into(),
            device_name: None,
            platform: None,
        }))
        .unwrap();
        key.save(v.root()).unwrap();
        let dir = v.root().join(".bandito/secrets");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("master.key"), [255; 32]).unwrap();
        fs::write(dir.join("secrets.enc.json"), b"{}").unwrap();
        assert!(!storage::read_workspace_files(v.root())
            .unwrap()
            .contains_key(storage::SECRETS_MASTER_KEY));
        let files = storage::private_files(v.root()).unwrap();
        assert!(!files.contains_key(e2ee::KEY));
        let legacy = serde_json::to_string(&CloudPayload {
            snapshot: v.snapshot().unwrap(),
            workspace_files: files.clone(),
            password_key: None,
        })
        .unwrap();
        let (parsed, plain) = decode_payload(v.root(), email, &legacy).unwrap();
        assert!(plain);
        let (data, _) = contents(parsed.snapshot, parsed.workspace_files).unwrap();
        assert!(!data.contains("master.key"));
        let wire = key.encrypt(&data).unwrap();
        assert_ne!(wire, key.encrypt(&data).unwrap());
        assert!(!wire.contains("master.key") && !wire.contains(&B64.encode([255; 32])));
        assert_eq!(
            Key::recover(email, &key.recovery())
                .unwrap()
                .decrypt(&wire)
                .unwrap(),
            data
        );
        let (roundtrip, plain) = decode_payload(v.root(), email, &wire).unwrap();
        assert!(!plain);
        assert_eq!(roundtrip.workspace_files, files);
        let (_other, device, _access) = vault();
        storage::apply_payload(
            device.root(),
            &device.snapshot().unwrap(),
            roundtrip.snapshot,
            roundtrip.workspace_files,
        )
        .unwrap();
        assert_eq!(storage::private_files(device.root()).unwrap(), files);
        let mut tampered: serde_json::Value = serde_json::from_str(&wire).unwrap();
        tampered["nonce_b64"] = B64.encode([0; 12]).into();
        assert!(key.decrypt(&tampered.to_string()).is_err());
        assert!(key.decrypt(&wire.replace("argon2id", "other")).is_err());
    }

    #[test]
    fn login_derives_same_key_as_registration_without_disclosing_password() {
        let pass = "fixture-password";
        let (auth, signup) = Key::prepare(Auth::Register(Register {
            email: "Person@example.org".into(),
            password: pass.into(),
            device_name: None,
            platform: None,
            display_name: None,
        }))
        .unwrap();
        let Auth::Register(register) = auth else {
            unreachable!()
        };
        let (auth, login) = Key::prepare(Auth::Login(Login {
            email: "person@example.org".into(),
            password: pass.into(),
            device_name: None,
            platform: None,
        }))
        .unwrap();
        let Auth::Login(request) = auth else {
            unreachable!()
        };
        assert_ne!(request.password, pass);
        assert_eq!(request.password, register.password);
        assert_eq!(
            login.decrypt(&signup.encrypt("example").unwrap()).unwrap(),
            "example"
        );
    }

    #[test]
    fn tombstones_win_over_stale_edits_on_either_device() {
        let (_dir, v, _access) = vault();
        let topic = v
            .create_topic_custom("Drop", "Projects", "", false)
            .unwrap();
        let note = v.create_note("today", "remove", "body", "test").unwrap();
        let read = || CloudPayload {
            snapshot: v.snapshot().unwrap(),
            workspace_files: storage::private_files(v.root()).unwrap(),
            password_key: None,
        };
        let old = read();
        v.delete_topic(&topic.id).unwrap();
        v.delete_note("today", &note.id).unwrap();
        let new = read();
        for result in [
            merge_payloads(&old, &new, None),
            merge_payloads(&new, &old, None),
        ] {
            let doc = result.unwrap();
            assert!(doc.workspace_files.contains_key(LOG));
            assert!(!doc
                .snapshot
                .topics
                .iter()
                .any(|t| t.id == topic.id || t.notes.iter().any(|n| n.id == note.id)));
        }
    }

    #[test]
    fn legacy_desktop_vault_preserves_notes_calendars_session_and_encrypted_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let vault = Vault::open(root).unwrap();
        let note = vault
            .create_note("today", "Migration fixture", "An existing note", "test")
            .unwrap();
        drop(vault);
        let old = root.join(".kora");
        fs::rename(root.join(".bandito"), &old).unwrap();
        let calendars = br#"[{"id":"work","kind":"ics","name":"Work","enabled":true,"url":"https://example.org/fixture.ics","eventCount":2}]"#;
        let session = br#"{"server_url":"https://example.org","token":"fixture-token","email":"demo@example.org","display_name":"Demo","last_version":7}"#;
        fs::write(old.join("calendars.json"), calendars).unwrap();
        fs::write(old.join("cloud-session.json"), session).unwrap();
        let secrets = bandito_secrets::SecretVault::open(old.join("secrets")).unwrap();
        secrets.set("example", "fixture-secret", "test").unwrap();
        let ciphertext = fs::read(secrets.dir().join("secrets.enc.json")).unwrap();
        drop(secrets);

        // Cloud can be the first reader, before the desktop opens the vault.
        let access = Access::open(root.to_owned()).unwrap();
        let restored = access.load().unwrap().unwrap();
        assert_eq!(restored.server_url, "https://example.org");
        assert_eq!(
            (restored.token.as_str(), restored.last_version),
            ("fixture-token", 7)
        );
        let sources = crate::calendar::sources(root).unwrap();
        assert_eq!(
            sources[0].url.as_deref(),
            Some("https://example.org/fixture.ics")
        );
        let services = crate::Services {
            unlocked: None,
            default_root: root.to_owned(),
            vault: Vault::open(root).unwrap(),
            sync: bandito_sync::SyncEngine::new(root),
        };
        assert!(services
            .vault
            .get_topic("today")
            .unwrap()
            .unwrap()
            .notes
            .contains(&note));
        let secrets = services.secrets().unwrap();
        assert_eq!(
            secrets.get("example").unwrap().as_deref(),
            Some("fixture-secret")
        );
        assert_eq!(
            fs::read(secrets.dir().join("secrets.enc.json")).unwrap(),
            ciphertext
        );
        assert_eq!(fs::read(root.join(SESSION)).unwrap(), session);
        assert_eq!(fs::read(root.join(CALENDARS)).unwrap(), calendars);
        assert!(!old.exists());
    }

    #[test]
    fn migrated_private_files_tracked_at_legacy_paths_still_block_git_backup() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = root.join(".kora");
        fs::create_dir(&old).unwrap();
        let git = |args: &[&str]| {
            Command::new("git")
                .current_dir(root)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        };
        assert!(git(&["init", "--quiet"]));
        fs::write(old.join("calendars.json"), "[]").unwrap();
        assert!(git(&["add", "--force", "--", ".kora/calendars.json"]));
        let access = Access::open(root.to_owned()).unwrap();
        assert!(!old.exists());
        assert!(prepare_ignore(&access.root).is_err());
        assert!(verify_local_files_ignored(&access.root).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn account_syncs_two_vaults_and_preserves_edits_on_conflict() {
        let data = tempfile::tempdir().unwrap();
        let router = bandito_cloud::router(data.path()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (_da, a, first) = vault();
        let (_db, b, second) = vault();
        let email = "device@example.org";
        let password = "test-password";

        let signed = sign_in(
            &first,
            origin.clone(),
            Auth::Register(Register {
                email: email.into(),
                password: password.into(),
                display_name: Some("Demo".into()),
                device_name: Some("Device A".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        let session = first.load().unwrap().unwrap();
        assert!(!serde_json::to_string(&signed)
            .unwrap()
            .contains(&session.token));
        assert!(!fs::read_to_string(first.root.join(SESSION))
            .unwrap()
            .contains(password));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(first.root.join(SESSION))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        let avatar = concat!(
            "data:image/png;base64,",
            "iVBORw0KGgoAAAANSUhEUgAAAQAAAAEACAAAAAB5Gfe6AAAAVElEQVR42u3BAQEAAACAkP6v",
            "7ggKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "AAAAAAAAAAAAAAAAGAEPAAEccgnDAAAAAElFTkSuQmCC",
        );
        let mut settings = a.load_settings().unwrap();
        settings.avatar_data_url = Some(avatar.into());
        a.save_settings(&settings).unwrap();
        a.create_note("today", "Sync", "shared content", "test")
            .unwrap();
        assert!(matches!(
            synchronize(&first, a.snapshot().unwrap())
                .await
                .unwrap()
                .action,
            Action::Pushed
        ));
        let status_b = sign_in(
            &second,
            origin.clone(),
            Auth::Login(Login {
                email: email.into(),
                password: password.into(),
                device_name: Some("Device B".into()),
                platform: Some("linux".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(status_b.devices.len(), 2);
        assert_eq!(status_b.sync_version, 1);

        let mut policy = b.load_settings().unwrap();
        policy.touch_id_secrets = false;
        b.save_settings(&policy).unwrap();
        let extra = b.root().join("topics/today/photo.jpg");
        fs::write(&extra, b"attachment").unwrap();
        assert!(matches!(
            synchronize(&second, b.snapshot().unwrap())
                .await
                .unwrap()
                .action,
            Action::Pulled
        ));
        assert!(matches!(
            synchronize(&second, b.snapshot().unwrap())
                .await
                .unwrap()
                .action,
            Action::UpToDate
        ));
        let pulled = b.load_settings().unwrap();
        assert!(!pulled.touch_id_secrets);
        assert_eq!(pulled.avatar_data_url.as_deref(), Some(avatar));
        assert_eq!(fs::read(extra).unwrap(), b"attachment");
        assert_eq!(b.search("shared", None).unwrap().len(), 1);
        assert_eq!(
            storage::portable(a.snapshot().unwrap()),
            storage::portable(b.snapshot().unwrap())
        );

        a.add_task("today", "from A", "test").unwrap();
        b.add_task("today", "from B", "test").unwrap();
        let sent = synchronize(&first, a.snapshot().unwrap()).await.unwrap();
        assert_eq!(sent.version, 2);
        // Both devices share history (last_version == 1 > 0), so concurrent edits smart-merge cleanly!
        let merged = synchronize(&second, b.snapshot().unwrap()).await.unwrap();
        assert!(matches!(merged.action, Action::Pulled));
        assert_eq!(merged.version, 3);
        assert_eq!(second.load().unwrap().unwrap().last_version, 3);
        let client = CloudClient::new(&origin).unwrap();
        let saved = client.pull(&session.token).await.unwrap();
        let wire = saved.payload_json.as_ref().unwrap();
        assert!(!wire.contains("from A"));
        let plain = Key::load(&first.root, email)
            .unwrap()
            .decrypt(wire)
            .unwrap();
        assert!(plain.contains("from A") && plain.contains("from B"));
        assert!(!saved
            .payload_json
            .as_ref()
            .unwrap()
            .contains(&a.root().display().to_string()));

        // An uninitialized foreign vault (last_version == 0, non-pristine) MUST still return CONFLICT.
        let (_dc, c, third) = vault();
        c.create_note("today", "Foreign local note", "Do not overwrite", "test")
            .unwrap();
        sign_in(
            &third,
            origin.clone(),
            Auth::Login(Login {
                email: email.into(),
                password: password.into(),
                device_name: Some("Device C".into()),
                platform: Some("windows".into()),
            }),
        )
        .await
        .unwrap();
        let unsent_c = c.snapshot().unwrap();
        assert!(matches!(
            synchronize(&third, unsent_c.clone()).await,
            Err(e) if e == CONFLICT
        ));
        assert_eq!(c.snapshot().unwrap(), unsent_c);
        assert_eq!(third.load().unwrap().unwrap().last_version, 0);

        assert!(!logout(&first).await.unwrap().signed_in);
        assert!(first.load().unwrap().is_none());
        assert!(client.me(&session.token).await.is_err());
        assert_eq!(status(&second).await.unwrap().devices.len(), 2);
        server.abort();
    }

    #[test]
    fn rejects_changed_local_snapshot_or_unsafe_remote_without_modifying_vault() {
        let (_dir, v, _) = vault();
        let old = v.snapshot().unwrap();
        v.create_note("today", "Local", "saved", "test").unwrap();
        let edited = v.snapshot().unwrap();
        assert!(storage::apply(v.root(), &old, old.clone()).is_err());
        let mut unsafe_copy = edited.clone();
        unsafe_copy.topics[0].notes[0].id = "../outside".into();
        assert!(storage::apply(v.root(), &edited, unsafe_copy).is_err());
        assert_eq!(edited, v.snapshot().unwrap());
        assert!(!storage::pristine(&edited).unwrap());
    }

    #[test]
    fn preserves_custom_frontmatter_and_refuses_to_discard_it() {
        let (_dir, v, _) = vault();
        let note = v
            .create_note("today", "Local note", "original body", "test")
            .unwrap();
        let file = v
            .root()
            .join("topics/today/notes")
            .join(format!("{}.md", note.id));
        let annotated =
            fs::read_to_string(&file)
                .unwrap()
                .replacen("---\n", "---\nlocal-author: fixture\n", 1);
        fs::write(&file, &annotated).unwrap();
        let baseline = v.snapshot().unwrap();
        let mut incoming = baseline.clone();
        incoming.topics[1].summary = "Other topic changed".into();
        storage::apply(v.root(), &baseline, incoming).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), annotated);
        let current = v.snapshot().unwrap();
        let mut edit = current.clone();
        edit.topics[0].notes[0].body = "Updated elsewhere".into();
        assert!(storage::apply(v.root(), &current, edit).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), annotated);
        assert_eq!(v.snapshot().unwrap(), current);
    }

    #[test]
    fn git_checks_support_legacy_sessions_and_keep_ics_links_local() {
        let (_dir, _, access) = vault();
        let git = |args: &[&str]| {
            Command::new("git")
                .current_dir(&access.root)
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "--quiet"]).status.success());
        fs::write(
            access.root.join(".bandito/.gitignore"),
            "/cloud-session.json\n/index.db-cloud-*\n",
        )
        .unwrap();
        fs::write(access.root.join(SESSION), "{}").unwrap();
        verify_local_files_ignored(&access.root).unwrap();
        prepare_ignore(&access.root).unwrap();
        fs::write(access.root.join(CALENDARS), "[]").unwrap();
        assert!(git(&["check-ignore", "--quiet", "--", CALENDARS])
            .status
            .success());
        assert!(git(&["add", "--force", "--", CALENDARS]).status.success());
        assert!(verify_local_files_ignored(&access.root).is_err());
    }

    #[test]
    fn session_stays_ignored_and_existing_staged_session_blocks_overwrite() {
        let (_dir, _, access) = vault();
        let git = |args: &[&str]| {
            Command::new("git")
                .current_dir(&access.root)
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "--quiet"]).status.success());
        let session = Session {
            server_url: DEFAULT_SERVER.into(),
            token: "unused-test-value".into(),
            email: "demo@example.org".into(),
            display_name: "Demo".into(),
            last_version: 0,
            last_digest: None,
            encrypted: false,
            file_digests: None,
            updated_at: None,
            devices: vec![],
        };
        access.save(&session).unwrap();
        // A checkout can replace the root rules, including with a negation.
        fs::write(
            access.root.join(".gitignore"),
            "!.bandito/cloud-session.json\n",
        )
        .unwrap();
        assert!(git(&["add", "--all"]).status.success());
        assert!(git(&["ls-files", "--", SESSION]).stdout.is_empty());
        assert!(git(&["add", "--force", "--", SESSION]).status.success());
        assert!(access.save(&session).is_err());
        assert!(verify_local_files_ignored(&access.root).is_err());
        access.clear().unwrap();
        assert!(verify_local_files_ignored(&access.root).is_err());
    }

    #[test]
    fn cloud_payload_limit_is_256_mib() {
        assert_eq!(bandito_cloud::MAX_PAYLOAD_BYTES, 256 * 1024 * 1024);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn per_account_vault_isolation_and_full_workspace_sync() {
        let data = tempfile::tempdir().unwrap();
        let router = bandito_cloud::router(data.path()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        // Device 1: simulate a user's home dir with default ~/BanditoVault + active-account pointer.
        let device1 = tempfile::tempdir().unwrap();
        let home_dir = fs::canonicalize(device1.path()).unwrap();
        let default_vault = home_dir.join("BanditoVault");
        let pointer = home_dir.join("config").join("active-account.json");
        let services = Arc::new(std::sync::Mutex::new(
            crate::Services::open(default_vault.clone(), &default_vault).unwrap(),
        ));

        // Register Account A on Device 1 (claims pristine default ~/BanditoVault).
        let email_a = "alice@example.org";
        let pass_a = "alice-password-123";
        let signed_a = sign_in_isolated(
            Arc::clone(&services),
            Some(pointer.clone()),
            origin.clone(),
            Auth::Register(Register {
                email: email_a.into(),
                password: pass_a.into(),
                display_name: Some("Alice".into()),
                device_name: Some("Mac".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        assert!(signed_a.signed_in);
        let root_a = services.lock().unwrap().vault.root().to_owned();
        assert_eq!(root_a, default_vault);

        // Account A creates a note + workspace files (google-accounts, calendars, linked-repos, passwords + 2FA).
        {
            let guard = services.lock().unwrap();
            guard
                .vault
                .create_note("today", "Alice Secret Plan", "Only for Alice", "test")
                .unwrap();
            let secrets = guard.secrets().unwrap();
            secrets
                .save_password(bandito_secrets::SavePasswordInput {
                    id: None,
                    expected_updated_at: None,
                    title: "Alice GitHub".into(),
                    service_url: "https://github.com".into(),
                    username: "alice".into(),
                    category: "website".into(),
                    allow_agents: false,
                    password: "alice-gh-password".into(),
                    notes: "work account".into(),
                    totp_secret: Some("JBSWY3DPEHPK3PXP".into()),
                })
                .unwrap();
            secrets
                .set(
                    "google_oauth:acc-a",
                    r#"{"refresh_token":"tok-a"}"#,
                    "Google OAuth",
                )
                .unwrap();
        }
        let google_a = br##"[{"id":"acc-a","email":"alice@gmail.com","name":"Alice","picture":null,"color":"#E8A174","scopes":[],"connectedAt":"2026-01-01T00:00:00Z"}]"##;
        let calendars_a = br#"[{"id":"cal-a","kind":"custom_ics","name":"Alice Cal","enabled":true,"url":"https://example.org/alice.ics","eventCount":1}]"#;
        let repos_a = br#"[{"id":"repo-a","slug":"alice/brain","remoteUrl":"https://github.com/alice/brain.git","localPath":"","rootTopicId":"today","branch":"main","noteCount":1,"topicCount":1,"lastSyncedAt":null,"lastHead":null,"status":"ready","lastError":null}]"#;
        storage::replace(&root_a, Path::new(GOOGLE_ACCOUNTS), google_a).unwrap();
        storage::replace(&root_a, Path::new(CALENDARS), calendars_a).unwrap();
        storage::replace(&root_a, Path::new(".bandito/linked-repos.json"), repos_a).unwrap();

        // Account A pushes to cloud.
        {
            let access_a = Access::open(root_a.clone()).unwrap();
            let snap_a = services.lock().unwrap().vault.snapshot().unwrap();
            let pushed = synchronize(&access_a, snap_a).await.unwrap();
            assert!(matches!(pushed.action, Action::Pushed));
            assert_eq!(pushed.version, 1);
        }

        // Seed Account B on another machine (Device 2) and push Account B's own notes + workspace files.
        let (_d2, vault_b_src, access_b_src) = vault();
        let email_b = "bob@example.org";
        let pass_b = "bob-password-456";
        sign_in(
            &access_b_src,
            origin.clone(),
            Auth::Register(Register {
                email: email_b.into(),
                password: pass_b.into(),
                display_name: Some("Bob".into()),
                device_name: Some("Linux".into()),
                platform: Some("linux".into()),
            }),
        )
        .await
        .unwrap();
        vault_b_src
            .create_note("today", "Bob Roadmap", "Strictly Bob data", "test")
            .unwrap();
        let secrets_b_src = bandito_secrets::SecretVault::for_vault(vault_b_src.root()).unwrap();
        secrets_b_src
            .save_password(bandito_secrets::SavePasswordInput {
                id: None,
                expected_updated_at: None,
                title: "Bob AWS".into(),
                service_url: "https://aws.amazon.com".into(),
                username: "bob".into(),
                category: "website".into(),
                allow_agents: false,
                password: "bob-aws-secret".into(),
                notes: "prod".into(),
                totp_secret: Some("JBSWY3DPEHPK3PXP".into()),
            })
            .unwrap();
        let google_b = br##"[{"id":"acc-b","email":"bob@gmail.com","name":"Bob","picture":null,"color":"#86B5AD","scopes":[],"connectedAt":"2026-01-02T00:00:00Z"}]"##;
        let calendars_b = br#"[{"id":"cal-b","kind":"custom_ics","name":"Bob Cal","enabled":true,"url":"https://example.org/bob.ics","eventCount":3}]"#;
        storage::replace(vault_b_src.root(), Path::new(GOOGLE_ACCOUNTS), google_b).unwrap();
        storage::replace(vault_b_src.root(), Path::new(CALENDARS), calendars_b).unwrap();
        let pushed_b = synchronize(&access_b_src, vault_b_src.snapshot().unwrap())
            .await
            .unwrap();
        assert!(matches!(pushed_b.action, Action::Pushed));

        // Account A logs out on Device 1.
        {
            let access_a = Access::open(root_a.clone()).unwrap();
            let out = logout_with_pointer(&access_a, Some(&pointer))
                .await
                .unwrap();
            assert!(!out.signed_in);
            assert!(!pointer.exists());
        }

        // Account B logs in on Device 1 -> MUST get an isolated vault outside ~/BanditoVault!
        let signed_b = sign_in_isolated(
            Arc::clone(&services),
            Some(pointer.clone()),
            origin.clone(),
            Auth::Login(Login {
                email: email_b.into(),
                password: pass_b.into(),
                device_name: Some("Mac".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        assert!(signed_b.signed_in);
        let root_b = services.lock().unwrap().vault.root().to_owned();
        assert_ne!(root_b, root_a);
        assert!(root_b.starts_with(home_dir.join(ACCOUNTS_DIR)));

        // Account B cannot see any of Account A's notes or passwords.
        {
            let guard = services.lock().unwrap();
            assert!(guard.vault.search("Alice", None).unwrap().is_empty());
            assert!(guard
                .secrets()
                .unwrap()
                .list_passwords()
                .unwrap()
                .is_empty());
        }

        // Opening the empty Passwords tab before sync creates master.key; pull must still succeed!
        {
            let access_b = Access::open(root_b.clone()).unwrap();
            let snap_b = services.lock().unwrap().vault.snapshot().unwrap();
            let pulled_b = synchronize(&access_b, snap_b).await.unwrap();
            assert!(matches!(pulled_b.action, Action::Pulled));
            assert_eq!(pulled_b.version, 1);

            // Second sync immediately reports UpToDate.
            let snap_b2 = services.lock().unwrap().vault.snapshot().unwrap();
            let up_to_date = synchronize(&access_b, snap_b2).await.unwrap();
            assert!(matches!(up_to_date.action, Action::UpToDate));
        }

        // Verify Account B received all notes, Google accounts, calendars, and encrypted passwords + 2FA!
        {
            let guard = services.lock().unwrap();
            assert_eq!(guard.vault.search("Bob Roadmap", None).unwrap().len(), 1);
            assert!(guard.vault.search("Alice", None).unwrap().is_empty());
            let pwds = guard.secrets().unwrap().list_passwords().unwrap();
            assert_eq!(pwds.len(), 1);
            assert_eq!(pwds[0].title, "Bob AWS");
            assert_eq!(pwds[0].has_totp, Some(true));
            let details = guard
                .secrets()
                .unwrap()
                .reveal_password(&pwds[0].id)
                .unwrap();
            assert_eq!(details.password, "bob-aws-secret");
            assert_eq!(fs::read(root_b.join(GOOGLE_ACCOUNTS)).unwrap(), google_b);
            assert_eq!(fs::read(root_b.join(CALENDARS)).unwrap(), calendars_b);
        }

        // Verify startup resolution opens Account B's isolated vault automatically!
        assert_eq!(
            resolve_startup_vault_at(&default_vault, Some(&pointer)),
            root_b
        );

        // Log out Account B and log back into Account A -> restores Account A's original ~/BanditoVault intact!
        {
            let access_b = Access::open(root_b.clone()).unwrap();
            logout_with_pointer(&access_b, Some(&pointer))
                .await
                .unwrap();
        }
        sign_in_isolated(
            Arc::clone(&services),
            Some(pointer.clone()),
            origin.clone(),
            Auth::Login(Login {
                email: email_a.into(),
                password: pass_a.into(),
                device_name: Some("Mac".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(services.lock().unwrap().vault.root(), root_a.as_path());
        {
            let guard = services.lock().unwrap();
            assert_eq!(
                guard.vault.search("Alice Secret Plan", None).unwrap().len(),
                1
            );
            assert!(guard.vault.search("Bob Roadmap", None).unwrap().is_empty());
            let pwds = guard.secrets().unwrap().list_passwords().unwrap();
            assert_eq!(pwds.len(), 1);
            assert_eq!(pwds[0].title, "Alice GitHub");
            let details = guard
                .secrets()
                .unwrap()
                .reveal_password(&pwds[0].id)
                .unwrap();
            assert_eq!(details.password, "alice-gh-password");
            assert_eq!(fs::read(root_a.join(GOOGLE_ACCOUNTS)).unwrap(), google_a);
            assert_eq!(fs::read(root_a.join(CALENDARS)).unwrap(), calendars_a);
        }

        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pulls_legacy_plain_vault_snapshot_payload_without_workspace_files() {
        let data = tempfile::tempdir().unwrap();
        let router = bandito_cloud::router(data.path()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let (_da, a, first) = vault();
        let (_db, b, second) = vault();
        let email = "legacy@example.org";
        let password = "legacy-password-123";

        sign_in(
            &first,
            origin.clone(),
            Auth::Register(Register {
                email: email.into(),
                password: password.into(),
                display_name: Some("Legacy".into()),
                device_name: Some("Old Mac".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        a.create_note("today", "Legacy Note", "From v1.2.5", "test")
            .unwrap();

        // Push a raw plain VaultSnapshot JSON (no `workspace_files` key at all), matching v1.2.5 format.
        let session_a = first.load().unwrap().unwrap();
        let legacy_json = serde_json::to_string(&storage::portable(a.snapshot().unwrap())).unwrap();
        assert!(!legacy_json.contains("workspace_files"));
        let client = CloudClient::new(&origin).unwrap();
        let PushResult::Saved(_) = client
            .push(
                &session_a.token,
                &Push {
                    base_version: 0,
                    device_name: "Old Mac".into(),
                    payload_json: legacy_json,
                    force: false,
                },
            )
            .await
            .unwrap()
        else {
            panic!("expected push to succeed");
        };

        // New v1.2.6 device logs in and pulls the legacy payload cleanly.
        sign_in(
            &second,
            origin.clone(),
            Auth::Login(Login {
                email: email.into(),
                password: password.into(),
                device_name: Some("New Windows".into()),
                platform: Some("windows".into()),
            }),
        )
        .await
        .unwrap();
        let pulled = synchronize(&second, b.snapshot().unwrap()).await.unwrap();
        assert!(matches!(pulled.action, Action::Pulled));
        assert_eq!(b.search("Legacy Note", None).unwrap().len(), 1);
        let migrated = synchronize(&second, b.snapshot().unwrap()).await.unwrap();
        assert!(matches!(migrated.action, Action::Pushed));
        let wire = client
            .pull(&session_a.token)
            .await
            .unwrap()
            .payload_json
            .unwrap();
        assert!(!wire.contains("Legacy Note"));
        assert!(Key::load(&first.root, email)
            .unwrap()
            .decrypt(&wire)
            .unwrap()
            .contains("Legacy Note"));

        server.abort();
    }

    #[test]
    fn rejects_unsafe_or_disallowed_workspace_files_in_cloud_payload() {
        let mut bad_traversal = BTreeMap::new();
        bad_traversal.insert("../outside.txt".into(), "aGVsbG8=".into());
        assert!(storage::validate_workspace_files(&bad_traversal).is_err());

        let mut bad_session = BTreeMap::new();
        bad_session.insert(SESSION.into(), "e30=".into());
        assert!(storage::validate_workspace_files(&bad_session).is_err());

        let mut bad_owner = BTreeMap::new();
        bad_owner.insert(OWNER_EMAIL.into(), "YWJj".into());
        assert!(storage::validate_workspace_files(&bad_owner).is_err());

        let mut bad_map_traversal = BTreeMap::new();
        bad_map_traversal.insert(".bandito/linked-maps/../evil.json".into(), "e30=".into());
        assert!(storage::validate_workspace_files(&bad_map_traversal).is_err());

        let mut bad_map_ext = BTreeMap::new();
        bad_map_ext.insert(".bandito/linked-maps/abc.txt".into(), "e30=".into());
        assert!(storage::validate_workspace_files(&bad_map_ext).is_err());

        let mut valid_map = BTreeMap::new();
        valid_map.insert(
            ".bandito/linked-maps/0123456789abcdef.json".into(),
            "e30=".into(),
        );
        assert!(storage::validate_workspace_files(&valid_map).is_ok());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn concurrent_topic_creation_auto_merges_without_conflict_or_data_loss() {
        let data = tempfile::tempdir().unwrap();
        let router = bandito_cloud::router(data.path()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let (_da, a, first) = vault();
        let (_db, b, second) = vault();
        let email = "merge@example.org";
        let password = "merge-password-123";

        sign_in(
            &first,
            origin.clone(),
            Auth::Register(Register {
                email: email.into(),
                password: password.into(),
                display_name: Some("Merger".into()),
                device_name: Some("Mac".into()),
                platform: Some("macos".into()),
            }),
        )
        .await
        .unwrap();
        let initial = synchronize(&first, a.snapshot().unwrap()).await.unwrap();
        assert_eq!(initial.version, 1);

        sign_in(
            &second,
            origin.clone(),
            Auth::Login(Login {
                email: email.into(),
                password: password.into(),
                device_name: Some("Windows".into()),
                platform: Some("windows".into()),
            }),
        )
        .await
        .unwrap();
        let pulled = synchronize(&second, b.snapshot().unwrap()).await.unwrap();
        assert!(matches!(pulled.action, Action::Pulled));
        assert_eq!(pulled.version, 1);

        // Device A creates Topic X + note and pushes (v2).
        let topic_x = a.create_topic("Topic X", "Мои темы", "🚀").unwrap();
        a.create_note(&topic_x.id, "Note X", "Created on Device A", "test")
            .unwrap();
        let pushed_a = synchronize(&first, a.snapshot().unwrap()).await.unwrap();
        assert!(matches!(pushed_a.action, Action::Pushed));
        assert_eq!(pushed_a.version, 2);

        // Simultaneously, Device B (still at v1) creates Topic Y + note locally.
        let topic_y = b.create_topic("Topic Y", "Мои темы", "📌").unwrap();
        b.create_note(&topic_y.id, "Note Y", "Created on Device B", "test")
            .unwrap();

        // Device B syncs: MUST auto-merge Topic X and Topic Y with zero conflict and push v3!
        let merged_b = synchronize(&second, b.snapshot().unwrap()).await.unwrap();
        assert!(matches!(merged_b.action, Action::Pulled));
        assert_eq!(merged_b.version, 3);
        assert_eq!(b.search("Created on Device A", None).unwrap().len(), 1);
        assert_eq!(b.search("Created on Device B", None).unwrap().len(), 1);
        assert!(b.get_topic(&topic_x.id).unwrap().is_some());
        assert!(b.get_topic(&topic_y.id).unwrap().is_some());

        // Device A syncs next and pulls v3 cleanly, getting Topic Y too!
        let pulled_a = synchronize(&first, a.snapshot().unwrap()).await.unwrap();
        assert!(matches!(pulled_a.action, Action::Pulled));
        assert_eq!(pulled_a.version, 3);
        assert_eq!(a.search("Created on Device A", None).unwrap().len(), 1);
        assert_eq!(a.search("Created on Device B", None).unwrap().len(), 1);
        assert_eq!(
            storage::portable(a.snapshot().unwrap()),
            storage::portable(b.snapshot().unwrap())
        );

        server.abort();
    }
}
