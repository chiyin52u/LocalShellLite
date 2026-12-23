//! Private-key login check against the debug server.
//! Does not print the password, private key, or passphrase.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use localshell_lite_lib::ssh::{self, AuthMaterial, ConnectRequest, PendingChallenge};
use russh::ChannelMsg;
use tokio::sync::mpsc;
use tokio::time::timeout;

const MARKER: &str = "localshell-lite-accept";

#[tokio::main]
async fn main() {
    let creds = read_debug_server();
    let key_path = std::env::temp_dir().join(format!("localshell-lite-key-{}", std::process::id()));
    let pub_path = PathBuf::from(format!("{}.pub", key_path.display()));
    let _ = std::fs::remove_file(&key_path);
    let _ = std::fs::remove_file(&pub_path);

    let status = Command::new("ssh-keygen")
        .args([
            "-t",
            "ed25519",
            "-f",
            key_path.to_str().expect("key path"),
            "-N",
            "",
            "-q",
        ])
        .status()
        .expect("ssh-keygen");
    if !status.success() {
        eprintln!("ssh-keygen failed");
        std::process::exit(1);
    }
    let public_key = std::fs::read_to_string(&pub_path).expect("public key");
    let pem = std::fs::read_to_string(&key_path).expect("private key");

    let password_session = connect_password(&creds).await;
    let install = format!(
        "mkdir -p ~/.ssh && chmod 700 ~/.ssh && printf '%s\\n' '{} {}' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys",
        public_key.trim(),
        MARKER
    );
    if let Err(message) = run_remote(&password_session.handle, &install).await {
        let _ = cleanup(&password_session.handle).await;
        ssh::disconnect(&password_session.handle).await;
        let _ = std::fs::remove_file(&key_path);
        let _ = std::fs::remove_file(&pub_path);
        eprintln!("unable to install temporary public key: {message}");
        std::process::exit(1);
    }

    let key_result = connect_key(&creds, pem).await;
    let cleanup_result = match cleanup(&password_session.handle).await {
        Ok(()) => {
            run_remote(
                &password_session.handle,
                &format!("if grep -q '{MARKER}' ~/.ssh/authorized_keys; then exit 2; fi"),
            )
            .await
        }
        Err(message) => Err(message),
    };
    ssh::disconnect(&password_session.handle).await;
    let _ = std::fs::remove_file(&key_path);
    let _ = std::fs::remove_file(&pub_path);

    if let Err(message) = cleanup_result {
        eprintln!("temporary public key cleanup failed: {message}");
        std::process::exit(1);
    }
    match key_result {
        Ok(()) => println!("private key authentication succeeded"),
        Err(message) => {
            eprintln!("private key authentication failed: {message}");
            std::process::exit(1);
        }
    }
}

async fn connect_password(creds: &Creds) -> ssh::Connected {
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
        eprintln!("password connect failed: {}", err.message);
        std::process::exit(1);
    });
    prompt.abort();
    connected
}

async fn connect_key(creds: &Creds, pem: String) -> Result<(), String> {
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
            auth: AuthMaterial::PrivateKey {
                pem,
                passphrase: None,
            },
            known: None,
        },
        tx,
    )
    .await
    .map_err(|err| err.message)?;
    prompt.abort();
    ssh::disconnect(&connected.handle).await;
    Ok(())
}

async fn cleanup(handle: &russh::client::Handle<ssh::ClientHandler>) -> Result<(), String> {
    run_remote(
        handle,
        &format!(
            "if [ -f ~/.ssh/authorized_keys ]; then grep -v '{MARKER}' ~/.ssh/authorized_keys > ~/.ssh/authorized_keys.localshell || true; mv ~/.ssh/authorized_keys.localshell ~/.ssh/authorized_keys; fi"
        ),
    )
    .await
}

async fn run_remote(
    handle: &russh::client::Handle<ssh::ClientHandler>,
    command: &str,
) -> Result<(), String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|_| "无法打开命令通道".to_string())?;
    channel
        .exec(true, command)
        .await
        .map_err(|_| "无法执行远程命令".to_string())?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    let mut status = None;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return Err("远程命令超时".into());
        }
        match timeout(left, channel.wait()).await {
            Ok(Some(ChannelMsg::ExitStatus { exit_status })) => status = Some(exit_status),
            Ok(Some(ChannelMsg::Close)) | Ok(None) => break,
            Ok(Some(_)) => {}
            Err(_) => return Err("远程命令超时".into()),
        }
    }
    match status {
        Some(0) => Ok(()),
        Some(code) => Err(format!("远程命令退出码 {code}")),
        None => Err("远程命令没有返回状态".into()),
    }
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
