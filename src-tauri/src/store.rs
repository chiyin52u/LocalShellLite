use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::secrets;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Host {
    pub id: i64,
    pub group_id: Option<i64>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_method: String,
    pub private_key_path: Option<String>,
    pub has_password: bool,
    pub has_passphrase: bool,
    pub has_private_key: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInput {
    pub id: Option<i64>,
    pub group_id: Option<i64>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_method: String,
    pub private_key_path: Option<String>,
    pub password: Option<String>,
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone)]
pub struct KnownHost {
    pub key_type: String,
    pub fingerprint: String,
    pub public_key: String,
}

#[derive(Clone)]
pub struct HostSecret {
    pub host: Host,
    pub password: Option<String>,
    pub passphrase: Option<String>,
    pub private_key: Option<String>,
}

const MAX_PRIVATE_KEY_BYTES: u64 = 256 * 1024;

pub fn open(path: &std::path::Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("无法打开本地数据库: {e}"))?;
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS groups (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL UNIQUE
        );
        CREATE TABLE IF NOT EXISTS hosts (
            id INTEGER PRIMARY KEY,
            group_id INTEGER REFERENCES groups(id) ON DELETE SET NULL,
            name TEXT NOT NULL,
            host TEXT NOT NULL,
            port INTEGER NOT NULL,
            username TEXT NOT NULL,
            auth_method TEXT NOT NULL,
            private_key_path TEXT,
            password_blob BLOB,
            passphrase_blob BLOB,
            private_key_blob BLOB
        );
        CREATE TABLE IF NOT EXISTS known_hosts (
            host TEXT NOT NULL,
            port INTEGER NOT NULL,
            key_type TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            public_key TEXT NOT NULL,
            PRIMARY KEY (host, port)
        );
        ",
    )
    .map_err(|e| format!("无法初始化本地数据库: {e}"))?;
    ensure_private_key_column(&conn)?;
    Ok(conn)
}

fn ensure_private_key_column(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn.prepare("PRAGMA table_info(hosts)").map_err(db_err)?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    if !names.iter().any(|name| name == "private_key_blob") {
        conn.execute("ALTER TABLE hosts ADD COLUMN private_key_blob BLOB", [])
            .map_err(db_err)?;
    }
    Ok(())
}

pub fn list_groups(conn: &Connection) -> Result<Vec<Group>, String> {
    let mut stmt = conn
        .prepare("SELECT id, name FROM groups ORDER BY name")
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Group {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

pub fn save_group(conn: &Connection, id: Option<i64>, name: &str) -> Result<Group, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("分组名称不能为空".into());
    }
    if let Some(id) = id {
        conn.execute(
            "UPDATE groups SET name = ?1 WHERE id = ?2",
            params![name, id],
        )
        .map_err(db_err)?;
        Ok(Group {
            id,
            name: name.to_string(),
        })
    } else {
        conn.execute("INSERT INTO groups (name) VALUES (?1)", params![name])
            .map_err(|e| {
                if e.to_string().contains("UNIQUE") {
                    "分组名称已存在".into()
                } else {
                    db_err(e)
                }
            })?;
        Ok(Group {
            id: conn.last_insert_rowid(),
            name: name.to_string(),
        })
    }
}

pub fn delete_group(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM groups WHERE id = ?1", params![id])
        .map_err(db_err)?;
    Ok(())
}

pub fn list_hosts(conn: &Connection) -> Result<Vec<Host>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, group_id, name, host, port, username, auth_method, private_key_path,
                    password_blob IS NOT NULL, passphrase_blob IS NOT NULL, private_key_blob IS NOT NULL
             FROM hosts ORDER BY name",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Host {
                id: row.get(0)?,
                group_id: row.get(1)?,
                name: row.get(2)?,
                host: row.get(3)?,
                port: row.get::<_, i64>(4)? as u16,
                username: row.get(5)?,
                auth_method: row.get(6)?,
                private_key_path: row.get(7)?,
                has_password: row.get::<_, i64>(8)? != 0,
                has_passphrase: row.get::<_, i64>(9)? != 0,
                has_private_key: row.get::<_, i64>(10)? != 0,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

