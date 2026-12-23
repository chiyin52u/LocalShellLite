//! SFTP check against the debug server listed in doc/服务器链接.txt.
//! Does not print the password.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use localshell_lite_lib::sftp;
use localshell_lite_lib::ssh::{self, AuthMaterial, ConnectRequest, PendingChallenge};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() {
    let creds = read_debug_server();
    let (tx, mut rx) = mpsc::unbounded_channel::<PendingChallenge>();
    let prompt = tokio::spawn(async move {
        while let Some(challenge) = rx.recv().await {
            let _ = challenge.reply.send(true);
        }
    });
    let connected = ssh::connect(
        ConnectRequest {
            host: creds.host.clone(),
            port: creds.port,
            username: creds.username.clone(),
            auth: AuthMaterial::Password(creds.password.clone()),
            known: None,
        },
        tx,
    )
    .await
    .unwrap_or_else(|err| {
        eprintln!("connect failed: {}", err.message);
        std::process::exit(1);
    });
    prompt.abort();

    let session = sftp::open(&connected.handle).await.unwrap_or_else(|err| {
        eprintln!("sftp open failed: {err}");
        std::process::exit(1);
    });
    let home = sftp::home(&session).await.expect("home");
    let listing = sftp::list(&session, &home).await.expect("list home");
    println!("listed {} entries in home", listing.entries.len());

    let stamp = format!("localshell-sftp-{}", std::process::id());
    let remote_dir = sftp::join_remote(&home, &stamp);
    sftp::mkdir(&session, &home, &stamp).await.expect("mkdir");

    let local_dir = std::env::temp_dir().join(&stamp);
    tokio::fs::create_dir_all(&local_dir)
        .await
        .expect("temp dir");
    let local_src = local_dir.join("payload.bin");
    let payload = vec![7u8; 2 * 1024 * 1024];
    tokio::fs::write(&local_src, &payload)
        .await
        .expect("write payload");

    let remote_file = sftp::join_remote(&remote_dir, "payload.bin");
    let cancel = AtomicBool::new(false);
    sftp::upload(
        &session,
        local_src.to_str().unwrap(),
        &remote_file,
        &cancel,
        |_, _| {},
    )
    .await
    .expect("upload");

    let renamed = sftp::join_remote(&remote_dir, "payload-renamed.bin");
    sftp::rename(&session, &remote_file, "payload-renamed.bin")
        .await
        .expect("rename");
    let after = sftp::list(&session, &remote_dir)
        .await
        .expect("list uploaded");
    if !after
        .entries
        .iter()
        .any(|entry| entry.name == "payload-renamed.bin")
    {
        eprintln!("renamed file missing from listing");
        std::process::exit(1);
    }

    let local_dst = local_dir.join("payload-back.bin");
    sftp::download(
        &session,
        &renamed,
        local_dst.to_str().unwrap(),
        &cancel,
        |_, _| {},
    )
    .await
    .expect("download");
    let downloaded = tokio::fs::read(&local_dst).await.expect("read download");
    if downloaded != payload {
        eprintln!("downloaded bytes differ from upload");
        std::process::exit(1);
    }

    match sftp::list(&session, "/root").await {
        Ok(_) => println!("listed /root"),
        Err(message) => println!("restricted path rejected: {message}"),
    }

    let cancel_now = AtomicBool::new(true);
    let cancelled = sftp::upload(
        &session,
        local_src.to_str().unwrap(),
        &sftp::join_remote(&remote_dir, "cancel.bin"),
        &cancel_now,
        |_, _| {},
    )
    .await;
    if cancelled.as_ref().err().map(String::as_str) != Some("传输已取消") {
        eprintln!("cancel did not stop the upload");
        std::process::exit(1);
    }

    sftp::remove(&session, &remote_dir)
        .await
        .expect("cleanup remote");
    let _ = tokio::fs::remove_dir_all(&local_dir).await;
    ssh::disconnect(&connected.handle).await;
    println!("sftp upload, download, rename and delete succeeded");
}

struct Creds {
    host: String,
    port: u16,
    username: String,
    password: String,
}

fn read_debug_server() -> Creds {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../doc/服务器链接.txt");
    let text = std::fs::read_to_string(path).expect("read debug server file");
    let mut host = String::new();
    let mut port = 22u16;
    let mut username = String::new();
    let mut password = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("服务器地址") {
            host = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("端口") {
            port = value.trim().parse().expect("port");
        } else if let Some(value) = line.strip_prefix("账号") {
            username = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("密码") {
            password = value.trim().to_string();
        }
    }
    Creds {
        host,
        port,
        username,
        password,
    }
}
