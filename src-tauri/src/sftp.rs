//! SFTP directory operations and streamed file transfers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::client::Handle;
use russh::ChannelMsg;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileType, OpenFlags, StatusCode};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use crate::ssh::ClientHandler;

const CHUNK: usize = 64 * 1024;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: String,
    pub size: Option<u64>,
    pub modified: Option<u32>,
    pub permissions: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteListing {
    pub path: String,
    pub entries: Vec<RemoteEntry>,
}

pub async fn open(handle: &Handle<ClientHandler>) -> Result<SftpSession, String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|err| format!("无法打开 SFTP 通道: {err}"))?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|err| format!("无法请求 SFTP 子系统: {err}"))?;
    wait_subsystem(&mut channel).await?;
    let session = SftpSession::new(channel.into_stream())
        .await
        .map_err(|err| format!("SFTP 初始化失败: {}", describe_sftp(&err)))?;
    session.set_timeout(30);
    Ok(session)
}

pub async fn home(session: &SftpSession) -> Result<String, String> {
    let path = session
        .canonicalize(".")
        .await
        .map_err(|err| describe_sftp(&err))?;
    Ok(path)
}

pub async fn list(session: &SftpSession, path: &str) -> Result<RemoteListing, String> {
    let canonical = session
        .canonicalize(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    let dir = canonical;
    let reader = session
        .read_dir(dir.as_str())
        .await
        .map_err(|err| describe_sftp(&err))?;
    let mut entries = Vec::new();
    for entry in reader {
        let name = entry.file_name();
        let meta = entry.metadata();
        let kind = kind_name(entry.file_type());
        let path = join_remote(&dir, &name);
        entries.push(RemoteEntry {
            name,
            path,
            kind: kind.into(),
            size: if entry.file_type().is_dir() {
                None
            } else {
                meta.size
            },
            modified: meta.mtime,
            permissions: permission_text(entry.file_type(), &meta),
        });
    }
    entries.sort_by(|a, b| {
        let dir_order = b.kind.eq("dir").cmp(&a.kind.eq("dir"));
        dir_order.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(RemoteListing { path: dir, entries })
}

const MAX_EDIT_BYTES: u64 = 1024 * 1024;

pub async fn create_file(session: &SftpSession, dir: &str, name: &str) -> Result<String, String> {
    let name = clean_name(name)?;
    let path = join_remote(dir, &name);
    if remote_exists(session, &path).await? {
        return Err("同名文件或文件夹已存在".into());
    }
    let file = session
        .open_with_flags(
            path.as_str(),
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE,
        )
        .await
        .map_err(|err| describe_sftp(&err))?;
    file.close().await.map_err(|err| describe_io(&err))?;
    Ok(path)
}

pub async fn read_text(session: &SftpSession, path: &str) -> Result<String, String> {
    let meta = session
        .metadata(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    if meta.file_type().is_dir() {
        return Err("不能打开文件夹".into());
    }
    if meta.size.unwrap_or(0) > MAX_EDIT_BYTES {
        return Err("文件超过 1 MB，请下载后查看".into());
    }
    let bytes = session
        .read(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    if bytes.contains(&0) {
        return Err("这不是可浏览的文本文件".into());
    }
    String::from_utf8(bytes).map_err(|_| "这不是可浏览的文本文件".into())
}

pub async fn write_text(session: &SftpSession, path: &str, content: &str) -> Result<(), String> {
    if content.len() as u64 > MAX_EDIT_BYTES {
        return Err("内容超过 1 MB，无法保存".into());
    }
    let meta = session
        .metadata(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    if meta.file_type().is_dir() {
        return Err("不能写入文件夹".into());
    }
    session
        .write(path, content.as_bytes())
        .await
        .map_err(|err| describe_sftp(&err))
}

pub async fn mkdir(session: &SftpSession, dir: &str, name: &str) -> Result<(), String> {
    let name = clean_name(name)?;
    let path = join_remote(dir, &name);
    session
        .create_dir(path)
        .await
        .map_err(|err| describe_sftp(&err))
}

pub async fn rename(session: &SftpSession, path: &str, new_name: &str) -> Result<(), String> {
    let new_name = clean_name(new_name)?;
    let parent = parent_remote(path);
    let target = join_remote(&parent, &new_name);
    if target == path {
        return Ok(());
    }
    if session
        .try_exists(target.as_str())
        .await
        .map_err(|err| describe_sftp(&err))?
    {
        return Err("同名文件或文件夹已存在".into());
    }
    session
        .rename(path, target)
        .await
        .map_err(|err| describe_sftp(&err))
}

pub async fn remove(session: &SftpSession, path: &str) -> Result<(), String> {
    if path == "/" || path.is_empty() {
        return Err("不能删除根目录".into());
    }
    remove_tree(session, path, 0).await
}

pub async fn remote_exists(session: &SftpSession, path: &str) -> Result<bool, String> {
    session
        .try_exists(path)
        .await
        .map_err(|err| describe_sftp(&err))
}

pub async fn remote_file_size(session: &SftpSession, path: &str) -> Result<u64, String> {
    let meta = session
        .metadata(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    if meta.file_type().is_dir() {
        return Err("不能下载文件夹".into());
    }
    Ok(meta.len())
}

pub async fn upload<F>(
    session: &SftpSession,
    local_path: &str,
    remote_path: &str,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let meta = tokio::fs::metadata(local_path)
        .await
        .map_err(|_| "无法读取本地文件".to_string())?;
    if !meta.is_file() {
        return Err("请选择一个本地文件".into());
    }
    let total = meta.len();
    let mut local = tokio::fs::File::open(local_path)
        .await
        .map_err(|_| "无法打开本地文件".to_string())?;
    let mut remote = session
        .open_with_flags(
            remote_path,
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
        )
        .await
        .map_err(|err| describe_sftp(&err))?;

    let result = copy_upload(&mut local, &mut remote, total, cancel, &mut on_progress).await;
    let closed = remote.close().await;
    if result.is_err() || cancel.load(Ordering::Relaxed) {
        let _ = session.remove_file(remote_path).await;
    }
    result?;
    closed.map_err(|err| describe_io(&err))?;
    if cancel.load(Ordering::Relaxed) {
        return Err("传输已取消".into());
    }
    Ok(())
}

pub async fn download<F>(
    session: &SftpSession,
    remote_path: &str,
    local_path: &str,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let total = remote_file_size(session, remote_path).await?;
    let mut remote = session
        .open(remote_path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    let mut local = tokio::fs::File::create(local_path)
        .await
        .map_err(|_| "无法写入本地文件".to_string())?;
    let result = copy_download(&mut remote, &mut local, total, cancel, &mut on_progress).await;
    let remote_closed = remote.close().await;
    let local_closed = local.flush().await;
    if result.is_err() || cancel.load(Ordering::Relaxed) {
        let _ = tokio::fs::remove_file(local_path).await;
    }
    result?;
    remote_closed.map_err(|err| describe_io(&err))?;
    local_closed.map_err(|_| "无法完成本地文件写入".to_string())?;
    if cancel.load(Ordering::Relaxed) {
        let _ = tokio::fs::remove_file(local_path).await;
        return Err("传输已取消".into());
    }
    Ok(())
}

pub fn join_remote(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir == "/" {
        format!("/{name}")
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub fn parent_remote(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".into();
    }
    match trimmed.rfind('/') {
        Some(0) | None => "/".into(),
        Some(index) => trimmed[..index].to_string(),
    }
}

pub fn file_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("download")
        .to_string()
}

async fn copy_upload<F>(
    local: &mut tokio::fs::File,
    remote: &mut russh_sftp::client::fs::File,
    total: u64,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let mut buf = vec![0u8; CHUNK];
    let mut sent = 0u64;
    on_progress(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("传输已取消".into());
        }
        let read = local
            .read(&mut buf)
            .await
            .map_err(|_| "读取本地文件失败".to_string())?;
        if read == 0 {
            break;
        }
        remote
            .write_all(&buf[..read])
            .await
            .map_err(|err| describe_io(&err))?;
        sent += read as u64;
        on_progress(sent, total);
    }
    remote.flush().await.map_err(|err| describe_io(&err))?;
    Ok(())
}

async fn copy_download<F>(
    remote: &mut russh_sftp::client::fs::File,
    local: &mut tokio::fs::File,
    total: u64,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let mut buf = vec![0u8; CHUNK];
    let mut received = 0u64;
    on_progress(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("传输已取消".into());
        }
        let read = remote
            .read(&mut buf)
            .await
            .map_err(|err| describe_io(&err))?;
        if read == 0 {
            break;
        }
        local
            .write_all(&buf[..read])
            .await
            .map_err(|_| "写入本地文件失败".to_string())?;
        received += read as u64;
        on_progress(received, total);
    }
    Ok(())
}

async fn remove_tree(session: &SftpSession, path: &str, depth: u32) -> Result<(), String> {
    if depth > 64 {
        return Err("目录层级过深，已停止删除".into());
    }
    let meta = session
        .symlink_metadata(path)
        .await
        .map_err(|err| describe_sftp(&err))?;
    if meta.file_type().is_dir() {
        let reader = session
            .read_dir(path)
            .await
            .map_err(|err| describe_sftp(&err))?;
        let children: Vec<String> = reader
            .map(|entry| join_remote(path, &entry.file_name()))
            .collect();
        for child in children {
            Box::pin(remove_tree(session, &child, depth + 1)).await?;
        }
        session
            .remove_dir(path)
            .await
            .map_err(|err| describe_sftp(&err))
    } else {
        session
            .remove_file(path)
            .await
            .map_err(|err| describe_sftp(&err))
    }
}

async fn wait_subsystem(channel: &mut russh::Channel<russh::client::Msg>) -> Result<(), String> {
    loop {
        let message = timeout(Duration::from_secs(10), channel.wait())
            .await
            .map_err(|_| "等待 SFTP 就绪超时".to_string())?;
        match message {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::Failure) => return Err("服务器拒绝打开 SFTP".into()),
            Some(ChannelMsg::Data { .. }) | Some(ChannelMsg::ExtendedData { .. }) => {
                return Err("SFTP 通道在就绪前收到了数据".into());
            }
            Some(ChannelMsg::Close) | None => return Err("SFTP 通道已关闭".into()),
            Some(_) => {}
        }
    }
}

pub(crate) fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err("名称无效".into());
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err("名称不能包含路径分隔符".into());
    }
    Ok(name.to_string())
}

fn kind_name(kind: FileType) -> &'static str {
    match kind {
        FileType::Dir => "dir",
        FileType::File => "file",
        FileType::Symlink => "symlink",
        FileType::Other => "other",
    }
}

fn permission_text(kind: FileType, meta: &russh_sftp::protocol::FileAttributes) -> String {
    let prefix = match kind {
        FileType::Dir => 'd',
        FileType::Symlink => 'l',
        FileType::File => '-',
        FileType::Other => '?',
    };
    format!("{prefix}{}", meta.permissions())
}

fn describe_sftp(err: &SftpError) -> String {
    match err {
        SftpError::Status(status) => match status.status_code {
            StatusCode::PermissionDenied => "权限不足".into(),
            StatusCode::NoSuchFile => "文件或目录不存在".into(),
            StatusCode::NoConnection | StatusCode::ConnectionLost => "连接已中断".into(),
            StatusCode::OpUnsupported => "服务器不支持该操作".into(),
            _ if status.error_message.is_empty() => "SFTP 操作失败".into(),
            _ => "SFTP 操作失败".into(),
        },
        SftpError::Timeout => "SFTP 请求超时，连接可能已中断".into(),
        SftpError::IO(_) => "网络中断或读写失败".into(),
        _ => "SFTP 失败，连接可能已中断".into(),
    }
}

fn describe_io(err: &std::io::Error) -> String {
    let text = err.to_string();
    if text.contains("Permission denied") || text.contains("权限") {
        "权限不足".into()
    } else if err.kind() == std::io::ErrorKind::TimedOut || text.contains("Timeout") {
        "SFTP 请求超时，连接可能已中断".into()
    } else if err.kind() == std::io::ErrorKind::UnexpectedEof
        || err.kind() == std::io::ErrorKind::ConnectionReset
        || err.kind() == std::io::ErrorKind::BrokenPipe
    {
        "连接已中断".into()
    } else {
        "传输失败，连接可能已中断".into()
    }
}

/// Tracks transfer speed without emitting on every chunk.
pub struct ProgressClock {
    started: Instant,
    last_emit: Instant,
}

impl Default for ProgressClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressClock {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last_emit: now,
        }
    }

    pub fn should_emit(&mut self, bytes: u64, total: u64) -> Option<u64> {
        let now = Instant::now();
        let done = bytes >= total;
        if !done && now.duration_since(self.last_emit) < Duration::from_millis(200) && bytes != 0 {
            return None;
        }
        let elapsed = now.duration_since(self.started).as_secs_f64().max(0.001);
        let speed = (bytes as f64 / elapsed) as u64;
        self.last_emit = now;
        Some(speed)
    }
}

pub type SharedCancel = Arc<AtomicBool>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_and_parents_remote_paths() {
        assert_eq!(join_remote("/", "home"), "/home");
        assert_eq!(
            join_remote("/home/ubuntu", "notes.txt"),
            "/home/ubuntu/notes.txt"
        );
        assert_eq!(parent_remote("/home/ubuntu"), "/home");
        assert_eq!(parent_remote("/home"), "/");
        assert_eq!(parent_remote("/"), "/");
        assert_eq!(file_name("/home/ubuntu/a.txt"), "a.txt");
    }

    #[test]
    fn rejects_unsafe_names() {
        assert!(clean_name("..").is_err());
        assert!(clean_name("a/b").is_err());
        assert_eq!(clean_name(" logs ").unwrap(), "logs");
    }
}
