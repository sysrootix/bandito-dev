#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io;
use std::path::PathBuf;

/// Built-in stdio MCP server entry point so Bandito Desktop can connect to
/// Codex, Claude, Cursor, Windsurf, Gemini, and Antigravity out of the box
/// on macOS, Windows, and Linux without requiring a separate `bandito` CLI install.
fn try_run_mcp_mode() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|arg| arg == "mcp") {
        return None;
    }

    let mut vault: Option<PathBuf> = None;
    let mut topics: Option<Vec<String>> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "mcp" {
            i += 1;
            continue;
        }
        if arg == "--vault" {
            if let Some(val) = args.get(i + 1) {
                vault = Some(PathBuf::from(val));
                i += 2;
                continue;
            }
        } else if let Some(val) = arg.strip_prefix("--vault=") {
            vault = Some(PathBuf::from(val));
            i += 1;
            continue;
        } else if arg == "--topics" {
            if let Some(val) = args.get(i + 1) {
                topics = Some(
                    val.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect(),
                );
                i += 2;
                continue;
            }
        } else if let Some(val) = arg.strip_prefix("--topics=") {
            topics = Some(
                val.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
            );
            i += 1;
            continue;
        }
        i += 1;
    }

    let vault_path = vault
        .or_else(|| {
            std::env::var_os("BANDITO_VAULT")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| dirs::home_dir().map(|h| h.join("BanditoVault")));

    let Some(vault_path) = vault_path else {
        eprintln!("Bandito MCP: could not determine vault path.");
        return Some(1);
    };

    match bandito_core::Vault::open(&vault_path) {
        Ok(opened) => {
            if let Err(err) = bandito_mcp::McpServer::new(opened, topics)
                .run_stdio(io::stdin().lock(), io::stdout().lock())
            {
                eprintln!("Bandito MCP error: {err}");
                return Some(1);
            }
            Some(0)
        }
        Err(err) => {
            eprintln!("Bandito MCP: failed to open vault {}: {err}", vault_path.display());
            Some(1)
        }
    }
}

fn main() {
    if let Some(code) = try_run_mcp_mode() {
        std::process::exit(code);
    }
    bandito_desktop::run();
}
