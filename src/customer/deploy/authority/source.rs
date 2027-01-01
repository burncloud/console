//! Private Linux resident control protocol. Ticket bytes never enter SQL or errors.
use super::super::valid_hex;
use super::{plan, unavailable, PgConnection, PgPool};
use crate::ApiError;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::digest::{digest, SHA256};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs, io,
    net::SocketAddrV4,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

pub(super) struct Seeds {
    pub(super) roots: [String; 2],
    pub(super) nodes: [String; 2],
}

async fn connect(root: &str) -> io::Result<UnixStream> {
    #[cfg(test)]
    if root.starts_with("fixture:") {
        return super::tests::socket(root).map_err(|_| io::ErrorKind::NotConnected.into());
    }
    let root = Path::new(root);
    let uid = fs::metadata("/proc/self")?.uid();
    let path = root.join("control.sock");
    let dir = fs::symlink_metadata(root)?;
    let socket = fs::symlink_metadata(&path)?;
    if uid == 0
        || fs::canonicalize(root)? != root
        || !dir.is_dir()
        || dir.uid() != uid
        || dir.mode() & 0o777 != 0o700
        || !socket.file_type().is_socket()
        || socket.uid() != uid
        || socket.mode() & 0o777 != 0o600
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let stream = UnixStream::connect(path).await?;
    if stream.peer_cred()?.uid() != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(stream)
}

