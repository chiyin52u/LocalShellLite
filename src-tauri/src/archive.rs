//! Compress and extract files on the connected Linux host.

use std::time::Duration;

use russh::client::Handle;
use russh::ChannelMsg;
use russh_sftp::client::SftpSession;
use serde::Serialize;
use tokio::time::timeout;

use crate::sftp;
use crate::ssh::ClientHandler;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveReady {
    pub exists: bool,
    pub name: String,
}

pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn extract_dir_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for suffix in [".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".tbz2", ".txz", ".tar", ".zip", ".gz"] {
        if lower.ends_with(suffix) && name.len() > suffix.len() {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    format!("{name}.out")
}

pub fn is_archive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".tbz2", ".txz", ".tar", ".zip", ".gz"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

pub async fn compress(
    handle: &Handle<ClientHandler>,
    session: &SftpSession,
    path: &str,
    archive_name: &str,
    overwrite: bool,
) -> Result<ArchiveReady, String> {
    let archive_name = normalize_archive_name(archive_name)?;
    let source = session
        .canonicalize(path)
        .await
        .map_err(|_| "找不到要压缩的文件或文件夹".to_string())?;
    let parent = sftp::parent_remote(&source);
    let name = sftp::file_name(&source);
    if name == archive_name {
        return Err("压缩包名称不能和原文件相同".into());
    }
    let archive_path = sftp::join_remote(&parent, &archive_name);
    if sftp_exists(session, &archive_path).await? {
        if !overwrite {
            return Ok(ArchiveReady {
                exists: true,
                name: archive_name,
            });
        }
        remove_path(session, &archive_path).await?;
    }
    let command = format!(
        "tar -czf {} -C {} -- {}",
        shell_quote(&archive_path),
        shell_quote(&parent),
        shell_quote(&name)
    );
    if let Err(err) = run(handle, &command).await {
        let _ = remove_path(session, &archive_path).await;
        return Err(err);
    }
    Ok(ArchiveReady {
        exists: false,
        name: archive_name,
    })
}

pub async fn extract(
    handle: &Handle<ClientHandler>,
    session: &SftpSession,
    path: &str,
    overwrite: bool,
) -> Result<ArchiveReady, String> {
    let source = session
        .canonicalize(path)
        .await
        .map_err(|_| "找不到要解压的文件".to_string())?;
    let name = sftp::file_name(&source);
    if !is_archive(&name) {
        return Err("只支持 tar、tar.gz、tgz、tar.bz2、tar.xz、zip 和 gz".into());
    }
    let parent = sftp::parent_remote(&source);
    let lower = name.to_ascii_lowercase();
    let single_gz = lower.ends_with(".gz") && !lower.ends_with(".tar.gz");
    let mut dest_name = sftp::clean_name(&extract_dir_name(&name))?;
    let mut dest = sftp::join_remote(&parent, &dest_name);
    if sftp_exists(session, &dest).await? {
        dest_name = sftp::clean_name(&format!("{dest_name}-extracted"))?;
        dest = sftp::join_remote(&parent, &dest_name);
    }
    if sftp_exists(session, &dest).await? && !overwrite {
        return Ok(ArchiveReady {
            exists: true,
            name: dest_name,
        });
    }
    if single_gz {
        if sftp_exists(session, &dest).await? {
            remove_path(session, &dest).await?;
        }
        let command = format!(
            "gzip -dc -- {} > {}",
            shell_quote(&source),
            shell_quote(&dest)
        );
        run(handle, &command).await?;
    } else {
        if !sftp_exists(session, &dest).await? {
            session
                .create_dir(dest.clone())
                .await
                .map_err(|_| "无法创建解压目录".to_string())?;
        }
        let command = extract_command(&lower, &source, &dest)?;
        run(handle, &command).await?;
    }
    Ok(ArchiveReady {
        exists: false,
        name: dest_name,
    })
}

fn normalize_archive_name(name: &str) -> Result<String, String> {
    let name = sftp::clean_name(name)?;
    if name.to_ascii_lowercase().ends_with(".tar.gz") || name.to_ascii_lowercase().ends_with(".tgz") {
        Ok(name)
    } else {
        Ok(format!("{name}.tar.gz"))
    }
}

fn extract_command(lower_name: &str, source: &str, dest: &str) -> Result<String, String> {
    let source = shell_quote(source);
    let dest = shell_quote(dest);
    if lower_name.ends_with(".tar.gz") || lower_name.ends_with(".tgz") {
        Ok(format!("tar -xzf {source} -C {dest}"))
    } else if lower_name.ends_with(".tar.bz2") || lower_name.ends_with(".tbz2") {
        Ok(format!("tar -xjf {source} -C {dest}"))
    } else if lower_name.ends_with(".tar.xz") || lower_name.ends_with(".txz") {
        Ok(format!("tar -xJf {source} -C {dest}"))
    } else if lower_name.ends_with(".tar") {
        Ok(format!("tar -xf {source} -C {dest}"))
    } else if lower_name.ends_with(".zip") {
        Ok(format!("unzip -o -q {source} -d {dest}"))
    } else {
        Err("不支持这种压缩格式".into())
    }
}

async fn sftp_exists(session: &SftpSession, path: &str) -> Result<bool, String> {
    session
        .try_exists(path)
        .await
        .map_err(|_| "无法检查远程路径".to_string())
}

async fn remove_path(session: &SftpSession, path: &str) -> Result<(), String> {
    sftp::remove(session, path).await
}

async fn run(handle: &Handle<ClientHandler>, command: &str) -> Result<(), String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|_| "连接已中断，无法执行压缩或解压".to_string())?;
    channel
        .exec(true, command)
        .await
        .map_err(|_| "服务器拒绝执行压缩或解压".to_string())?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut status = None;
    let finished = timeout(Duration::from_secs(600), async {
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Data { data }) => stdout.extend_from_slice(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => stderr.extend_from_slice(&data),
                Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                // SSH often sends EOF before the exit status. Keep reading until the channel closes.
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
    })
    .await;
    if finished.is_err() {
        return Err("压缩或解压超时".into());
    }
    match status {
        Some(0) => Ok(()),
        Some(code) => {
            let detail = command_detail(&stderr, &stdout);
            if detail.is_empty() {
                Err(format!(
                    "服务器没有完成压缩或解压（退出码 {code}），请确认已安装 tar、gzip 或 unzip"
                ))
            } else {
                Err(detail)
            }
        }
        None => Err("服务器没有返回压缩或解压结果".into()),
    }
}

fn command_detail(stderr: &[u8], stdout: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr);
    let stdout = String::from_utf8_lossy(stdout);
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    detail.chars().take(240).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_shell_values() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn recognizes_archives_and_output_names() {
        assert!(is_archive("logs.TAR.GZ"));
        assert!(is_archive("backup.zip"));
        assert!(!is_archive("notes.txt"));
        assert_eq!(extract_dir_name("logs.tar.gz"), "logs");
        assert_eq!(extract_dir_name("readme.gz"), "readme");
    }
}
