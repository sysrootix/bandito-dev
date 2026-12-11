use anyhow::{bail, Context, Result};
use bandito_core::{model::SyncStatus, Vault};
use bandito_mcp::McpServer;
use bandito_sync::SyncEngine;
use clap::{Parser, Subcommand};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "bandito",
    version,
    about = "Manage your local Bandito memory vault"
)]
struct Cli {
    /// Folder containing your vault (defaults to BANDITO_VAULT or ~/BanditoVault).
    #[arg(long, global = true, value_name = "PATH")]
    vault: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Create a starter vault and enable local Git history.
    Init,
    /// Show the vault location, content counts, and backup status.
    Status,
    /// List topic IDs and titles.
    Topics,
    /// Add a note and save it in local Git history when enabled.
    Add {
        /// Topic ID from `bandito topics`.
        #[arg(long)]
        topic: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        body: String,
    },
    /// Search notes by title or content.
    Search { query: String },
    /// Save local changes and synchronize with the configured backup.
    Sync {
        /// Set or replace the Git origin used for backup.
        #[arg(long, value_name = "URL")]
        remote: Option<String>,
    },
    /// Restore a backup into a new or empty directory.
    Restore {
        remote_url: String,
        target_dir: PathBuf,
    },
    /// Serve the vault to an AI tool over standard input and output.
    Mcp {
        /// Restrict access to these comma-separated topic IDs.
        #[arg(long, value_delimiter = ',', value_name = "ID1,ID2")]
        topics: Option<Vec<String>>,
    },
}

fn expand_home(path: &Path) -> Result<PathBuf> {
    let Ok(relative) = path.strip_prefix("~") else {
        return Ok(path.to_owned());
    };
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .context("Cannot find your home directory. Use an absolute path.")?;
    Ok(PathBuf::from(home).join(relative))
}

fn print_sync_status(status: &SyncStatus) {
    if !status.is_git_repo {
        println!("Local history is off. Run `bandito init` to enable it.");
        return;
    }
    println!("Branch: {}", status.branch);
    println!(
        "Last commit: {}",
        status.last_commit.as_deref().unwrap_or("none yet")
    );
    println!("Changed files: {}", status.dirty_files);
    if let Some(url) = &status.remote_url {
        println!("Remote: {url}");
        println!(
            "Backup: {}",
            if status.synced {
                "up to date"
            } else {
                "pending"
            }
        );
    } else {
        println!("Remote: none. Use `bandito sync --remote <URL>` to set up a backup.");
    }
}

fn run(cli: Cli) -> Result<()> {
    let selected = match &cli.command {
        Commands::Restore { target_dir, .. } => target_dir.clone(),
        _ => cli
            .vault
            .or_else(bandito_core::vault_path_from_env)
            .unwrap_or_else(|| PathBuf::from("~/BanditoVault")),
    };
    let path = expand_home(&selected)?;
    let open =
        || Vault::open(&path).with_context(|| format!("Cannot open vault at {}", path.display()));
    let sync = SyncEngine::new(&path);

    match cli.command {
        Commands::Init => {
            let vault = open()?;
            sync.init_repo()
                .context("Cannot enable local Git history")?;
            if sync.status()?.last_commit.is_none() {
                sync.commit_all("Initialize Bandito vault")?;
            }
            println!("Vault ready at {}", vault.root().display());
        }
        Commands::Status => {
            let vault = open()?;
            let topics = vault.list_topics()?;
            let notes: usize = topics.iter().map(|topic| topic.notes.len()).sum();
            let tasks: usize = topics.iter().map(|topic| topic.tasks.len()).sum();
            println!("Vault: {}", vault.root().display());
            println!("Topics: {}\nNotes: {notes}\nTasks: {tasks}", topics.len());
            print_sync_status(&sync.status()?);
        }
        Commands::Topics => {
            for topic in open()?.list_topics()? {
                println!("{}\t{}", topic.id, topic.title);
            }
        }
        Commands::Add { topic, title, body } => {
            let vault = open()?;
            let tracked = sync.status()?.is_git_repo;
            let note = vault
                .create_note(&topic, &title, &body, "CLI")
                .with_context(|| {
                    format!("Cannot add a note to '{topic}'. Run `bandito topics` to see topic IDs")
                })?;
            if tracked {
                sync.commit_all(&format!("Add note: {}", note.title))
                    .with_context(|| {
                        format!(
                            "Note {} was saved. Run `bandito sync` to retry saving it in Git history",
                            note.id
                        )
                    })?;
            }
            println!("Added {} to {} ({})", note.title, note.topic_id, note.id);
        }
        Commands::Search { query } => {
            let hits = open()?.search(&query, None)?;
            if hits.is_empty() {
                println!("No matching notes.");
            }
            for hit in hits {
                println!(
                    "{}\t{}\t{}\n  {}",
                    hit.topic_id, hit.note_id, hit.title, hit.snippet
                );
            }
        }
        Commands::Sync { remote } => {
            if !sync.status()?.is_git_repo {
                bail!("Local history is off. Run `bandito init` for this vault, then retry.");
            }
            if let Some(url) = remote {
                sync.set_remote(&url)?;
            }
            print_sync_status(&sync.sync_remote()?);
        }
        Commands::Restore { remote_url, .. } => {
            SyncEngine::restore_from_remote(&remote_url, &path)
                .with_context(|| format!("Cannot restore vault at {}", path.display()))?;
            println!("Vault restored at {}", path.display());
        }
        Commands::Mcp { topics } => {
            McpServer::new(open()?, topics).run_stdio(io::stdin().lock(), io::stdout().lock())?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    run(Cli::parse())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_distinguishes_unrestricted_and_scoped_access() {
        for (args, expected) in [
            (vec!["bandito", "mcp"], None),
            (
                vec!["bandito", "mcp", "--topics", "work,books"],
                Some(vec!["work".to_owned(), "books".to_owned()]),
            ),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            let Commands::Mcp { topics } = cli.command else {
                panic!("expected mcp");
            };
            assert_eq!(topics, expected);
        }
    }

    #[test]
    fn vault_option_works_before_or_after_command() {
        for args in [
            ["bandito", "--vault", "test-vault", "status"],
            ["bandito", "status", "--vault", "test-vault"],
        ] {
            assert_eq!(
                Cli::try_parse_from(args).unwrap().vault.as_deref(),
                Some(Path::new("test-vault"))
            );
        }
    }
}
