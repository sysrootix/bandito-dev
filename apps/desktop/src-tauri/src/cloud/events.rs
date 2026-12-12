use super::{access, expired, CloudClient, Shared};
use serde::Deserialize;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter, Manager, State};

struct Listener {
    task: JoinHandle<()>,
    connected: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub(crate) struct CloudEvents(Mutex<Option<Listener>>);

#[tauri::command]
pub(crate) fn cloud_events_connected(events: State<'_, CloudEvents>) -> bool {
    events.0.lock().is_ok_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|l| l.connected.load(Ordering::Acquire))
    })
}

pub(super) fn stop(app: &AppHandle) {
    app.state::<CloudEvents>().0.lock().unwrap().take();
}

pub(crate) fn start(app: &AppHandle) {
    let events = app.state::<CloudEvents>();
    let mut guard = events.0.lock().unwrap();
    guard.take();
    let connected = Arc::new(AtomicBool::new(false));
    let task = tauri::async_runtime::spawn(run(app.clone(), connected.clone()));
    *guard = Some(Listener { task, connected });
}

async fn run(app: AppHandle, connected: Arc<AtomicBool>) {
    let mut delay = 1;
    loop {
        let Ok(Some(session)) = access(&app.state::<Shared>()).await.and_then(|a| a.load()) else {
            return;
        };
        let Ok(client) = CloudClient::new(&session.server_url) else {
            return;
        };
        match client.events(&session.token).await {
            Ok(mut response)
                if response
                    .headers()
                    .get("content-type")
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|v| v.split(';').next() == Some("text/event-stream")) =>
            {
                connected.store(true, Ordering::Release);
                let mut parser = Events::default();
                while let Ok(Some(chunk)) = response.chunk().await {
                    let Ok(version) = parser.feed(&chunk) else {
                        break;
                    };
                    delay = 1;
                    if let Some(version) = version {
                        // Wait for any in-flight push to persist its version so our
                        // own broadcast won't trigger a redundant full pull.
                        let Ok(Some(current)) =
                            access(&app.state::<Shared>()).await.and_then(|a| a.load())
                        else {
                            break;
                        };
                        if current.token != session.token {
                            break;
                        }
                        if version > current.last_version
                            && app.emit("bandito:cloud-version-changed", version).is_err()
                        {
                            break;
                        }
                    }
                }
                connected.store(false, Ordering::Release);
            }
            Err(e) if expired(&e) => return,
            _ => {}
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(30);
    }
}

#[derive(Default)]
struct Events {
    line: Vec<u8>,
    updated: bool,
    data: Vec<u8>,
}

#[derive(Deserialize)]
struct Update {
    version: u64,
}

impl Events {
    // Frames can straddle HTTP chunks. Coalesce complete snapshots in one chunk.
    fn feed(&mut self, chunk: &[u8]) -> Result<Option<u64>, ()> {
        let mut newest = None;
        for &byte in chunk {
            if byte != b'\n' {
                if self.line.len() + self.data.len() >= 8192 {
                    return Err(());
                }
                self.line.push(byte);
                continue;
            }
            let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
            if line.is_empty() {
                if self.updated {
                    let update: Update = serde_json::from_slice(&self.data).map_err(|_| ())?;
                    newest = newest.max(Some(update.version));
                }
                self.updated = false;
                self.data.clear();
            } else if let Some(event) = line.strip_prefix(b"event:") {
                self.updated = event.trim_ascii() == b"vault_updated";
            } else if let Some(data) = line.strip_prefix(b"data:") {
                self.data.extend_from_slice(data);
                self.data.push(b'\n');
            }
            self.line.clear();
        }
        Ok(newest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_events_ignore_comments_and_unknown_types() {
        let mut parser = Events::default();
        assert_eq!(
            parser.feed(b": heartbeat\r\n\r\nevent: other\ndata: bad\n\nevent: vault_up"),
            Ok(None)
        );
        assert_eq!(
            parser.feed(b"dated\r\ndata: {\"version\":7}\r\n\r"),
            Ok(None)
        );
        assert_eq!(parser.feed(b"\n"), Ok(Some(7)));
        assert_eq!(parser.feed(b"event:vault_updated\ndata:{\"version\":9}\n\nevent:vault_updated\ndata:{\"version\":8}\n\n"), Ok(Some(9)));
    }

    #[test]
    fn malformed_or_unbounded_stream_reconnects() {
        assert!(Events::default().feed(&[b'x'; 8193]).is_err());
        assert!(Events::default()
            .feed(b"event: vault_updated\ndata: nope\n\n")
            .is_err());
    }
}