async fn request(root: &str, body: Value) -> Result<Value, ApiError> {
    timeout(Duration::from_secs(1), async {
        let mut stream = connect(root).await.ok()?;
        stream.write_all(body.to_string().as_bytes()).await.ok()?;
        stream.shutdown().await.ok()?;
        let mut bytes = Vec::new();
        stream.take(32_769).read_to_end(&mut bytes).await.ok()?;
        let reply: Value = serde_json::from_slice(&bytes).ok()?;
        (bytes.len() <= 32_768 && reply["result"] == "ok").then_some(reply)
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(unavailable)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    addr: Endpoint,
    cap: String,
    content: Content,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    id: String,
    addrs: Vec<Direct>,
}
#[derive(Deserialize)]
enum Direct {
    Ip(SocketAddrV4),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Content {
    digest: String,
    size: i64,
    index: String,
}

fn decode(link: &str) -> Option<Ticket> {
    if link.len() > 8192 {
        return None;
    }
    let encoded = link.strip_prefix("burncloud1_")?;
    let t: Ticket = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?;
    (valid_hex(&t.addr.id, 64)
        && valid_hex(&t.cap, 64)
        && (1..=32).contains(&t.addr.addrs.len())
        && t.addr.addrs.iter().all(|Direct::Ip(a)| {
            a.port() >= 1024
                && !a.ip().is_unspecified()
                && !a.ip().is_link_local()
                && !a.ip().is_broadcast()
                && !a.ip().is_multicast()
        })
        && valid_hex(t.content.index.strip_prefix("sha256:")?, 64))
    .then_some(t)
}

pub(super) fn identity(link: &str) -> Result<(String, String), ApiError> {
    let t = decode(link).ok_or_else(unavailable)?;
    let pair = format!("{}:{}", t.addr.id, t.cap);
    Ok((
        URL_SAFE_NO_PAD.encode(digest(&SHA256, pair.as_bytes())),
        t.content.index,
    ))
}

impl Seeds {
    async fn status(&self, pool: usize) -> Result<Vec<Value>, ApiError> {
        let reply = request(&self.roots[pool], json!({"action":"status"})).await?;
        let pinned = |r: &Value, (name, size, hash): (&str, i64, &str)| {
            r["digest"] == format!("sha256:{hash}")
                && r["bytes"] == size
                && (pool == 1 || r["name"] == name)
        };
        let matches = if pool == 0 {
            reply["archives"].as_array().is_some_and(|a| {
                a.len() == 2 && a.iter().zip(plan::FILES).all(|(r, f)| pinned(r, f))
            })
        } else {
            reply.get("archives").is_none() && pinned(&reply, plan::FILES[2])
        };
        let node = &self.nodes[pool];
        if !matches || !valid_hex(node, 64) || reply["node_id"] != *node {
            return Err(unavailable());
        }
        reply["grants"].as_array().cloned().ok_or_else(unavailable)
    }

    pub(super) async fn live(&self, ids: &[String]) -> Result<bool, ApiError> {
        if ids.len() != 3
            || ids
                .iter()
                .enumerate()
                .any(|(i, id)| !valid_hex(id, 32) || ids[..i].contains(id))
        {
            return Ok(false);
        }
        for pool in 0..2 {
            let grants = self.status(pool).await?;
            for (i, id) in ids.iter().enumerate().filter(|(i, _)| i / 2 == pool) {
                if !grants.iter().any(|g| {
                    g["grant_id"] == *id
                        && (pool == 1 || g["resource"] == plan::FILES[i].0)
                        && g["remaining_ms"]
                            .as_u64()
                            .is_some_and(|ms| (1..=7_200_000).contains(&ms))
                }) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    pub(super) async fn withdraw(&self, pool: usize, id: &str, require_live: bool) -> bool {
        if !valid_hex(id, 32) || self.status(pool).await.is_err() {
            return false;
        }
        let body = json!({"action":"revoke","grant_id":id});
        request(&self.roots[pool], body).await.is_ok_and(|r| {
            r["grant_id"] == id
                && r["revoked"]
                    .as_bool()
                    .is_some_and(|removed| removed || !require_live)
        })
    }

    pub(super) async fn revoke(&self, ids: &[String], require_live: bool) -> bool {
        let mut ok = ids.len() == 3;
        for (i, id) in ids.iter().take(3).enumerate() {
            ok &= self.withdraw(i / 2, id, require_live).await;
        }
        ok
    }

    async fn collect(
        &self,
        seconds: u64,
        batches: &mut [Vec<String>; 2],
        log: &mut PgConnection,
        task: i64,
    ) -> Result<Vec<String>, ApiError> {
        let mut links = Vec::new();
        for (pool, ids) in batches.iter_mut().enumerate() {
            self.status(pool).await?;
            let body = json!({"action":"issue","seconds":seconds});
            let reply = request(&self.roots[pool], body).await?;
            let bundle = reply["grant_ids"].as_array();
            for id in bundle.into_iter().flatten().filter_map(Value::as_str) {
                if valid_hex(id, 32) {
                    ids.push(id.to_owned());
                }
            }
            if let Some(id) = reply["grant_id"].as_str().filter(|id| valid_hex(id, 32)) {
                if !ids.iter().any(|x| x == id) {
                    ids.push(id.to_owned());
                }
            }
            sqlx::query("INSERT INTO console_receive_orphans(task,model,ids) VALUES($1,$2,$3)")
                .bind(task)
                .bind(pool == 1)
                .bind(ids.as_slice())
                .execute(&mut *log)
                .await?;
            let bundle = bundle.ok_or_else(unavailable)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| unavailable())?
                .as_secs();
            let expires = reply["expires_at_utc"].as_u64().ok_or_else(unavailable)?;
            if bundle.len() != 2 - pool
                || !bundle
                    .iter()
                    .zip(ids.as_slice())
                    .all(|(slot, id)| slot == id)
                || ids.len() != 2 - pool
                || reply["lease_seconds"] != seconds
                || !((seconds - 2)..=seconds).contains(&expires.saturating_sub(now))
            {
                return Err(unavailable());
            }
            for link in reply["ticket"].as_str().ok_or_else(unavailable)?.lines() {
                let t = decode(link).ok_or_else(unavailable)?;
                let (_, size, hash) = plan::FILES.get(links.len()).ok_or_else(unavailable)?;
                if t.addr.id != self.nodes[pool]
                    || t.content.digest != format!("sha256:{hash}")
                    || t.content.size != *size
                {
                    return Err(unavailable());
                }
                links.push(link.to_owned());
            }
            if links.len() != 2 + pool {
                return Err(unavailable());
            }
        }
        Ok(links)
    }

    pub(super) async fn issue(
        &self,
        seconds: i64,
        db: &PgPool,
        task: i64,
    ) -> Result<(Vec<String>, Vec<String>), ApiError> {
        if !(60..=7200).contains(&seconds) {
            return Err(unavailable());
        }
        let mut log = db.acquire().await?;
        let pending: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM console_receive_orphans WHERE task=$1)")
                .bind(task)
                .fetch_one(&mut *log)
                .await?;
        if pending {
            return Err(unavailable());
        }
        let mut batches = [Vec::new(), Vec::new()];
        if let Ok(links) = self
            .collect(seconds.cast_unsigned(), &mut batches, &mut log, task)
            .await
        {
            let ids = batches.concat();
            if matches!(self.live(&ids).await, Ok(true)) {
                return Ok((ids, links));
            }
        }
        for (pool, ids) in batches.iter().enumerate() {
            for id in ids {
                self.withdraw(pool, id, false).await;
            }
        }
        Err(unavailable())
    }
}
