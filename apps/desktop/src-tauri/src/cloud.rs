#[path = "cloud_storage.rs"]
pub(super) mod storage;

use super::{with_services, Result, Shared};
use bandito_cloud::{
    client::{CloudClient, Error, PushResult},
    model::{Device, Login, Me, Push, Register, SignedIn},
};
use bandito_core::{model::VaultSnapshot, VaultFileGuard};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::State;

const DEFAULT_SERVER: &str = "https://api.bandito.dev";
pub(super) const CALENDARS: &str = ".bandito/calendars.json";
pub(super) const GOOGLE_ACCOUNTS: &str = ".bandito/google-accounts.json";
const SESSION: &str = ".bandito/cloud-session.json";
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

async fn status(access: &Access) -> Result<CloudSessionStatus> {
    let Some(session) = access.load()? else {
        return Ok(CloudSessionStatus::signed_out());
    };
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    match client.me(&session.token).await {
        Ok(me) => Ok(session.online(me)),
        Err(e) if expired(&e) => {
            access.clear()?;
            Ok(CloudSessionStatus::signed_out())
        }
        Err(Error::Transport(_)) => Ok(session.cached()),
        Err(e) => Err(api_error(e)),
    }
}

#[tauri::command]
pub(super) async fn cloud_status(state: State<'_, Shared>) -> Result<CloudSessionStatus> {
    status(&access(&state).await?).await
}

enum Auth {
    Login(Login),
    Register(Register),
}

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
    let SignedIn {
        token,
        user,
        devices,
    } = match auth {
        Auth::Login(request) => client.login(&request).await,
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
        updated_at: None,
        devices,
    };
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

#[tauri::command]
pub(super) async fn cloud_register(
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
    sign_in(&access(&state).await?, server_url, Auth::Register(request)).await
}

#[tauri::command]
pub(super) async fn cloud_login(
    state: State<'_, Shared>,
    server_url: String,
    email: String,
    password: String,
) -> Result<CloudSessionStatus> {
    let request = Login {
        email,
        password,
        device_name: Some(device_name()),
        platform: Some(std::env::consts::OS.into()),
    };
    sign_in(&access(&state).await?, server_url, Auth::Login(request)).await
}

async fn logout(access: &Access) -> Result<CloudSessionStatus> {
    if let Ok(Some(session)) = access.load() {
        if let Ok(client) = CloudClient::new(&session.server_url) {
            let _ = client.logout(&session.token).await;
        }
    }
    access.clear()?;
    Ok(CloudSessionStatus::signed_out())
}

#[tauri::command]
pub(super) async fn cloud_logout(state: State<'_, Shared>) -> Result<CloudSessionStatus> {
    logout(&access(&state).await?).await
}

fn contents(snapshot: VaultSnapshot) -> Result<(String, String)> {
    let payload = serde_json::to_string(&storage::portable(snapshot)).map_err(|_| READ_ERROR)?;
    let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
    Ok((payload, digest))
}

