use super::{meta_path, repo_id, LinkedRepo, RepoTarget, Result, Vault};
use bandito_sync::github_credentials;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const INVALID: &str = "Укажите репозиторий GitHub в формате owner/repo или его HTTPS/SSH-адрес.";
const CHECKOUT: &str = "Локальная папка связи изменилась. Проверьте адрес, ветку и каталог Git.";
const DIRTY: &str =
    "В локальной копии есть несохранённые изменения. Сохраните их перед синхронизацией.";
const NETWORK: &str =
    "GitHub не подтвердил синхронизацию. Проверьте сеть, доступ к репозиторию и расхождения веток.";

impl RepoTarget {
    pub(super) fn parse(input: &str) -> Result<Self> {
        let raw = crate::github_slug(input);
        let slug = raw.unwrap_or(input);
        validate_slug(slug)?;
        Ok(Self {
            slug: slug.to_owned(),
            url: if raw.is_some() {
                input.to_owned()
            } else {
                format!("https://github.com/{slug}.git")
            },
            use_gh: raw.is_none(),
        })
    }
}
fn validate_slug(slug: &str) -> Result<()> {
    let (owner, name) = slug.split_once('/').ok_or(INVALID)?;
    if owner.is_empty()
        || owner.len() > 39
        || owner.starts_with('-')
        || owner.ends_with('-')
        || !owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || name.is_empty()
        || name.len() > 100
        || name.starts_with('-')
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
    {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn checkout_path(vault: &Vault, slug: &str) -> Result<PathBuf> {
    validate_slug(slug)?;
    meta_path(
        vault,
        &Path::new(".bandito/linked").join(slug.to_ascii_lowercase().replace('/', "__")),
    )
}

// Keep credentials and raw command diagnostics out of stored errors. Redirect
// stdout to a private temporary file so a long listing cannot deadlock a pipe.
fn run_output(cmd: &mut Command, message: &str) -> Result<File> {
    let mut stdout = tempfile::tempfile().map_err(|_| message)?;
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes -oConnectTimeout=10")
        .env("GIT_EDITOR", "true")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(stdout.try_clone().map_err(|_| message)?);
    cmd.env(
        "GIT_ALLOW_PROTOCOL",
        if cfg!(test) {
            "https:ssh:file"
        } else {
            "https:ssh"
        },
    );
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        cmd.env_remove(key);
    }
    match bandito_sync::wait_for_command(cmd, Duration::from_secs(60)) {
        Ok(status) if status.success() => (),
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            return Err("Git не ответил вовремя. Повторите синхронизацию.".into());
        }
        _ => return Err(message.into()),
    }
    stdout.seek(SeekFrom::Start(0)).map_err(|_| message)?;
    Ok(stdout)
}

fn run_bytes(cmd: &mut Command, message: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    run_output(cmd.env("GIT_LITERAL_PATHSPECS", "1"), message)?
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| message)?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err("Список файлов Git слишком велик.".into());
    }
    Ok(bytes)
}

fn run(cmd: &mut Command, message: &str) -> Result<String> {
    Ok(String::from_utf8_lossy(&run_bytes(cmd, message)?)
        .trim_end_matches('\n')
        .to_string())
}

fn git_cmd(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir).args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "submodule.recurse=false",
        "-c",
        "commit.gpgSign=false",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "user.name=Bandito",
        "-c",
        "user.email=bandito@localhost",
        "--git-dir=.git",
        "--work-tree=.",
    ]);
    cmd
}
pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let error = match args.first().copied() {
        Some("push" | "pull" | "fetch") => NETWORK,
        _ => "Не удалось выполнить операцию в локальной копии Git.",
    };
    let mut cmd = git_cmd(dir);
    if matches!(args.first(), Some(&"fetch" | &"pull" | &"push")) {
        github_credentials(&mut cmd, crate::discovery::executable("gh").as_deref());
    }
    run(cmd.args(args), error)
}
/// History can exceed the in-memory limit for a single Git command. The caller
/// reads this private file one NUL-delimited record at a time.
pub(super) fn history(dir: &Path) -> Result<File> {
    run_output(
        git_cmd(dir).env("GIT_LITERAL_PATHSPECS", "0").args([
            "log",
            "--topo-order",
            "--format=%x00%ct",
            "--name-only",
            "-z",
            "--no-renames",
            "--diff-merges=combined",
            "--diff-filter=AM",
            "HEAD",
            "--",
            ":(icase,glob)**/*.md",
        ]),
        "Не удалось прочитать историю файлов Git.",
    )
}

