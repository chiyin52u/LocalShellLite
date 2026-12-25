mod archive;
mod dialog;
mod metrics;
mod secrets;
pub mod sftp;
pub mod ssh;
pub mod store;
pub mod terminal;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use russh::client::Handle;
use russh_sftp::client::SftpSession;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{mpsc, oneshot};

use ssh::{AuthMaterial, ClientHandler, ConnectRequest, PendingChallenge};
use store::{Group, Host, HostInput};
use terminal::ShellWriter;

struct LiveSession {
    handle: Arc<tokio::sync::Mutex<Handle<ClientHandler>>>,
    fingerprint: String,
    generation: u64,
}

struct TerminalSlot {
    host_id: i64,
    writer: ShellWriter,
}

struct TransferSlot {
    host_id: i64,
    cancel: Arc<AtomicBool>,
}

struct AppState {
    db: Mutex<rusqlite::Connection>,
    sessions: tokio::sync::Mutex<HashMap<i64, LiveSession>>,
    terminals: Arc<tokio::sync::Mutex<HashMap<u64, TerminalSlot>>>,
    sftps: tokio::sync::Mutex<HashMap<i64, Arc<SftpSession>>>,
    metrics: Arc<tokio::sync::Mutex<HashMap<i64, metrics::MetricsSession>>>,
    transfers: Mutex<HashMap<u64, TransferSlot>>,
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    next_terminal: AtomicU64,
    next_transfer: AtomicU64,
    next_session: AtomicU64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionInfo {
    host_id: i64,
    fingerprint: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    groups: Vec<Group>,
    hosts: Vec<Host>,
    connections: Vec<ConnectionInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalInfo {
    terminal_id: u64,
    host_id: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferProgress {
    transfer_id: u64,
    host_id: i64,
    direction: String,
    name: String,
    remote_path: String,
    local_path: String,
    transferred: u64,
    total: u64,
    speed: u64,
    status: String,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionClosed {
    host_id: i64,
    reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartTransfer {
    started: bool,
    exists: bool,
    transfer_id: Option<u64>,
    name: String,
}

#[tauri::command]
async fn snapshot(state: State<'_, AppState>) -> Result<Snapshot, String> {
    let groups;
    let hosts;
    {
        let db = state.db.lock().map_err(|_| "数据库忙碌")?;
        groups = store::list_groups(&db)?;
        hosts = store::list_hosts(&db)?;
    }
    let sessions = state.sessions.lock().await;
    Ok(Snapshot {
        groups,
        hosts,
        connections: sessions
            .iter()
            .map(|(id, session)| ConnectionInfo {
                host_id: *id,
                fingerprint: session.fingerprint.clone(),
            })
            .collect(),
    })
}

#[tauri::command]
fn save_group(state: State<AppState>, id: Option<i64>, name: String) -> Result<Group, String> {
    let db = state.db.lock().map_err(|_| "数据库忙碌")?;
    store::save_group(&db, id, &name)
}

#[tauri::command]
fn delete_group(state: State<AppState>, id: i64) -> Result<(), String> {
    let db = state.db.lock().map_err(|_| "数据库忙碌")?;
    store::delete_group(&db, id)
}

#[tauri::command]
fn save_host(state: State<AppState>, input: HostInput) -> Result<Host, String> {
    let db = state.db.lock().map_err(|_| "数据库忙碌")?;
    store::save_host(&db, input)
}

#[tauri::command]
async fn delete_host(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    if state.sessions.lock().await.contains_key(&id) {
        return Err("请先断开该主机再删除".into());
    }
    let db = state.db.lock().map_err(|_| "数据库忙碌")?;
    store::delete_host(&db, id)
}

#[tauri::command]
fn answer_host_key(state: State<AppState>, request_id: String, accept: bool) -> Result<(), String> {
    let sender = state
        .pending
        .lock()
        .map_err(|_| "确认状态忙碌")?
        .remove(&request_id)
        .ok_or_else(|| "指纹确认已过期".to_string())?;
    let _ = sender.send(accept);
    Ok(())
}

#[tauri::command]
async fn connect_host(app: AppHandle, id: i64) -> Result<ConnectionInfo, String> {
    let state = app.state::<AppState>();
    if state.sessions.lock().await.contains_key(&id) {
        return Err("该主机已经连接".into());
    }

    let (secret, known) = {
        let db = state.db.lock().map_err(|_| "数据库忙碌")?;
        let secret = store::load_host_secret(&db, id)?;
        let known = store::known_host(&db, &secret.host.host, secret.host.port)?;
        (secret, known)
    };

    let auth = if secret.host.auth_method == "private_key" {
        let pem = if let Some(pem) = secret.private_key {
            pem
        } else {
            let path = secret
                .host
                .private_key_path
                .clone()
                .ok_or_else(|| "未保存私钥".to_string())?;
            let pem = store::read_private_key(&path)?;
            let db = state.db.lock().map_err(|_| "数据库忙碌")?;
            store::remember_private_key(&db, id, &pem)?;
            pem
        };
        AuthMaterial::PrivateKey {
            pem,
            passphrase: secret.passphrase,
        }
    } else {
        let password = secret
            .password
            .ok_or_else(|| "该主机没有保存密码".to_string())?;
        AuthMaterial::Password(password)
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<PendingChallenge>();
    let app_for_prompt = app.clone();
    let prompt_task = tauri::async_runtime::spawn(async move {
        while let Some(challenge) = rx.recv().await {
            let request_id = challenge.prompt.request_id.clone();
            let (answer_tx, answer_rx) = oneshot::channel();
            {
                let state = app_for_prompt.state::<AppState>();
                let inserted = state.pending.lock();
                if let Ok(mut pending) = inserted {
                    pending.insert(request_id.clone(), answer_tx);
                }
            }
            if app_for_prompt.emit("host-key", &challenge.prompt).is_err() {
                let _ = challenge.reply.send(false);
                continue;
            }
            let accepted = answer_rx.await.unwrap_or(false);
            let _ = challenge.reply.send(accepted);
            {
                let state = app_for_prompt.state::<AppState>();
                let removed = state.pending.lock();
                if let Ok(mut pending) = removed {
                    pending.remove(&request_id);
                }
            }
        }
    });

    let connected = ssh::connect(
        ConnectRequest {
            host: secret.host.host.clone(),
            port: secret.host.port,
            username: secret.host.username.clone(),
            auth,
            known,
        },
        tx,
    )
    .await;
    prompt_task.abort();

    let connected = connected.map_err(|err| err.message)?;
    if connected.accepted_new_key {
        let db = state.db.lock().map_err(|_| "数据库忙碌")?;
        store::save_known_host(&db, &secret.host.host, secret.host.port, &connected.key)?;
    }

    let info = ConnectionInfo {
        host_id: id,
        fingerprint: connected.key.fingerprint.clone(),
    };
    let generation = state.next_session.fetch_add(1, Ordering::Relaxed) + 1;
    state.sessions.lock().await.insert(
        id,
        LiveSession {
            handle: Arc::new(tokio::sync::Mutex::new(connected.handle)),
            fingerprint: connected.key.fingerprint,
            generation,
        },
    );
    let mut closed = connected.closed;
    let watch_app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = closed.recv().await;
        drop_dead_session(&watch_app, id, generation).await;
    });
    Ok(info)
}

#[tauri::command]
async fn open_terminal(
    app: AppHandle,
    host_id: i64,
    cols: u32,
    rows: u32,
) -> Result<TerminalInfo, String> {
    let state = app.state::<AppState>();
    let handle = session_handle(&state, host_id).await?;
    let opened = {
        let handle = handle.lock().await;
        if handle.is_closed() {
            return Err("连接已中断".into());
        }
        terminal::open_shell(&handle, cols, rows).await?
    };
    start_metrics(app.clone(), host_id).await;
    let terminal_id = state.next_terminal.fetch_add(1, Ordering::Relaxed) + 1;
    state.terminals.lock().await.insert(
        terminal_id,
        TerminalSlot {
            host_id,
            writer: opened.writer.clone(),
        },
    );
    let terminals = state.terminals.clone();
    terminal::spawn_reader(
        app.clone(),
        host_id,
        terminal_id,
        opened.reader,
        opened.pending,
        move || {
            tauri::async_runtime::spawn(async move {
                terminals.lock().await.remove(&terminal_id);
            });
        },
    );
    Ok(TerminalInfo {
        terminal_id,
        host_id,
    })
}

#[tauri::command]
async fn terminal_input(
    state: State<'_, AppState>,
    terminal_id: u64,
    data: String,
) -> Result<(), String> {
    let writer = state
        .terminals
        .lock()
        .await
        .get(&terminal_id)
        .map(|slot| slot.writer.clone())
        .ok_or_else(|| "终端已关闭".to_string())?;
    terminal::write_input(&writer, &data).await
}

#[tauri::command]
async fn terminal_resize(
    state: State<'_, AppState>,
    terminal_id: u64,
    cols: u32,
    rows: u32,
) -> Result<(), String> {
    let writer = state
        .terminals
        .lock()
        .await
        .get(&terminal_id)
        .map(|slot| slot.writer.clone())
        .ok_or_else(|| "终端已关闭".to_string())?;
    terminal::resize(&writer, cols, rows).await
}

#[tauri::command]
async fn close_terminal(state: State<'_, AppState>, terminal_id: u64) -> Result<(), String> {
    let slot = state.terminals.lock().await.remove(&terminal_id);
    if let Some(slot) = slot {
        terminal::close_shell(&slot.writer).await;
    }
    Ok(())
}

#[tauri::command]
async fn disconnect_host(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    close_host_session(&state, id).await;
    Ok(())
}

#[tauri::command]
async fn sftp_list(
    state: State<'_, AppState>,
    host_id: i64,
    path: Option<String>,
) -> Result<sftp::RemoteListing, String> {
    let session = ensure_sftp(&state, host_id).await?;
    let path = match path {
        Some(path) if !path.trim().is_empty() => path,
        _ => sftp::home(&session).await?,
    };
    sftp::list(&session, &path).await
}

#[tauri::command]
async fn host_system(state: State<'_, AppState>, host_id: i64) -> Result<SystemInfo, String> {
    let handle = session_handle(&state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    let text = exec_text(&handle, "cat /etc/os-release").await?;
    parse_os_release(&text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemInfo {
    id: String,
    name: String,
    version: String,
}

async fn exec_text(handle: &Handle<ClientHandler>, command: &str) -> Result<String, String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|_| "无法读取系统信息，连接可能已中断".to_string())?;
    channel
        .exec(true, command)
        .await
        .map_err(|_| "无法读取系统信息，连接可能已中断".to_string())?;
    let mut output = Vec::new();
    let finished = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        loop {
            match channel.wait().await {
                Some(russh::ChannelMsg::Data { data }) => output.extend_from_slice(&data),
                Some(russh::ChannelMsg::ExtendedData { data, .. }) => {
                    output.extend_from_slice(&data)
                }
                Some(russh::ChannelMsg::Eof) | Some(russh::ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
    })
    .await;
    if finished.is_err() {
        return Err("读取系统信息超时".into());
    }
    String::from_utf8(output).map_err(|_| "系统信息无法识别".into())
}

fn parse_os_release(text: &str) -> Result<SystemInfo, String> {
    let mut id = String::new();
    let mut name = String::new();
    let mut version = String::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        match key {
            "ID" => id = value,
            "NAME" => name = value,
            "VERSION_ID" => version = value,
            "PRETTY_NAME" if name.is_empty() => name = value,
            _ => {}
        }
    }
    if id.is_empty() && name.is_empty() {
        return Err("服务器没有返回系统类型".into());
    }
    if name.is_empty() {
        name = id.clone();
    }
    Ok(SystemInfo { id, name, version })
}

#[tauri::command]
async fn sftp_create_file(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    name: String,
) -> Result<String, String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::create_file(&session, &path, &name).await
}

#[tauri::command]
async fn sftp_read_text(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
) -> Result<String, String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::read_text(&session, &path).await
}

#[tauri::command]
async fn sftp_write_text(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    content: String,
) -> Result<(), String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::write_text(&session, &path, &content).await
}

#[tauri::command]
async fn sftp_mkdir(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    name: String,
) -> Result<(), String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::mkdir(&session, &path, &name).await
}

#[tauri::command]
async fn sftp_rename(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    new_name: String,
) -> Result<(), String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::rename(&session, &path, &new_name).await
}

