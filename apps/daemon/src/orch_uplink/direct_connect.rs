use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::ErrorKind;
pub(super) mod socket;
use socket::open_ws_socket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::Message;

use crate::naccount;
use crate::SharedDeviceRegistryStore;

use super::client::{orch_http_client, send_orch_json, validate_audience};
use super::identity::InstallationIdentity;
mod actions;
use super::state::{
    read_principal_state, status_json, write_principal_state, PrincipalUplinkState,
};
use super::{err, UplinkResult};
pub(super) use actions::execute_loom_task;

struct WorkerEntry {
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
}

static WORKERS: OnceLock<Mutex<HashMap<String, WorkerEntry>>> = OnceLock::new();

fn worker_map() -> &'static Mutex<HashMap<String, WorkerEntry>> {
    WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn is_worker_connected(loom_id: &str) -> bool {
    worker_map()
        .lock()
        .ok()
        .and_then(|m| m.get(loom_id).map(|e| e.connected.load(Ordering::Relaxed)))
        .unwrap_or(false)
}

pub(crate) fn stop_worker(loom_id: &str) {
    if let Ok(mut map) = worker_map().lock() {
        if let Some(prev) = map.remove(loom_id) {
            prev.stop.store(true, Ordering::Relaxed);
            prev.connected.store(false, Ordering::Relaxed);
        }
    }
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn os_slug() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

fn active_state(root: &Path, id: &str) -> Option<PrincipalUplinkState> {
    let s = naccount::current_session(root).ok()??;
    read_principal_state(root, &s.issuer, &s.principal)
        .ok()?
        .filter(|p| p.loom_id == id && p.can_execute && p.halted_reason.is_none())
}

#[cfg(test)]
pub(super) fn spawn_ws_worker_for_test(
    loom_id: String,
    label: String,
    ws_url: String,
    node_token: String,
    device_registry: SharedDeviceRegistryStore,
    root: PathBuf,
) {
    spawn_ws_worker(
        loom_id,
        label,
        ws_url,
        node_token,
        device_registry,
        root,
        None,
    );
}

fn spawn_ws_worker(
    loom_id: String,
    label: String,
    ws_url: String,
    node_token: String,
    device_registry: SharedDeviceRegistryStore,
    root: PathBuf,
    generation: Option<u64>,
) {
    stop_worker(&loom_id);
    let stop = Arc::new(AtomicBool::new(false));
    let connected = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = worker_map().lock() {
        map.insert(
            loom_id.clone(),
            WorkerEntry {
                stop: stop.clone(),
                connected: connected.clone(),
            },
        );
    }
    thread::spawn(move || {
        let current = || {
            generation.is_none_or(|g| {
                active_state(&root, &loom_id).is_some_and(|s| s.enrollment_generation == g)
            })
        };
        let metrics = json!({"cpu_usage_pct":0.0,"free_mem_mib":0,"free_disk_gib":0,"active_tasks":0,"max_concurrency":1});
        let mut published = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if !current() {
                break;
            }
            if let Ok(mut ws) = open_ws_socket(&ws_url) {
                let auth = json!({
                    "type": "authenticate",
                    "attempt_version": 1,
                    "node_id": loom_id,
                    "node_token": node_token,
                    "profile": {
                        "node_id": loom_id,
                        "display_name": label,
                        "os": os_slug(),
                        "tags": ["loom", "naccount-bound"],
                        "agents": [],
                        "apps": [{"app_id": "loom", "display_name": label, "protocol": "loom_http", "healthy": true}],
                        "workspaces": [],
                        "lan": {"lan_segment_id": "naccount-uplink", "local_ips": [], "peer_probe_port": null, "project_origin_id": null},
                        "metrics": metrics,
                        "online": true,
                        "last_heartbeat_ms": now_ms()
                    }
                });
                if ws.send(Message::Text(auth.to_string().into())).is_err() {
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let mut last_hb = Instant::now();
                loop {
                    if !connected.load(Ordering::Relaxed)
                        && last_hb.elapsed() >= Duration::from_secs(10)
                    {
                        break;
                    }
                    if stop.load(Ordering::Relaxed) {
                        let _ = ws.close(None);
                        break;
                    }
                    if last_hb.elapsed() >= Duration::from_secs(20) {
                        if !current() {
                            break;
                        }
                        last_hb = Instant::now();
                        let hb = json!({
                            "type": "heartbeat",
                            "node_id": loom_id,
                            "metrics": metrics,
                            "workspaces": [],
                            "ts_ms": now_ms()
                        });
                        if ws.send(Message::Text(hb.to_string().into())).is_err() {
                            break;
                        }
                    }
                    if let Some(g) = generation.filter(|_| {
                        connected.load(Ordering::Relaxed)
                            && published.elapsed() >= Duration::from_secs(20)
                    }) {
                        let Ok(_guard) = super::client::UPLINK_LOCK.lock() else {
                            break;
                        };
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        published = Instant::now();
                        if let Err(e) = super::client::publish_locked(
                            &root,
                            &device_registry,
                            None,
                            Some((&loom_id, g)),
                        ) {
                            if e.status < 500 {
                                break;
                            }
                        }
                    }
                    match ws.read() {
                        Ok(Message::Text(txt)) => {
                            let Ok(frame) = serde_json::from_str::<Value>(&txt) else {
                                continue;
                            };
                            match frame["type"].as_str() {
                                Some("welcome") => {
                                    if frame["node_id"] != loom_id {
                                        break;
                                    }
                                    connected.store(true, Ordering::Relaxed);
                                }
                                Some("ping") => {
                                    let pong = json!({"type": "pong", "ts_ms": frame["ts_ms"].as_u64().unwrap_or_else(now_ms)});
                                    let _ = ws.send(Message::Text(pong.to_string().into()));
                                }
                                Some("dispatch_task") => {
                                    if !connected.load(Ordering::Relaxed)
                                        || stop.load(Ordering::Relaxed)
                                        || !current()
                                    {
                                        break;
                                    }
                                    let task = &frame["task"];
                                    let Some(task_id) = task["task_id"].as_str() else {
                                        continue;
                                    };
                                    let attempt = json!({
                                        "turn_count": task["session"]["turn_count"].as_u64().unwrap_or(0),
                                        "retry_count": task["retry_count"].as_u64().unwrap_or(0)
                                    });
                                    let running = json!({
                                        "type": "task_state_update",
                                        "task_id": task_id,
                                        "attempt": attempt,
                                        "state": "running",
                                        "exit_code": null,
                                        "summary": "Executing on NAccount-connected Loom",
                                        "ts_ms": now_ms()
                                    });
                                    if ws.send(Message::Text(running.to_string().into())).is_err() {
                                        break;
                                    }
                                    let (ok_flag, summary, output) = execute_loom_task(
                                        &loom_id,
                                        &task["req"]["payload"],
                                        &device_registry,
                                        &root,
                                    );
                                    let ts = now_ms();
                                    let log_batch = json!({
                                        "type": "task_log_batch",
                                        "task_id": task_id,
                                        "attempt": attempt,
                                        "entries": [{
                                            "stream": if ok_flag { "stdout" } else { "stderr" },
                                            "message": output,
                                            "ts_ms": ts
                                        }]
                                    });
                                    if ws
                                        .send(Message::Text(log_batch.to_string().into()))
                                        .is_err()
                                    {
                                        break;
                                    }
                                    let done = json!({
                                        "type": "task_state_update",
                                        "task_id": task_id,
                                        "attempt": attempt,
                                        "state": if ok_flag { "succeeded" } else { "failed" },
                                        "exit_code": if ok_flag { 0 } else { 1 },
                                        "summary": summary,
                                        "ts_ms": now_ms()
                                    });
                                    if ws.send(Message::Text(done.to_string().into())).is_err() {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        Ok(Message::Ping(p)) => {
                            let _ = ws.send(Message::Pong(p));
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(ref io_err))
                            if matches!(
                                io_err.kind(),
                                ErrorKind::WouldBlock | ErrorKind::TimedOut
                            ) => {}
                        Err(_) => break,
                    }
                }
                connected.store(false, Ordering::Relaxed);
            }
            if !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
}

pub(crate) fn connect(
    root: &Path,
    audience_raw: &str,
    label_raw: Option<&str>,
    rotate_key: bool,
    device_registry: &SharedDeviceRegistryStore,
    restore: Option<&PrincipalUplinkState>,
) -> UplinkResult<Value> {
    let audience = validate_audience(audience_raw)?;
    let _guard = super::client::UPLINK_LOCK
        .lock()
        .map_err(|_| err(503, "orch_uplink_busy"))?;
    let session = naccount::current_session(root)
        .map_err(|e| err(e.status, e.code))?
        .ok_or_else(|| err(401, "naccount_signed_out"))?;
    let prior = read_principal_state(root, &session.issuer, &session.principal)?;
    if let Some(expected) = restore {
        super::compute::check_restore(prior.as_ref(), expected)?;
    }
    if !rotate_key && label_raw.is_none() {
        if let Some(s) = prior.as_ref().filter(|s| {
            s.audience == audience && s.halted_reason.is_none() && is_worker_connected(&s.loom_id)
        }) {
            return Ok(status_json(Some(s), true));
        }
    }
    let default_label = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Loom Host".to_owned());
    let label: String = label_raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_label)
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if label.trim().is_empty() {
        return Err(err(400, "orch_uplink_label_invalid"));
    }
    let identity = InstallationIdentity::load_or_create(
        root,
        &session.issuer,
        &session.principal,
        rotate_key,
    )?;
    let proof_ts = now_ms().max(prior.as_ref().map(|p| p.last_proof_at_ms + 1).unwrap_or(1));
    let nonce = InstallationIdentity::random_nonce();
    let (active_session, uplink_res) =
        naccount::loom_call(root, "POST", "/api/orch/v1/loom-uplink", |active| {
            let proof = identity
                .uplink_connect_proof(
                    &active.issuer,
                    &active.client_id,
                    &active.principal,
                    &label,
                    &audience,
                    proof_ts,
                    &nonce,
                )
                .map_err(|e| naccount::error(e.status, e.code))?;
            Ok(Some(json!({
                "publicKey": identity.public_key,
                "label": label,
                "audience": audience,
                "proof": proof,
            })))
        })
        .map_err(|e| err(e.status, e.code))?;
    let assertion = uplink_res["assertion"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err(502, "orch_uplink_assertion_invalid"))?;
    let jti = uplink_res["jti"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err(502, "orch_uplink_assertion_invalid"))?;
    let binding_version = uplink_res["bindingVersion"]
        .as_u64()
        .filter(|&v| v > 0)
        .ok_or_else(|| err(502, "orch_uplink_assertion_invalid"))?;
    let enrollment_generation = uplink_res["enrollmentGeneration"]
        .as_u64()
        .filter(|&v| v > 0)
        .ok_or_else(|| err(502, "orch_uplink_assertion_invalid"))?;
    let bind_sig = identity.uplink_bind_ws_signature(&active_session.issuer, &audience, jti)?;
    let connect_url = format!("{audience}/v1/loom/connect");
    let connect_body = serde_json::to_string(&json!({
        "assertion": assertion,
        "signature": bind_sig,
        "profile": {"os": os_slug(), "tags": ["loom", "naccount-bound"]},
    }))
    .map_err(|_| err(500, "orch_uplink_serialize_failed"))?;
    let client = orch_http_client(&audience)?;
    let (status, res_json) = send_orch_json(&client, "POST", &connect_url, connect_body)?;
    if status != 200 {
        return Err(match status {
            403 => err(403, "orch_uplink_connect_denied"),
            409 => err(409, "orch_uplink_connect_conflict"),
            _ => err(503, "orch_uplink_connect_unconfirmed"),
        });
    }
    let workspace = res_json["workspace"]
        .as_str()
        .filter(|w| w.len() == 64 && w.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(|| err(502, "orch_uplink_connect_invalid"))?
        .to_owned();
    let ws_url = format!(
        "{}/w/{workspace}/v1/nodes/ws",
        audience.replacen("http", "ws", 1)
    );
    if res_json["protocol"] != "loom.uplink.v1"
        || res_json["wsUrl"] != ws_url
        || res_json["loomId"] != identity.loom_id
        || res_json["bindingVersion"] != binding_version
        || res_json["enrollmentGeneration"] != enrollment_generation
        || active_session.principal != session.principal
        || active_session.issuer != session.issuer
    {
        return Err(err(502, "orch_uplink_connect_invalid"));
    }
    let node_token = res_json["nodeToken"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| err(502, "orch_uplink_connect_invalid"))?
        .to_owned();
    let previous = prior.as_ref().filter(|p| {
        p.loom_id == identity.loom_id
            && p.audience == audience
            && p.workspace.as_ref() == Some(&workspace)
            && p.binding_version == binding_version
            && p.halted_reason.is_none()
    });
    let local_compute = previous.and_then(|p| p.local_compute.clone());
    let otter_compute = previous
        .map(|p| p.otter_compute.clone())
        .unwrap_or_default();
    let preserved_shared = prior
        .filter(|p| p.loom_id == identity.loom_id && p.audience == audience)
        .map(|p| p.shared_device_ids)
        .unwrap_or_default();
    let saved = write_principal_state(
        root,
        PrincipalUplinkState {
            issuer: active_session.issuer,
            principal: active_session.principal,
            audience,
            loom_id: identity.loom_id.clone(),
            public_key: identity.public_key,
            label: label.clone(),
            workspace: Some(workspace),
            binding_version,
            enrollment_generation,
            enrolled_at_ms: now_ms(),
            last_proof_at_ms: proof_ts,
            shared_device_ids: preserved_shared,
            last_confirmed_revision: 0,
            pending_publication: None,
            halted_reason: None,
            ws_url: Some(ws_url.clone()),
            node_token: None,
            can_execute: true,
            local_compute,
            otter_compute,
        },
    )?;
    super::client::publish_locked(
        root,
        device_registry,
        None,
        Some((&saved.loom_id, enrollment_generation)),
    )?;
    spawn_ws_worker(
        identity.loom_id,
        label,
        ws_url,
        node_token,
        device_registry.clone(),
        root.to_path_buf(),
        Some(enrollment_generation),
    );
    super::compute::resume_locked(root, &saved);
    Ok(status_json(
        read_principal_state(root, &saved.issuer, &saved.principal)?.as_ref(),
        true,
    ))
}