async fn synchronize(access: &Access, local: VaultSnapshot) -> Result<CloudSyncResult> {
    let mut session = access
        .load()?
        .ok_or("Войдите в облако, чтобы синхронизировать память.")?;
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    let remote = client.pull(&session.token).await.map_err(api_error)?;
    let (payload, local_digest) = contents(local.clone())?;
    let (remote_snapshot, remote_digest) = match (remote.version, remote.payload_json) {
        (0, None) => (None, None),
        (1.., Some(json)) if json.len() <= bandito_cloud::MAX_PAYLOAD_BYTES => {
            let snapshot: VaultSnapshot = serde_json::from_str(&json).map_err(|_| INVALID_COPY)?;
            let (_, digest) = contents(snapshot.clone())?;
            (Some(snapshot), Some(digest))
        }
        _ => return Err(INVALID_COPY.into()),
    };
    if remote.version < session.last_version {
        return Err(CONFLICT.into());
    }
    let result = if remote_digest.as_ref() == Some(&local_digest) {
        CloudSyncResult {
            action: Action::UpToDate,
            version: remote.version,
            updated_at: remote.updated_at,
        }
    } else if remote.version > session.last_version {
        let unchanged = match session.last_digest.as_ref() {
            Some(base) => *base == local_digest,
            None => storage::pristine(&local).map_err(|_| READ_ERROR)?,
        };
        if !unchanged {
            return Err(CONFLICT.into());
        }
        let next = remote_snapshot.ok_or(INVALID_COPY)?;
        let root = access.root.clone();
        tauri::async_runtime::spawn_blocking(move || storage::apply(&root, &local, next))
            .await
            .map_err(|_| CONFLICT)?
            .map_err(|_| CONFLICT)?;
        CloudSyncResult {
            action: Action::Pulled,
            version: remote.version,
            updated_at: remote.updated_at,
        }
    } else {
        if session.last_digest.is_some() && session.last_digest != remote_digest {
            return Err(CONFLICT.into());
        }
        if payload.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
            return Err("Размер памяти превышает лимит облачной копии.".into());
        }
        let update = Push {
            base_version: remote.version,
            device_name: device_name(),
            payload_json: payload,
            force: false,
        };
        let PushResult::Saved(saved) = client
            .push(&session.token, &update)
            .await
            .map_err(api_error)?
        else {
            return Err(CONFLICT.into());
        };
        CloudSyncResult {
            action: Action::Pushed,
            version: saved.version,
            updated_at: Some(saved.updated_at),
        }
    };
    session.last_digest = if matches!(result.action, Action::Pulled) {
        remote_digest
    } else {
        Some(local_digest)
    };
    session.last_version = result.version;
    session.updated_at.clone_from(&result.updated_at);
    access.save(&session)?;
    Ok(result)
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
    let local =
        with_services(state, |s| s.vault.snapshot().map_err(|_| READ_ERROR.into())).await?;
    let mut session = access
        .load()?
        .ok_or("Войдите в облако, чтобы синхронизировать память.")?;
    let client = CloudClient::new(&session.server_url).map_err(api_error)?;
    let remote = client.pull(&session.token).await.map_err(api_error)?;
    let (payload, local_digest) = contents(local.clone())?;
    let result = match direction.as_str() {
        "push" => {
            if payload.len() > bandito_cloud::MAX_PAYLOAD_BYTES {
                return Err("Размер памяти превышает лимит облачной копии.".into());
            }
            let update = Push {
                base_version: remote.version,
                device_name: device_name(),
                payload_json: payload,
                force: true,
            };
            let PushResult::Saved(saved) = client
                .push(&session.token, &update)
                .await
                .map_err(api_error)?
            else {
                return Err(CONFLICT.into());
            };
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
            let Some(json) = remote.payload_json.filter(|j| j.len() <= bandito_cloud::MAX_PAYLOAD_BYTES) else {
                return Err(INVALID_COPY.into());
            };
            let next: VaultSnapshot = serde_json::from_str(&json).map_err(|_| INVALID_COPY)?;
            let (_, remote_digest) = contents(next.clone())?;
            let root = access.root.clone();
            tauri::async_runtime::spawn_blocking(move || storage::apply(&root, &local, next))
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
        let unsent = b.snapshot().unwrap();
        let sent = synchronize(&first, a.snapshot().unwrap()).await.unwrap();
        assert_eq!(sent.version, 2);
        assert!(matches!(synchronize(&second, unsent.clone()).await, Err(e) if e == CONFLICT));
        assert_eq!(b.snapshot().unwrap(), unsent);
        assert_eq!(second.load().unwrap().unwrap().last_version, 1);
        let client = CloudClient::new(&origin).unwrap();
        let saved = client.pull(&session.token).await.unwrap();
        assert!(saved.payload_json.as_ref().unwrap().contains("from A"));
        assert!(!saved.payload_json.as_ref().unwrap().contains("from B"));
        assert!(!saved
            .payload_json
            .as_ref()
            .unwrap()
            .contains(&a.root().display().to_string()));

        assert!(!logout(&first).await.unwrap().signed_in);
        assert!(first.load().unwrap().is_none());
        assert!(client.me(&session.token).await.is_err());
        assert_eq!(status(&second).await.unwrap().devices.len(), 1);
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
}
