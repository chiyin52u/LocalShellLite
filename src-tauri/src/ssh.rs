use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, DisconnectReason, Handle};
use russh::keys::{decode_secret_key, HashAlg, PrivateKeyWithHashAlg};
use russh::Disconnect;
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

use crate::store::KnownHost;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKeyChallenge {
    pub request_id: String,
    pub host: String,
    pub port: u16,
    pub key_type: String,
    pub fingerprint: String,
    pub changed: bool,
    pub previous_fingerprint: Option<String>,
}

pub struct PendingChallenge {
    pub prompt: HostKeyChallenge,
    pub reply: oneshot::Sender<bool>,
}

pub enum AuthMaterial {
    Password(String),
    PrivateKey {
        pem: String,
        passphrase: Option<String>,
    },
}

pub struct ConnectRequest {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: AuthMaterial,
    pub known: Option<KnownHost>,
}

pub struct Connected {
    pub handle: Handle<ClientHandler>,
    pub key: KnownHost,
    pub accepted_new_key: bool,
    pub closed: mpsc::UnboundedReceiver<()>,
}

#[derive(Debug)]
pub struct ConnectFailure {
    pub message: String,
}

impl std::fmt::Display for ConnectFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub struct ClientHandler {
    known: Option<KnownHost>,
    host: String,
    port: u16,
    challenges: mpsc::UnboundedSender<PendingChallenge>,
    seen: Arc<Mutex<Option<KnownHost>>>,
    accepted_new: Arc<Mutex<bool>>,
    reject_reason: Arc<Mutex<Option<String>>>,
    closed: mpsc::UnboundedSender<()>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let public = server_public_key.public_key();
        let fingerprint = public.fingerprint(HashAlg::Sha256).to_string();
        let key_type = public.algorithm().to_string();
        let public_key = match public.to_openssh() {
            Ok(text) => text,
            Err(_) => {
                *self.reject_reason.lock().expect("lock") = Some("无法读取服务器公钥".into());
                return Ok(false);
            }
        };
        let observed = KnownHost {
            key_type: key_type.clone(),
            fingerprint: fingerprint.clone(),
            public_key,
        };
        *self.seen.lock().expect("lock") = Some(observed);

        if let Some(known) = &self.known {
            if known.fingerprint == fingerprint {
                return Ok(true);
            }
        }

        let changed = self.known.is_some();
        let previous = self.known.as_ref().map(|k| k.fingerprint.clone());
        let request_id = format!("{}:{}:{}", self.host, self.port, fingerprint);
        let prompt = HostKeyChallenge {
            request_id,
            host: self.host.clone(),
            port: self.port,
            key_type,
            fingerprint,
            changed,
            previous_fingerprint: previous,
        };
        let (reply, answer) = oneshot::channel();
        if self
            .challenges
            .send(PendingChallenge { prompt, reply })
            .is_err()
        {
            *self.reject_reason.lock().expect("lock") = Some("主机指纹确认已取消".into());
            return Ok(false);
        }
        let accepted = tokio::time::timeout(Duration::from_secs(120), answer)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        if changed {
            *self.reject_reason.lock().expect("lock") =
                Some("服务器主机指纹已变化，连接已拒绝".into());
            return Ok(false);
        }
        if accepted {
            *self.accepted_new.lock().expect("lock") = true;
            Ok(true)
        } else {
            *self.reject_reason.lock().expect("lock") =
                Some("尚未确认服务器主机指纹，连接已拒绝".into());
            Ok(false)
        }
    }

    fn disconnected(
        &mut self,
        reason: DisconnectReason<Self::Error>,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        let _ = self.closed.send(());
        async move {
            match reason {
                DisconnectReason::ReceivedDisconnect(_) => Ok(()),
                DisconnectReason::Error(err) => Err(err),
            }
        }
    }
}

pub async fn connect(
    request: ConnectRequest,
    challenges: mpsc::UnboundedSender<PendingChallenge>,
) -> Result<Connected, ConnectFailure> {
    let seen = Arc::new(Mutex::new(None));
    let accepted_new = Arc::new(Mutex::new(false));
    let reject_reason = Arc::new(Mutex::new(None));
    let (closed_tx, closed_rx) = mpsc::unbounded_channel();
    let handler = ClientHandler {
        known: request.known.clone(),
        host: request.host.clone(),
        port: request.port,
        challenges,
        seen: seen.clone(),
        accepted_new: accepted_new.clone(),
        reject_reason: reject_reason.clone(),
        closed: closed_tx,
    };

    let config = client::Config {
        inactivity_timeout: Some(Duration::from_secs(60 * 30)),
        keepalive_interval: Some(Duration::from_secs(30)),
        nodelay: true,
        ..Default::default()
    };

    let mut handle = client::connect(
        Arc::new(config),
        (request.host.as_str(), request.port),
        handler,
    )
    .await
    .map_err(|err| ConnectFailure {
        message: reject_reason
            .lock()
            .expect("lock")
            .clone()
            .unwrap_or_else(|| describe_connect_error(&err, &request.host, request.port)),
    })?;

    match request.auth {
        AuthMaterial::Password(password) => {
            let result = handle
                .authenticate_password(request.username, password)
                .await
                .map_err(|_| ConnectFailure {
                    message: "认证过程失败，连接可能已中断".into(),
                })?;
            if !result.success() {
                let _ = handle
                    .disconnect(Disconnect::ByApplication, "auth failed", "")
                    .await;
                return Err(ConnectFailure {
                    message: "认证失败，请检查用户名和密码".into(),
                });
            }
        }
        AuthMaterial::PrivateKey { pem, passphrase } => {
            let key =
                decode_secret_key(&pem, passphrase.as_deref()).map_err(|_| ConnectFailure {
                    message: "无法读取私钥，请检查文件和口令".into(),
                })?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|_| ConnectFailure {
                    message: "无法协商密钥算法，连接可能已中断".into(),
                })?
                .flatten();
            let result = handle
                .authenticate_publickey(
                    request.username,
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                )
                .await
                .map_err(|_| ConnectFailure {
                    message: "私钥认证过程失败，连接可能已中断".into(),
                })?;
            if !result.success() {
                let _ = handle
                    .disconnect(Disconnect::ByApplication, "auth failed", "")
                    .await;
                return Err(ConnectFailure {
                    message: "私钥认证失败，请检查用户名、私钥和口令".into(),
                });
            }
        }
    }

    let key = seen
        .lock()
        .expect("lock")
        .clone()
        .ok_or_else(|| ConnectFailure {
            message: "连接完成但没有记录主机指纹".into(),
        })?;
    let accepted_new_key = *accepted_new.lock().expect("lock");
    Ok(Connected {
        handle,
        key,
        accepted_new_key,
        closed: closed_rx,
    })
}

pub async fn disconnect(handle: &Handle<ClientHandler>) {
    let _ = handle
        .disconnect(Disconnect::ByApplication, "user disconnect", "")
        .await;
}

fn describe_connect_error(err: &russh::Error, host: &str, port: u16) -> String {
    let text = err.to_string();
    if text.contains("Unknown server key") {
        return "服务器主机指纹未通过验证".into();
    }
    if text.to_lowercase().contains("timed out") || text.contains("10060") {
        return format!("连接 {host}:{port} 超时");
    }
    if text.contains("refused") || text.contains("10061") {
        return format!("无法连接 {host}:{port}，连接被拒绝");
    }
    let _ = text;
    format!("连接 {host}:{port} 失败")
}
