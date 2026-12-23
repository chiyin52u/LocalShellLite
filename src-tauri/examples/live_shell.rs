//! Open an interactive shell on the debug server and run one command.
//! Does not print the password or raw terminal input.

use std::path::PathBuf;
use std::time::Duration;

use localshell_lite_lib::ssh::{self, AuthMaterial, ConnectRequest, PendingChallenge};
use localshell_lite_lib::terminal;
use russh::ChannelMsg;
use tokio::sync::mpsc;
use tokio::time::timeout;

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

    let mut shell = terminal::open_shell(&connected.handle, 80, 24)
        .await
        .unwrap_or_else(|err| {
            eprintln!("shell failed: {err}");
            std::process::exit(1);
        });
    terminal::resize(&shell.writer, 100, 30)
        .await
        .expect("resize");
    terminal::write_input(&shell.writer, "printf 'localshell-terminal-ok\\n'\n")
        .await
        .expect("write");

    let mut output = String::new();
    for chunk in shell.pending.drain(..) {
        output.push_str(&String::from_utf8_lossy(&chunk));
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while !output.contains("localshell-terminal-ok") {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match timeout(left, shell.reader.wait()).await {
            Ok(Some(ChannelMsg::Data { data }))
            | Ok(Some(ChannelMsg::ExtendedData { data, .. })) => {
                output.push_str(&String::from_utf8_lossy(&data));
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }

    terminal::close_shell(&shell.writer).await;
    ssh::disconnect(&connected.handle).await;

    if output.contains("localshell-terminal-ok") {
        println!("interactive shell replied");
    } else {
        eprintln!("interactive shell did not return the expected marker");
        std::process::exit(1);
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
