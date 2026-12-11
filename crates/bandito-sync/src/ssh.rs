use anyhow::{ensure, Context, Result};
use std::net::Ipv6Addr;
use std::process::Command;

pub(crate) struct Destination<'a> {
    host: &'a str,
    user: Option<&'a str>,
    port: Option<u16>,
    path: &'a str,
}

fn valid_name(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

impl<'a> Destination<'a> {
    // Parse the raw URL. URL normalization would hide traversal and encoded separators.
    pub(crate) fn parse(url: &'a str) -> Option<Self> {
        let (authority, path) = url.strip_prefix("ssh://")?.split_once('/')?;
        let (user, host_port) = match authority.split_once('@') {
            Some((user, host)) if valid_name(user) => (Some(user), host),
            Some(_) => return None,
            None => (None, authority),
        };
        let (host, port) = if let Some(ip) = host_port.strip_prefix('[') {
            let (ip, rest) = ip.split_once(']')?;
            ip.parse::<Ipv6Addr>().ok()?;
            (
                ip,
                if rest.is_empty() {
                    None
                } else {
                    Some(rest.strip_prefix(':')?)
                },
            )
        } else {
            let (host, port) = host_port
                .split_once(':')
                .map_or((host_port, None), |(host, port)| (host, Some(port)));
            if !valid_name(host) {
                return None;
            }
            (host, port)
        };
        let port = match port {
            Some(port) if port.bytes().all(|c| c.is_ascii_digit()) => {
                Some(port.parse::<u16>().ok().filter(|p| *p != 0)?)
            }
            Some(_) => return None,
            None => None,
        };
        let segments = path.strip_prefix("~/").unwrap_or(path);
        if !segments.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._@+-".contains(&c))
        }) {
            return None;
        }
        Some(Self {
            host,
            user,
            port,
            path,
        })
    }

    fn init_command(&self) -> String {
        let path = match self.path.strip_prefix("~/") {
            Some(relative) => format!("\"$HOME\"/'{relative}'"),
            None => format!("'/{}'", self.path),
        };
        // Keep every existing Git repository unchanged. Only create the requested
        // directory (and its parents), or initialize one that is fully empty.
        format!(
            r#"set -eu
umask 077
command -v git >/dev/null
repo={path}
if [ ! -e "$repo" ] && [ ! -L "$repo" ]; then mkdir -p -- "$repo"; fi
[ -d "$repo" ] && [ ! -L "$repo" ] || exit 1
if [ "$(git --git-dir="$repo" rev-parse --is-bare-repository 2>/dev/null)" = true ]; then exit 0; fi
for entry in "$repo"/* "$repo"/.[!.]* "$repo"/..?*; do
    if [ -e "$entry" ] || [ -L "$entry" ]; then exit 1; fi
done
git init --bare -b main -- "$repo""#
        )
    }

    pub(crate) fn initialize(&self, timeout: std::time::Duration) -> Result<()> {
        let mut ssh = Command::new("ssh");
        ssh.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10"]);
        if let Some(port) = self.port {
            ssh.arg("-p").arg(port.to_string());
        }
        if let Some(user) = self.user {
            ssh.args(["-l", user]);
        }
        ssh.args(["--", self.host]).arg(self.init_command());
        let output = super::transport::output(&mut ssh, timeout)
            .context("Could not initialize the SSH repository")?;
        ensure!(
            output.status.success(),
            "Could not initialize the SSH backup. Check the server, path and write permissions."
        );
        Ok(())
    }
}

pub fn valid_ssh_remote(url: &str) -> bool {
    Destination::parse(url).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_raw_ssh_user_host_port_and_path() {
        for url in [
            "ssh://alias/~/bandito-vault.git",
            "ssh://user@host/path.git",
            "ssh://user@[::1]:2222/dir/repo.git",
        ] {
            assert!(valid_ssh_remote(url));
        }
        for url in [
            "ssh://-alias/~/r",
            "ssh://-o@host/r",
            "ssh://user:p@host/r",
            "ssh://host:0/r",
            "ssh://host:65536/r",
            "ssh://host/~/",
            "ssh://host/../r",
            "ssh://host/%2e%2e/r",
            "ssh://host/r;id",
            "ssh://host/r'quote",
            "ssh://host/path?x",
            "ssh://host//",
            "ssh://host:12a/r",
        ] {
            assert!(!valid_ssh_remote(url));
        }
    }

    #[test]
    #[cfg(unix)]
    fn remote_init_preserves_existing_files_and_repository() -> Result<()> {
        let home = tempfile::tempdir()?;
        let run = |url| {
            Command::new("sh")
                .env("HOME", home.path())
                .arg("-c")
                .arg(Destination::parse(url).unwrap().init_command())
                .output()
        };
        let url = "ssh://test/~/new/backup.git";
        assert!(run(url)?.status.success());
        let repo = home.path().join("new/backup.git");
        let head = repo.join("HEAD");
        std::fs::write(&head, "ref: refs/heads/archive\n")?;
        assert!(run(url)?.status.success());
        assert_eq!(std::fs::read_to_string(head)?, "ref: refs/heads/archive\n");
        let occupied = home.path().join("occupied");
        std::fs::create_dir(&occupied)?;
        std::fs::write(occupied.join(".keep"), "private")?;
        assert!(!run("ssh://test/~/occupied")?.status.success());
        assert!(!occupied.join("HEAD").exists());
        Ok(())
    }
}
