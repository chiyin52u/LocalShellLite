use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use russh::client::{Handle, Msg};
use russh::{Channel, ChannelMsg, ChannelWriteHalf};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::time::timeout;

use crate::ssh::ClientHandler;

pub type ShellWriter = Arc<ChannelWriteHalf<Msg>>;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalChunk {
    pub terminal_id: u64,
    pub data: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalClosed {
    pub terminal_id: u64,
    pub host_id: i64,
    pub reason: String,
}

pub struct OpenShell {
    pub writer: ShellWriter,
    pub pending: Vec<Vec<u8>>,
    pub reader: russh::ChannelReadHalf,
}

pub async fn open_shell(
    handle: &Handle<ClientHandler>,
    cols: u32,
    rows: u32,
) -> Result<OpenShell, String> {
    let cols = cols.max(2);
    let rows = rows.max(2);
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|_| "无法打开终端通道，连接可能已中断".to_string())?;
    channel
        .request_pty(true, "xterm-256color", cols, rows, 0, 0, &[])
        .await
        .map_err(|_| "无法申请伪终端，连接可能已中断".to_string())?;
    let mut pending = Vec::new();
    wait_success(&mut channel, &mut pending).await?;
    channel
        .request_shell(true)
        .await
        .map_err(|_| "无法启动远程 Shell，连接可能已中断".to_string())?;
    wait_success(&mut channel, &mut pending).await?;
    let (reader, writer) = channel.split();
    Ok(OpenShell {
        writer: Arc::new(writer),
        pending,
        reader,
    })
}

pub fn spawn_reader<F>(
    app: AppHandle,
    host_id: i64,
    terminal_id: u64,
    mut reader: russh::ChannelReadHalf,
    pending: Vec<Vec<u8>>,
    on_close: F,
) where
    F: FnOnce() + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        for chunk in pending {
            emit_chunk(&app, terminal_id, &chunk);
        }
        let reason = loop {
            match reader.wait().await {
                Some(ChannelMsg::Data { data }) => emit_chunk(&app, terminal_id, &data),
                Some(ChannelMsg::ExtendedData { data, .. }) => emit_chunk(&app, terminal_id, &data),
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                    break "终端已关闭".to_string();
                }
                Some(_) => {}
            }
        };
        on_close();
        let _ = app.emit(
            "terminal-closed",
            TerminalClosed {
                terminal_id,
                host_id,
                reason,
            },
        );
    });
}

pub async fn write_input(writer: &ChannelWriteHalf<Msg>, data: &str) -> Result<(), String> {
    writer
        .data_bytes(data.as_bytes().to_vec())
        .await
        .map_err(|_| "终端输入发送失败，连接可能已中断".to_string())
}

pub async fn resize(writer: &ChannelWriteHalf<Msg>, cols: u32, rows: u32) -> Result<(), String> {
    writer
        .window_change(cols.max(2), rows.max(2), 0, 0)
        .await
        .map_err(|_| "终端尺寸更新失败，连接可能已中断".to_string())
}

pub async fn close_shell(writer: &ChannelWriteHalf<Msg>) {
    let _ = writer.close().await;
}

fn emit_chunk(app: &AppHandle, terminal_id: u64, data: &[u8]) {
    let _ = app.emit(
        "terminal-data",
        TerminalChunk {
            terminal_id,
            data: base64::engine::general_purpose::STANDARD.encode(data),
        },
    );
}

async fn wait_success(
    channel: &mut Channel<Msg>,
    pending: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    loop {
        let message = timeout(Duration::from_secs(10), channel.wait())
            .await
            .map_err(|_| "等待终端就绪超时".to_string())?;
        match message {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::Failure) => return Err("服务器拒绝打开交互式终端".into()),
            Some(ChannelMsg::Data { data }) => pending.push(data.to_vec()),
            Some(ChannelMsg::ExtendedData { data, .. }) => pending.push(data.to_vec()),
            Some(ChannelMsg::Close) | None => return Err("终端通道已关闭".into()),
            Some(_) => {}
        }
    }
}
