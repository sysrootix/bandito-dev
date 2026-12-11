//! Inventory of literal Host declarations. Never follows Include, evaluates
//! Match/ProxyCommand, or opens files mentioned in an SSH configuration.
use crate::{files, SshHostEntry};
use std::{collections::HashMap, io, path::Path};

pub(crate) fn read(path: &Path) -> io::Result<Vec<SshHostEntry>> {
    Ok(parse(&files::read(path)?))
}

fn parse(config: &str) -> Vec<SshHostEntry> {
    let mut hosts: Vec<SshHostEntry> = Vec::new();
    let mut indices = HashMap::new();
    let mut active = Vec::new();
    for line in config.lines().map(str::trim_start) {
        let Some((key, rest)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else {
            continue;
        };
        let rest = rest
            .trim_start()
            .strip_prefix('=')
            .unwrap_or(rest)
            .trim_start();
        let key = key.to_ascii_lowercase();
        if key == "host" || key == "match" {
            active.clear();
        }
        let Some(values) = shlex::split(rest) else {
            continue;
        };
        if key == "host" {
            for alias in values {
                if alias.is_empty() || alias.starts_with('!') || alias.contains(['*', '?']) {
                    continue;
                }
                let index = *indices
                    .entry(alias.to_ascii_lowercase())
                    .or_insert_with(|| {
                        hosts.push(SshHostEntry {
                            alias,
                            hostname: None,
                            user: None,
                            port: None,
                        });
                        hosts.len() - 1
                    });
                active.push(index);
            }
        } else if let [value] = values.as_slice() {
            for &index in &active {
                let host = &mut hosts[index];
                match key.as_str() {
                    "hostname" => {
                        host.hostname.get_or_insert_with(|| value.clone());
                    }
                    "user" => {
                        host.user.get_or_insert_with(|| value.clone());
                    }
                    "port" if host.port.is_none() => host.port = value.parse().ok(),
                    _ => (),
                }
            }
        }
    }
    hosts
}