pub fn save_host(conn: &Connection, input: HostInput) -> Result<Host, String> {
    let name = input.name.trim();
    let host = input.host.trim();
    let username = input.username.trim();
    if name.is_empty() || host.is_empty() || username.is_empty() {
        return Err("名称、地址和用户名不能为空".into());
    }
    if input.port == 0 {
        return Err("端口无效".into());
    }
    let auth = input.auth_method.as_str();
    if auth != "password" && auth != "private_key" {
        return Err("认证方式无效".into());
    }
    let key_path = input
        .private_key_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let password_blob = seal_optional(input.password.as_deref())?;
    let passphrase_blob = seal_optional(input.passphrase.as_deref())?;

    let id = if let Some(id) = input.id {
        let existing = load_secret_blobs(conn, id)?;
        let password_blob = password_blob.or(existing.password.clone());
        let passphrase_blob = passphrase_blob.or(existing.passphrase.clone());
        if auth == "password" && password_blob.is_none() {
            return Err("请填写密码".into());
        }
        let (key_path, key_blob) = resolve_private_key(auth, key_path, Some(&existing))?;
        conn.execute(
            "UPDATE hosts SET group_id=?1, name=?2, host=?3, port=?4, username=?5,
                    auth_method=?6, private_key_path=?7, password_blob=?8, passphrase_blob=?9,
                    private_key_blob=?10
             WHERE id=?11",
            params![
                input.group_id,
                name,
                host,
                input.port,
                username,
                auth,
                key_path,
                password_blob,
                passphrase_blob,
                key_blob,
                id
            ],
        )
        .map_err(db_err)?;
        id
    } else {
        if auth == "password" && password_blob.is_none() {
            return Err("请填写密码".into());
        }
        let (key_path, key_blob) = resolve_private_key(auth, key_path, None)?;
        conn.execute(
            "INSERT INTO hosts (group_id, name, host, port, username, auth_method, private_key_path, password_blob, passphrase_blob, private_key_blob)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                input.group_id,
                name,
                host,
                input.port,
                username,
                auth,
                key_path,
                password_blob,
                passphrase_blob,
                key_blob
            ],
        )
        .map_err(db_err)?;
        conn.last_insert_rowid()
    };

    list_hosts(conn)?
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| "保存后未能读取主机".into())
}

pub fn delete_host(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM hosts WHERE id = ?1", params![id])
        .map_err(db_err)?;
    Ok(())
}

pub fn load_host_secret(conn: &Connection, id: i64) -> Result<HostSecret, String> {
    let host = list_hosts(conn)?
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| "主机不存在".to_string())?;
    let blobs = load_secret_blobs(conn, id)?;
    Ok(HostSecret {
        password: open_optional(blobs.password)?,
        passphrase: open_optional(blobs.passphrase)?,
        private_key: open_optional(blobs.private_key)?,
        host,
    })
}

pub fn remember_private_key(conn: &Connection, id: i64, pem: &str) -> Result<(), String> {
    let blob = secrets::protect(pem)?;
    let changed = conn
        .execute(
            "UPDATE hosts SET private_key_blob = ?1 WHERE id = ?2",
            params![blob, id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("主机不存在".into());
    }
    Ok(())
}

pub fn read_private_key(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| format!("无法读取私钥文件: {path}"))?;
    if !meta.is_file() {
        return Err("私钥路径不是文件".into());
    }
    if meta.len() > MAX_PRIVATE_KEY_BYTES {
        return Err("私钥文件过大".into());
    }
    let pem = std::fs::read_to_string(path)
        .map_err(|_| "无法读取私钥文件，请确认这是文本私钥".to_string())?;
    if pem.trim().is_empty() {
        return Err("私钥文件为空".into());
    }
    Ok(pem)
}

