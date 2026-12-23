//! Manual check against the debug server listed in doc/服务器链接.txt.
//! Does not print the password.

use std::path::PathBuf;

use localshell_lite_lib::ssh::{self, AuthMaterial, ConnectRequest, PendingChallenge};
use localshell_lite_lib::store::KnownHost;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() {
    let creds = read_debug_server();
    println!(
        "connecting to {}:{} as {}",
        creds.host, creds.port, creds.username
    );

    match connect(&creds, false).await {
        Ok(_) => {
            eprintln!("unexpected success: unknown host key was accepted without confirmation");
            std::process::exit(1);
        }
        Err(message) => println!("unconfirmed host key rejected: {message}"),
    }

    match connect(&creds, true).await {
        Ok(fingerprint) => println!("authenticated, host fingerprint {fingerprint}"),
        Err(message) => {
            eprintln!("authenticated connect failed: {message}");
            std::process::exit(1);
        }
    }

    let mut bad = creds.clone();
    bad.password = "definitely-wrong-password".into();
    match connect(&bad, true).await {
        Ok(_) => {
            eprintln!("wrong password was accepted");
            std::process::exit(1);
        }
        Err(message) => println!("wrong password rejected: {message}"),
    }

    let fingerprint = match connect(&creds, true).await {
        Ok(fingerprint) => fingerprint,
        Err(message) => {
            eprintln!("fingerprint probe failed: {message}");
            std::process::exit(1);
        }
    };
    match connect_known(
        &creds,
        true,
        Some(KnownHost {
            key_type: "ssh-ed25519".into(),
            fingerprint: "SHA256:changed-host-key".into(),
            public_key: "changed".into(),
        }),
    )
    .await
    {
        Ok(_) => {
            eprintln!("changed host key was accepted");
            std::process::exit(1);
        }
        Err(message) => println!("changed host key rejected: {message}"),
    }
    let _ = fingerprint;
}

#[derive(Clone)]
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

async fn connect(creds: &Creds, accept: bool) -> Result<String, String> {
    connect_known(creds, accept, None).await
}

async fn connect_known(
    creds: &Creds,
    accept: bool,
    known: Option<KnownHost>,
) -> Result<String, String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<PendingChallenge>();
    let prompt = tokio::spawn(async move {
        while let Some(challenge) = rx.recv().await {
            println!(
                "host key {} {}",
                challenge.prompt.key_type, challenge.prompt.fingerprint
            );
            let _ = challenge.reply.send(accept);
        }
    });
    let result = ssh::connect(
        ConnectRequest {
            host: creds.host.clone(),
            port: creds.port,
            username: creds.username.clone(),
            auth: AuthMaterial::Password(creds.password.clone()),
            known,
        },
        tx,
    )
    .await;
    prompt.abort();
    match result {
        Ok(connected) => {
            let fingerprint = connected.key.fingerprint.clone();
            ssh::disconnect(&connected.handle).await;
            Ok(fingerprint)
        }
        Err(err) => Err(err.message),
    }
}