fn no_operation(dir: &Path) -> Result<()> {
    for name in [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_START",
        "index.lock",
        "commondir",
        "gitdir",
    ] {
        if dir.join(".git").join(name).symlink_metadata().is_ok() {
            return Err("В локальной копии идёт другая операция Git.".into());
        }
    }
    Ok(())
}

pub(super) fn clone_or_reuse(target: &RepoTarget, dir: &Path) -> Result<()> {
    if dir.exists() {
        if !dir
            .join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
        {
            return Err(CHECKOUT.into());
        }
        verify_origin(dir, &target.url)?;
        return git_clean(dir);
    }
    let stage = tempfile::Builder::new()
        .prefix("clone-")
        .tempdir_in(dir.parent().ok_or(CHECKOUT)?)
        .map_err(|_| CHECKOUT)?;
    let gh = crate::discovery::executable("gh");
    let mut dest = stage.path().join("checkout");
    let cloned = target.use_gh
        && gh.as_ref().is_some_and(|binary| {
            run(
                Command::new(binary)
                    .env("GH_HOST", "github.com")
                    .env("GH_NO_UPDATE_NOTIFIER", "1")
                    .args(["repo", "clone", &target.slug])
                    .arg(&dest)
                    .args([
                        "--",
                        "--single-branch",
                        "--no-checkout",
                        "--no-recurse-submodules",
                    ]),
                NETWORK,
            )
            .is_ok()
        });
    if !cloned {
        // gh may be installed but signed out. Leave any partial clone in the
        // temporary directory and let Git use SSH or the configured HTTPS login.
        dest = stage.path().join("git-checkout");
        let mut cmd = Command::new("git");
        github_credentials(&mut cmd, gh.as_deref());
        run(
            cmd.args([
                "-c",
                "core.hooksPath=/dev/null",
                "clone",
                "--single-branch",
                "--no-local",
                "--no-checkout",
                "--no-recurse-submodules",
                "--",
                &target.url,
            ])
            .arg(&dest),
            NETWORK,
        )?;
    }
    verify_origin(&dest, &target.url)?;
    // Git receives the complete commit graph/tree for a normal rebase. Sparse
    // checkout materializes only Markdown; hooks/submodules are never activated.
    git(
        &dest,
        &[
            "sparse-checkout",
            "set",
            "--no-cone",
            "--",
            "*.[mM][dD]",
            "!**/.*",
            "!**/.*/**",
            "!**/bin/**",
            "!**/assets/**",
            "!**/dist/**",
            "!**/target/**",
            "!**/node_modules/**",
            "!**/secrets/**",
            "!*.[sS][oO][pP][sS].*",
        ],
    )?;
    if head(&dest)?.is_some() {
        git(&dest, &["checkout", "--quiet"])?;
    } else {
        // An unborn repository may have no fetch refspec.
        git(
            &dest,
            &[
                "config",
                "--local",
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/origin/*",
            ],
        )?;
    }
    fs::rename(dest, dir).map_err(|_| CHECKOUT.into())
}
fn verify_origin(dir: &Path, url: &str) -> Result<()> {
    for cmd in [
        vec!["remote", "get-url", "--all", "origin"],
        vec!["remote", "get-url", "--push", "--all", "origin"],
    ] {
        let value = git(dir, &cmd)?;
        if value.is_empty()
            || !value.lines().all(|v| {
                v == url
                    || crate::github_slug(url)
                        .zip(crate::github_slug(v))
                        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            })
        {
            return Err(CHECKOUT.into());
        }
    }
    Ok(())
}

pub(super) fn verify_checkout(vault: &Vault, r: &LinkedRepo) -> Result<PathBuf> {
    let dir = checkout_path(vault, &r.slug)?;
    let valid_target =
        crate::github_slug(&r.remote_url).is_some_and(|slug| slug.eq_ignore_ascii_case(&r.slug));
    #[cfg(test)]
    let valid_target = valid_target || Path::new(&r.remote_url).is_absolute();
    if !valid_target
        || dir != Path::new(&r.local_path)
        || r.id != repo_id(&r.slug)
        || !dir
            .join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
    {
        return Err(CHECKOUT.into());
    }
    no_operation(&dir)?;
    verify_origin(&dir, &r.remote_url)?;
    if git(&dir, &["symbolic-ref", "HEAD"])? != format!("refs/heads/{}", r.branch)
        || git(
            &dir,
            &["config", "--get", &format!("branch.{}.remote", r.branch)],
        )? != "origin"
        || git(
            &dir,
            &["config", "--get", &format!("branch.{}.merge", r.branch)],
        )? != format!("refs/heads/{}", r.branch)
    {
        return Err(CHECKOUT.into());
    }
    match tracking(&dir)? {
        Some(upstream) if upstream != format!("refs/remotes/origin/{}", r.branch) => {
            return Err(CHECKOUT.into())
        }
        None if r.last_head.is_some() => return Err(CHECKOUT.into()),
        _ => (),
    }
    Ok(dir)
}
pub(super) fn git_clean(dir: &Path) -> Result<()> {
    // status deliberately hides these entries. A sparse path is normally
    // absent. If one exists, treat it like any other uncommitted local file.
    let flags = git(dir, &["ls-files", "-v", "-z"])?;
    for entry in flags.split_terminator('\0') {
        let (flag, path) = entry.split_once(' ').ok_or(CHECKOUT)?;
        if flag.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || (flag == "S" && dir.join(path).symlink_metadata().is_ok())
        {
            return Err(DIRTY.into());
        }
    }
    if !git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )?
    .is_empty()
    {
        return Err(DIRTY.into());
    }
    Ok(())
}
pub(super) fn head(dir: &Path) -> Result<Option<String>> {
    match git(dir, &["rev-parse", "--verify", "HEAD"]) {
        Ok(rev) => Ok(Some(rev)),
        Err(_) if git(dir, &["for-each-ref", "--count", "1", "refs/heads"])?.is_empty() => Ok(None),
        Err(e) => Err(e),
    }
}
fn tracking(dir: &Path) -> Result<Option<String>> {
    let refs = git(
        dir,
        &[
            "for-each-ref",
            "--count",
            "1",
            "--format=%(refname)",
            "refs/remotes/origin",
        ],
    )?;
    if refs.is_empty() {
        return Ok(None);
    }
    git(dir, &["rev-parse", "--symbolic-full-name", "@{u}"]).map(Some)
}
fn outgoing_range(dir: &Path) -> Result<&'static str> {
    Ok(if tracking(dir)?.is_some() {
        "@{u}..HEAD"
    } else {
        "HEAD"
    })
}
pub(super) fn ahead(dir: &Path) -> Result<usize> {
    if head(dir)?.is_none() {
        return Ok(0);
    }
    git(dir, &["rev-list", "--count", outgoing_range(dir)?])?
        .parse()
        .map_err(|_| CHECKOUT.into())
}
pub(super) fn pull(dir: &Path, branch: &str) -> Result<()> {
    // Older versions cloned just 50 commits. Recover the full branch history
    // before dating those notes, including when the branch tip has not moved.
    let mut fetch = vec!["fetch", "--no-recurse-submodules"];
    if git(dir, &["rev-parse", "--is-shallow-repository"])? == "true" {
        fetch.push("--unshallow");
    }
    fetch.push("origin");
    git(dir, &fetch)?;
    if tracking(dir)?.is_none() {
        return Ok(());
    }
    if let Err(error) = git(
        dir,
        &[
            "pull",
            "--rebase",
            "--autostash",
            "--no-recurse-submodules",
            "origin",
            &format!("refs/heads/{branch}"),
        ],
    ) {
        if dir.join(".git/rebase-merge").exists() || dir.join(".git/rebase-apply").exists() {
            git(dir, &["rebase", "--abort"])?;
            return Err("Правки GitHub и Bandito пересеклись. Обе версии сохранены в Git. Разрешите конфликт в локальной копии.".into());
        }
        return Err(error);
    }
    git_clean(dir)
}
/// A separate writer can commit unrelated files in the managed checkout.
/// Inspect every outgoing commit, including intermediate versions later deleted.
pub(super) fn check_outgoing(dir: &Path) -> Result<()> {
    const BLOCKED:&str="Среди неотправленных коммитов есть изменения вне разрешённых Markdown-файлов. Проверьте локальную историю Git.";
    let revisions = git(dir, &["rev-list", outgoing_range(dir)?])?;
    let mut checked = std::collections::HashSet::new();
    for rev in revisions.lines() {
        let diff = git(
            dir,
            &[
                "diff-tree",
                "--no-commit-id",
                "--root",
                "-m",
                "-r",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "-z",
                rev,
            ],
        )?;
        let mut fields = diff.split_terminator('\0');
        while let Some(header) = fields.next() {
            let path = fields.next().ok_or(BLOCKED)?;
            if !super::import::allowed_file(Path::new(path)) {
                return Err(BLOCKED.into());
            }
            let mut info = header.trim_start_matches(':').split_whitespace();
            for mode in info.by_ref().take(2) {
                if !matches!(mode, "100644" | "100755" | "000000") {
                    return Err(BLOCKED.into());
                }
            }
            let oid = info.nth(1).ok_or(BLOCKED)?;
            if oid.bytes().all(|b| b == b'0') || !checked.insert(oid.to_string()) {
                continue;
            }
            let size: usize = git(dir, &["cat-file", "-s", oid])?
                .parse()
                .map_err(|_| BLOCKED)?;
            if size > 512 * 1024 {
                return Err(BLOCKED.into());
            }
            let bytes = run_bytes(git_cmd(dir).args(["cat-file", "blob", oid]), BLOCKED)?;
            if bytes
                .iter()
                .any(|b| *b < 32 && !matches!(b, b'\n' | b'\r' | b'\t'))
                || std::str::from_utf8(&bytes).is_err()
            {
                return Err(BLOCKED.into());
            }
        }
    }
    Ok(())
}

pub(super) fn can_remove(dir: &Path, branch: &str) -> Result<()> {
    git_clean(dir)?;
    let expected_head = if head(dir)?.is_some() {
        format!("refs/heads/{branch}")
    } else {
        String::new()
    };
    if ahead(dir)? != 0
        || !git(dir, &["stash", "list"])?.is_empty()
        || git(dir, &["for-each-ref", "--format=%(refname)", "refs/heads"])? != expected_head
        || git(dir, &["worktree", "list", "--porcelain"])?
            .lines()
            .filter(|s| s.starts_with("worktree "))
            .count()
            != 1
    {
        return Err(
            "В локальной копии есть неотправленные коммиты, ветки или отложенные изменения.".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_input_before_invoking_a_process() {
        for input in [
            "-x/repo",
            " me/brain",
            "me/repo\n",
            "me/../etc",
            "git@other.org:me/repo",
            "https://github.com/me/repo?token=x",
            "file:///tmp/x",
            "me/.",
            "me/repo:branch",
            "ssh://git@github.com/me/-mirror",
        ] {
            assert!(RepoTarget::parse(input).is_err(), "{input:?}");
        }
        for input in [
            "me/brain",
            "git@github.com:me/brain.git",
            "https://github.com/me/brain.git",
            "ssh://git@github.com/me/brain.git",
        ] {
            assert_eq!(RepoTarget::parse(input).unwrap().slug, "me/brain");
        }
    }
}