pub fn known_host(conn: &Connection, host: &str, port: u16) -> Result<Option<KnownHost>, String> {
    conn.query_row(
        "SELECT key_type, fingerprint, public_key FROM known_hosts WHERE host = ?1 AND port = ?2",
        params![host, port],
        |row| {
            Ok(KnownHost {
                key_type: row.get(0)?,
                fingerprint: row.get(1)?,
                public_key: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(db_err)
}

pub fn save_known_host(
    conn: &Connection,
    host: &str,
    port: u16,
    known: &KnownHost,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO known_hosts (host, port, key_type, fingerprint, public_key)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(host, port) DO UPDATE SET
            key_type = excluded.key_type,
            fingerprint = excluded.fingerprint,
            public_key = excluded.public_key",
        params![
            host,
            port,
            known.key_type,
            known.fingerprint,
            known.public_key
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
pub fn raw_password_blob(conn: &Connection, id: i64) -> Result<Option<Vec<u8>>, String> {
    Ok(load_secret_blobs(conn, id)?.password)
}

#[cfg(test)]
pub fn raw_private_key_blob(conn: &Connection, id: i64) -> Result<Option<Vec<u8>>, String> {
    Ok(load_secret_blobs(conn, id)?.private_key)
}

struct SecretBlobs {
    password: Option<Vec<u8>>,
    passphrase: Option<Vec<u8>>,
    private_key: Option<Vec<u8>>,
    private_key_path: Option<String>,
}

fn load_secret_blobs(conn: &Connection, id: i64) -> Result<SecretBlobs, String> {
    conn.query_row(
        "SELECT password_blob, passphrase_blob, private_key_blob, private_key_path FROM hosts WHERE id = ?1",
        params![id],
        |row| {
            Ok(SecretBlobs {
                password: row.get(0)?,
                passphrase: row.get(1)?,
                private_key: row.get(2)?,
                private_key_path: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(db_err)?
    .ok_or_else(|| "主机不存在".into())
}

fn resolve_private_key(
    auth: &str,
    key_path: Option<String>,
    existing: Option<&SecretBlobs>,
) -> Result<(Option<String>, Option<Vec<u8>>), String> {
    if auth != "private_key" {
        return Ok((None, None));
    }
    if let Some(path) = key_path.as_deref() {
        match read_private_key(path) {
            Ok(pem) => return Ok((key_path, Some(secrets::protect(&pem)?))),
            Err(err) => {
                let same_path = existing
                    .and_then(|item| item.private_key_path.as_deref())
                    .is_some_and(|old| old == path);
                if same_path {
                    if let Some(blob) = existing.and_then(|item| item.private_key.clone()) {
                        return Ok((key_path, Some(blob)));
                    }
                }
                return Err(err);
            }
        }
    }
    if let Some(existing) = existing {
        if let Some(blob) = existing.private_key.clone() {
            return Ok((existing.private_key_path.clone().or(key_path), Some(blob)));
        }
    }
    Err("请选择私钥文件".into())
}

fn seal_optional(value: Option<&str>) -> Result<Option<Vec<u8>>, String> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(plain) => Ok(Some(secrets::protect(plain)?)),
        None => Ok(None),
    }
}

fn open_optional(blob: Option<Vec<u8>>) -> Result<Option<String>, String> {
    match blob {
        Some(bytes) => Ok(Some(secrets::unprotect(&bytes)?)),
        None => Ok(None),
    }
}

fn db_err(err: rusqlite::Error) -> String {
    format!("本地数据库错误: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Connection {
        open(std::path::Path::new(":memory:")).expect("open")
    }

    #[test]
    fn stores_host_without_plaintext_password() {
        let conn = memory();
        let saved = save_host(
            &conn,
            HostInput {
                id: None,
                group_id: None,
                name: "lab".into(),
                host: "127.0.0.1".into(),
                port: 22,
                username: "ubuntu".into(),
                auth_method: "password".into(),
                private_key_path: None,
                password: Some("s3cret-pass".into()),
                passphrase: None,
            },
        )
        .expect("save");
        assert!(saved.has_password);
        let blob = raw_password_blob(&conn, saved.id)
            .expect("blob")
            .expect("present");
        assert!(!blob
            .windows(b"s3cret-pass".len())
            .any(|w| w == b"s3cret-pass"));
        let loaded = load_host_secret(&conn, saved.id).expect("load");
        assert_eq!(loaded.password.as_deref(), Some("s3cret-pass"));
        let listed = list_hosts(&conn).expect("list");
        let json = serde_json::to_string(&listed).expect("json");
        assert!(!json.contains("s3cret-pass"));
    }

    #[test]
    fn keeps_password_when_edit_leaves_it_blank() {
        let conn = memory();
        let saved = save_host(
            &conn,
            HostInput {
                id: None,
                group_id: None,
                name: "lab".into(),
                host: "10.0.0.2".into(),
                port: 22,
                username: "root".into(),
                auth_method: "password".into(),
                private_key_path: None,
                password: Some("keep-me".into()),
                passphrase: None,
            },
        )
        .unwrap();
        save_host(
            &conn,
            HostInput {
                id: Some(saved.id),
                group_id: None,
                name: "lab-2".into(),
                host: "10.0.0.2".into(),
                port: 2222,
                username: "root".into(),
                auth_method: "password".into(),
                private_key_path: None,
                password: Some(String::new()),
                passphrase: None,
            },
        )
        .unwrap();
        let loaded = load_host_secret(&conn, saved.id).unwrap();
        assert_eq!(loaded.password.as_deref(), Some("keep-me"));
        assert_eq!(loaded.host.port, 2222);
    }

    #[test]
    fn stores_private_key_without_plaintext_and_survives_missing_file() {
        let conn = memory();
        let path =
            std::env::temp_dir().join(format!("lslite-key-{}-{}.pem", std::process::id(), "store"));
        let marker = "FAKE-PRIVATE-KEY-MATERIAL";
        std::fs::write(&path, format!("{marker}\n")).expect("write");
        let path_text = path.to_string_lossy().to_string();
        let saved = save_host(
            &conn,
            HostInput {
                id: None,
                group_id: None,
                name: "key-host".into(),
                host: "127.0.0.1".into(),
                port: 22,
                username: "ubuntu".into(),
                auth_method: "private_key".into(),
                private_key_path: Some(path_text.clone()),
                password: None,
                passphrase: Some("key-pass".into()),
            },
        )
        .expect("save");
        assert!(saved.has_private_key);
        let blob = raw_private_key_blob(&conn, saved.id)
            .expect("blob")
            .expect("present");
        assert!(!blob
            .windows(marker.len())
            .any(|window| window == marker.as_bytes()));
        let listed = serde_json::to_string(&list_hosts(&conn).expect("list")).expect("json");
        assert!(!listed.contains(marker));
        std::fs::remove_file(&path).expect("remove");
        save_host(
            &conn,
            HostInput {
                id: Some(saved.id),
                group_id: None,
                name: "key-host-2".into(),
                host: "127.0.0.1".into(),
                port: 22,
                username: "ubuntu".into(),
                auth_method: "private_key".into(),
                private_key_path: Some(path_text),
                password: None,
                passphrase: Some(String::new()),
            },
        )
        .expect("resave");
        let loaded = load_host_secret(&conn, saved.id).expect("load");
        assert_eq!(
            loaded.private_key.as_deref(),
            Some("FAKE-PRIVATE-KEY-MATERIAL\n")
        );
        assert_eq!(loaded.passphrase.as_deref(), Some("key-pass"));
        assert_eq!(loaded.host.name, "key-host-2");
    }
}
