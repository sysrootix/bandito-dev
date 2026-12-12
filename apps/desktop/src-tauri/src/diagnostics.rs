use super::{with_services, Result, Shared, State};
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(serde::Serialize)]
pub(super) struct Report {
    ok: bool,
    latency_ms: u64,
    tools_count: usize,
    error: Option<String>,
}

fn probe(root: &Path) -> anyhow::Result<usize> {
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .arg("--vault")
        .arg(root)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("Missing stdin")?;
    let output = child.stdout.take().context("Missing stdout")?;
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let exchange = || -> anyhow::Result<usize> {
            let mut lines = BufReader::new(output).lines();
            let mut response = |id: u32| -> anyhow::Result<Value> {
                let mut msg: Value =
                    serde_json::from_str(&lines.next().context("MCP closed the connection")??)?;
                ensure!(
                    msg["id"] == id && msg["result"].is_object(),
                    "Invalid MCP response"
                );
                Ok(msg["result"].take())
            };
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"diagnostics","version":"1"}}})
            )?;
            response(1)?;
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )?;
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})
            )?;
            Ok(response(2)?["tools"]
                .as_array()
                .context("Missing tool list")?
                .len())
        };
        let _ = send.send(exchange());
    });
    let result = recv.recv_timeout(Duration::from_secs(5));
    let _ = child.kill();
    let _ = child.wait();
    result.context("MCP timeout (5 s)")?
}

#[tauri::command]
pub(super) async fn ping_mcp_server(state: State<'_, Shared>) -> Result<Report> {
    let root = with_services(state, |s| Ok(s.vault.root().to_owned())).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let result = probe(&root);
        Report {
            ok: result.is_ok(),
            latency_ms: start.elapsed().as_millis() as u64,
            tools_count: result.as_ref().copied().unwrap_or_default(),
            error: result.err().map(|e| e.to_string()),
        }
    })
    .await
    .map_err(|e| e.to_string())
}