#[tauri::command]
async fn sftp_remove(state: State<'_, AppState>, host_id: i64, path: String) -> Result<(), String> {
    let session = ensure_sftp(&state, host_id).await?;
    sftp::remove(&session, &path).await
}

#[tauri::command]
async fn sftp_compress(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    archive_name: String,
    overwrite: bool,
) -> Result<archive::ArchiveReady, String> {
    let session = ensure_sftp(&state, host_id).await?;
    let handle = session_handle(&state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    archive::compress(&handle, &session, &path, &archive_name, overwrite).await
}

#[tauri::command]
async fn sftp_extract(
    state: State<'_, AppState>,
    host_id: i64,
    path: String,
    overwrite: bool,
) -> Result<archive::ArchiveReady, String> {
    let session = ensure_sftp(&state, host_id).await?;
    let handle = session_handle(&state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    archive::extract(&handle, &session, &path, overwrite).await
}

#[tauri::command]
async fn pick_upload_files() -> Result<Option<Vec<String>>, String> {
    dialog::pick_open_files().await
}

#[tauri::command]
async fn pick_private_key() -> Result<Option<String>, String> {
    dialog::pick_private_key().await
}

#[tauri::command]
async fn pick_download_path(suggested_name: String) -> Result<Option<String>, String> {
    dialog::pick_save_path(suggested_name).await
}

#[tauri::command]
async fn sftp_start_upload(
    app: AppHandle,
    host_id: i64,
    remote_dir: String,
    local_path: String,
    overwrite: bool,
) -> Result<StartTransfer, String> {
    let name = std::path::Path::new(&local_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "无法识别本地文件名".to_string())?
        .to_string();
    let remote_path = sftp::join_remote(&remote_dir, &name);
    let session = ensure_sftp(&app.state::<AppState>(), host_id).await?;
    if !overwrite && sftp::remote_exists(&session, &remote_path).await? {
        return Ok(StartTransfer {
            started: false,
            exists: true,
            transfer_id: None,
            name,
        });
    }
    let transfer_id = spawn_transfer(
        app,
        host_id,
        "upload",
        name.clone(),
        remote_path,
        local_path,
        session,
    )?;
    Ok(StartTransfer {
        started: true,
        exists: false,
        transfer_id: Some(transfer_id),
        name,
    })
}

#[tauri::command]
async fn sftp_start_download(
    app: AppHandle,
    host_id: i64,
    remote_path: String,
    local_path: String,
    overwrite: bool,
) -> Result<StartTransfer, String> {
    let name = sftp::file_name(&remote_path);
    if !overwrite && tokio::fs::try_exists(&local_path).await.unwrap_or(false) {
        return Ok(StartTransfer {
            started: false,
            exists: true,
            transfer_id: None,
            name,
        });
    }
    let session = ensure_sftp(&app.state::<AppState>(), host_id).await?;
    sftp::remote_file_size(&session, &remote_path).await?;
    let transfer_id = spawn_transfer(
        app,
        host_id,
        "download",
        name.clone(),
        remote_path,
        local_path,
        session,
    )?;
    Ok(StartTransfer {
        started: true,
        exists: false,
        transfer_id: Some(transfer_id),
        name,
    })
}

#[tauri::command]
fn sftp_cancel(state: State<AppState>, transfer_id: u64) -> Result<(), String> {
    let transfers = state.transfers.lock().map_err(|_| "传输状态忙碌")?;
    let slot = transfers
        .get(&transfer_id)
        .ok_or_else(|| "传输任务不存在".to_string())?;
    slot.cancel.store(true, Ordering::Relaxed);
    Ok(())
}

async fn close_host_session(state: &AppState, id: i64) {
    cancel_host_transfers(state, id);
    let closing: Vec<ShellWriter> = {
        let mut terminals = state.terminals.lock().await;
        let ids: Vec<u64> = terminals
            .iter()
            .filter(|(_, slot)| slot.host_id == id)
            .map(|(terminal_id, _)| *terminal_id)
            .collect();
        ids.into_iter()
            .filter_map(|terminal_id| terminals.remove(&terminal_id).map(|slot| slot.writer))
            .collect()
    };
    for writer in closing {
        terminal::close_shell(&writer).await;
    }
    state.sftps.lock().await.remove(&id);
    stop_metrics(state, id).await;
    let session = state.sessions.lock().await.remove(&id);
    if let Some(session) = session {
        let handle = session.handle.lock().await;
        ssh::disconnect(&handle).await;
    }
}

async fn drop_dead_session(app: &AppHandle, host_id: i64, generation: u64) {
    let state = app.state::<AppState>();
    let still_current = state
        .sessions
        .lock()
        .await
        .get(&host_id)
        .is_some_and(|session| session.generation == generation);
    if !still_current {
        return;
    }
    close_host_session(&state, host_id).await;
    let _ = app.emit(
        "session-closed",
        SessionClosed {
            host_id,
            reason: "连接已中断".into(),
        },
    );
}

async fn ensure_sftp(state: &AppState, host_id: i64) -> Result<Arc<SftpSession>, String> {
    let mut sftps = state.sftps.lock().await;
    if let Some(session) = sftps.get(&host_id) {
        return Ok(session.clone());
    }
    let handle = session_handle(state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    let opened = Arc::new(sftp::open(&handle).await?);
    sftps.insert(host_id, opened.clone());
    Ok(opened)
}

async fn session_handle(
    state: &AppState,
    host_id: i64,
) -> Result<Arc<tokio::sync::Mutex<Handle<ClientHandler>>>, String> {
    let sessions = state.sessions.lock().await;
    sessions
        .get(&host_id)
        .map(|session| session.handle.clone())
        .ok_or_else(|| "主机尚未连接".to_string())
}

async fn start_metrics(app: AppHandle, host_id: i64) {
    let state = app.state::<AppState>();
    {
        let metrics = state.metrics.lock().await;
        if metrics.contains_key(&host_id) {
            return;
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    state
        .metrics
        .lock()
        .await
        .insert(host_id, metrics::MetricsSession::new(stop.clone()));
    let metrics = state.metrics.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let sampled = sample_host(&app, host_id).await;
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(sample) = sampled {
                let mut store = metrics.lock().await;
                if let Some(session) = store.get_mut(&host_id) {
                    session.prev_cpu = Some(sample.cpu_times);
                    session.cpu_cores = Some(sample.cpu_cores);
                    session.memory_gb = Some(sample.memory_gb);
                    session.disk_gb = Some(sample.disk_gb);
                    session.processes = sample.processes;
                    session.push(sample.point);
                } else {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }
    });
}

async fn sample_host(app: &AppHandle, host_id: i64) -> Result<metrics::SampleResult, String> {
    let state = app.state::<AppState>();
    let prev = state
        .metrics
        .lock()
        .await
        .get(&host_id)
        .and_then(|session| session.prev_cpu);
    let handle = session_handle(&state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    metrics::sample(&handle, prev).await
}

async fn stop_metrics(state: &AppState, host_id: i64) {
    if let Some(session) = state.metrics.lock().await.remove(&host_id) {
        session.stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
async fn metrics_snapshot(
    state: State<'_, AppState>,
    host_id: i64,
) -> Result<Option<metrics::MetricsSnapshot>, String> {
    let metrics = state.metrics.lock().await;
    Ok(metrics.get(&host_id).map(metrics::MetricsSession::snapshot))
}

#[tauri::command]
async fn host_latency(state: State<'_, AppState>, host_id: i64) -> Result<u32, String> {
    let handle = session_handle(&state, host_id).await?;
    let handle = handle.lock().await;
    if handle.is_closed() {
        return Err("连接已中断".into());
    }
    let started = std::time::Instant::now();
    let opened = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        handle.channel_open_session(),
    )
    .await;
    let channel = match opened {
        Ok(Ok(channel)) => channel,
        Ok(Err(_)) => return Err("无法测量延迟，连接可能已中断".into()),
        Err(_) => return Err("测量延迟超时".into()),
    };
    let ms = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
    let _ = channel.close().await;
    Ok(ms)
}

fn cancel_host_transfers(state: &AppState, host_id: i64) {
    if let Ok(transfers) = state.transfers.lock() {
        for slot in transfers.values() {
            if slot.host_id == host_id {
                slot.cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

fn spawn_transfer(
    app: AppHandle,
    host_id: i64,
    direction: &str,
    name: String,
    remote_path: String,
    local_path: String,
    session: Arc<SftpSession>,
) -> Result<u64, String> {
    let state = app.state::<AppState>();
    let transfer_id = state.next_transfer.fetch_add(1, Ordering::Relaxed) + 1;
    let cancel = Arc::new(AtomicBool::new(false));
    state.transfers.lock().map_err(|_| "传输状态忙碌")?.insert(
        transfer_id,
        TransferSlot {
            host_id,
            cancel: cancel.clone(),
        },
    );

    let direction = direction.to_string();
    tauri::async_runtime::spawn(async move {
        let mut clock = sftp::ProgressClock::new();
        let mut last = (0u64, 0u64);
        let emit =
            |status: &str, transferred: u64, total: u64, speed: u64, error: Option<String>| {
                let _ = app.emit(
                    "transfer-progress",
                    TransferProgress {
                        transfer_id,
                        host_id,
                        direction: direction.clone(),
                        name: name.clone(),
                        remote_path: remote_path.clone(),
                        local_path: local_path.clone(),
                        transferred,
                        total,
                        speed,
                        status: status.to_string(),
                        error,
                    },
                );
            };
        emit("running", 0, 0, 0, None);
        let result = if direction == "upload" {
            sftp::upload(
                &session,
                &local_path,
                &remote_path,
                &cancel,
                |sent, total| {
                    last = (sent, total);
                    if let Some(speed) = clock.should_emit(sent, total) {
                        emit("running", sent, total, speed, None);
                    }
                },
            )
            .await
        } else {
            sftp::download(
                &session,
                &remote_path,
                &local_path,
                &cancel,
                |got, total| {
                    last = (got, total);
                    if let Some(speed) = clock.should_emit(got, total) {
                        emit("running", got, total, speed, None);
                    }
                },
            )
            .await
        };
        match result {
            Ok(()) => emit("done", last.1, last.1, 0, None),
            Err(message) if message == "传输已取消" => {
                emit("cancelled", last.0, last.1, 0, Some(message));
            }
            Err(message) => emit("failed", last.0, last.1, 0, Some(message)),
        }
        let state = app.state::<AppState>();
        let removed = state.transfers.lock();
        if let Ok(mut transfers) = removed {
            transfers.remove(&transfer_id);
        }
    });
    Ok(transfer_id)
}

fn database_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建应用数据目录: {e}"))?;
    Ok(dir.join("localshell.db"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let path = database_path(app.handle()).map_err(|e| e.to_string())?;
            let db = store::open(&path)?;
            app.manage(AppState {
                db: Mutex::new(db),
                sessions: tokio::sync::Mutex::new(HashMap::new()),
                terminals: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                sftps: tokio::sync::Mutex::new(HashMap::new()),
                metrics: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
                transfers: Mutex::new(HashMap::new()),
                pending: Mutex::new(HashMap::new()),
                next_terminal: AtomicU64::new(0),
                next_transfer: AtomicU64::new(0),
                next_session: AtomicU64::new(0),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            save_group,
            delete_group,
            save_host,
            delete_host,
            connect_host,
            disconnect_host,
            answer_host_key,
            open_terminal,
            terminal_input,
            terminal_resize,
            close_terminal,
            host_system,
            sftp_list,
            sftp_create_file,
            sftp_read_text,
            sftp_write_text,
            sftp_mkdir,
            sftp_rename,
            sftp_remove,
            sftp_compress,
            sftp_extract,
            pick_upload_files,
            pick_private_key,
            pick_download_path,
            sftp_start_upload,
            sftp_start_download,
            sftp_cancel,
            metrics_snapshot,
            host_latency
        ])
        .run(tauri::generate_context!())
        .expect("error while running LocalShell Lite");
}
