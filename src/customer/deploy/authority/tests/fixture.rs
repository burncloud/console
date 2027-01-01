use super::super::plan;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

static GRANTS: Mutex<Vec<(usize, String, Instant)>> = Mutex::new(Vec::new());
pub(super) static OTHER_INDEX: AtomicBool = AtomicBool::new(false);
pub(super) static FAIL_AFTER_ARCHIVES: AtomicBool = AtomicBool::new(false);
pub(super) static OFFLINE: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) fn clear() {
    GRANTS.lock().unwrap().clear();
}

pub(super) fn count() -> usize {
    GRANTS.lock().unwrap().len()
}

pub(in super::super) fn socket(root: &str) -> Result<UnixStream, crate::ApiError> {
    if OFFLINE.load(Ordering::Relaxed) {
        return Err(super::super::unavailable());
    }
    let pool = ["fixture:0", "fixture:1"]
        .iter()
        .position(|v| *v == root)
        .ok_or_else(super::super::unavailable)?;
    let (client, mut server) = UnixStream::pair().map_err(|_| super::super::unavailable())?;
    tokio::spawn(async move {
        let mut body = Vec::new();
        server.read_to_end(&mut body).await.unwrap();
        let request: Value = serde_json::from_slice(&body).unwrap();
        super::races::pause(&request["action"]).await;
        let reply = respond(pool, &request);
        let bytes = serde_json::to_vec(&reply).unwrap();
        server.write_all(&bytes).await.unwrap();
        server.shutdown().await.unwrap();
    });
    Ok(client)
}

fn respond(pool: usize, request: &Value) -> Value {
    let now = Instant::now();
    let mut grants = GRANTS.lock().unwrap();
    grants.retain(|g| g.2 > now);
    let node = ["a", "b"][pool].repeat(64);
    let archives = plan::FILES[..2].iter().map(|(name, size, hash)| {
        json!({"name":name,"bytes":size,"digest":format!("sha256:{hash}")})
    }).collect::<Vec<_>>();
    match request["action"].as_str() {
        Some("status") => {
            let mut rows = Vec::new();
            for (i, id, end) in grants.iter().filter(|g| g.0 / 2 == pool) {
                let mut row =
                    json!({"grant_id":id,"remaining_ms":end.duration_since(now).as_millis()});
                if pool == 0 {
                    row["resource"] = json!(plan::FILES[*i].0);
                }
                rows.push(row);
            }
            let (_, size, hash) = plan::FILES[2];
            if pool == 0 {
                json!({"result":"ok","node_id":node,"grants":rows,"archives":archives,"bytes":plan::TOTAL-size})
            } else {
                json!({"result":"ok","node_id":node,"grants":rows,"digest":format!("sha256:{hash}"),"bytes":size})
            }
        }
        Some("revoke") => {
            let id = &request["grant_id"];
            let before = grants.len();
            grants.retain(|g| g.0 / 2 != pool || id != g.1.as_str());
            json!({"result":"ok","grant_id":id,"revoked":before!=grants.len()})
        }
        Some("issue") => {
            let seconds = request["seconds"].as_u64().unwrap();
            assert!((60..=7200).contains(&seconds));
            let expires = UNIX_EPOCH.elapsed().unwrap().as_secs() + seconds;
            let mut ids = Vec::new();
            let mut links = Vec::new();
            for i in if pool == 0 { 0..2 } else { 2..3 } {
                let n = NEXT.fetch_add(1, Ordering::Relaxed);
                let (_, size, hash) = plan::FILES[i];
                let index = if OTHER_INDEX.load(Ordering::Relaxed) {
                    i + 4
                } else {
                    i
                };
                let data = json!({"addr":{"id":node,"addrs":[{"Ip":"127.0.0.1:12345"}]},"cap":format!("{n:064x}"),
                    "content":{"digest":format!("sha256:{hash}"),"size":size,"index":format!("sha256:{index:064x}")}});
                let encoded = URL_SAFE_NO_PAD.encode(data.to_string());
                links.push(format!("burncloud1_{encoded}"));
                let id = format!("{n:032x}");
                grants.push((i, id.clone(), now + Duration::from_secs(seconds)));
                ids.push(id);
            }
            let mut response = json!({"result":"ok","grant_ids":ids,"ticket":links.join("\n"),
                "lease_seconds":seconds,"expires_at_utc":expires});
            if pool == 0 {
                response["archives"] = json!(archives);
                if FAIL_AFTER_ARCHIVES.swap(false, Ordering::SeqCst) {
                    OFFLINE.store(true, Ordering::SeqCst);
                }
            } else {
                response["grant_id"] = json!(ids[0]);
            }
            response
        }
        _ => json!({"result":"rejected"}),
    }
}
