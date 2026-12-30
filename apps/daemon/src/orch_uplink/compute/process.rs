use super::super::identity::InstallationIdentity;
use super::{client, direct_connect, err, package, Grant, Job, UplinkResult};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

// Mirror orch-engine's catalog target derivation. A valid child credential must never
// cause the local projects directory to be advertised as that child.
pub(super) fn local_node(owner: &super::Owner) -> String {
    let hash = |s: String| format!("{:x}", Sha256::digest(s));
    let id = hash(format!("{}:{}", owner.loom_id, crate::LOCAL_REGISTRY_HOST));
    let epoch = hash(format!(
        "loom-{id}:{}:{}",
        owner.binding_version, owner.enrollment_generation
    ));
    format!("orch-loom-{}", hash(format!("{epoch}:true")))
}

pub(super) fn validate(root: &Path, path: &Path) -> UplinkResult<PathBuf> {
    let bad = || err(400, "orch_projects_invalid");
    if !path.is_absolute()
        || path.parent().is_none()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(bad());
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(b'C')))
    {
        return Err(bad());
    }
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let m = part.symlink_metadata().map_err(|_| bad())?;
        if !m.is_dir() || loom_security::metadata_has_link_semantics(&m) {
            return Err(bad());
        }
    }
    let canonical = fs::canonicalize(path).map_err(|_| bad())?;
    let control = fs::canonicalize(root).map_err(|_| bad())?;
    if canonical.parent().is_none()
        || canonical.starts_with(&control)
        || control.starts_with(&canonical)
    {
        return Err(bad());
    }
    let mut project = false;
    for entry in fs::read_dir(path).map_err(|_| bad())? {
        let m = entry
            .map_err(|_| bad())?
            .path()
            .symlink_metadata()
            .map_err(|_| bad())?;
        if loom_security::metadata_has_link_semantics(&m) {
            return Err(bad());
        }
        project |= m.is_dir();
    }
    if !project {
        return Err(bad());
    }
    Ok(path.into())
}

fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for k in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        // hc resolves its per-user Windows Core endpoint from USERNAME. A
        // managed node must see the desktop user's Core, not a fallback one.
        #[cfg(windows)]
        "USERNAME",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "PATHEXT",
        "COMPUTERNAME",
        "HOSTNAME",
        "LANG",
    ] {
        if let Some(v) = env::var_os(k) {
            c.env(k, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}

struct Managed(Child);
impl Drop for Managed {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.0.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn probe(path: &Path) -> UplinkResult<()> {
    let bad = || err(422, "orch_probe_failed");
    let mut child = Managed(
        command(path)
            .arg("--loom-probe")
            .spawn()
            .map_err(|_| bad())?,
    );
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(status) = child.0.try_wait().map_err(|_| bad())? {
            let mut out = String::new();
            child
                .0
                .stdout
                .take()
                .ok_or_else(bad)?
                .take(128)
                .read_to_string(&mut out)
                .map_err(|_| bad())?;
            if status.success()
                && out.trim() == format!("{} {}", package::PROTOCOL, package::platform())
            {
                return Ok(());
            }
            return Err(bad());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(bad())
}

fn pair(job: &Job, workspace: &str, hub: &str) -> UplinkResult<Value> {
    let s = job.active()?;
    let id = InstallationIdentity::load_or_create(&job.root, &s.issuer, &s.principal, false)?;
    if id.loom_id != s.loom_id || s.public_key != id.public_key {
        return Err(err(409, "orch_identity_changed"));
    }
    let timestamp = direct_connect::now_ms();
    let nonce = InstallationIdentity::random_nonce();
    let (_, signature) = id.sign_json(&json!([
        "loom.local-pair.v1",
        s.audience,
        workspace,
        id.loom_id,
        s.binding_version,
        s.enrollment_generation,
        timestamp,
        nonce
    ]))?;
    let body = json!({"bindingVersion":s.binding_version,"enrollmentGeneration":s.enrollment_generation,"publicKey":id.public_key,"timestamp":timestamp,"nonce":nonce,"signature":signature});
    let url = format!("{hub}/v1/looms/{}/local-pair", id.loom_id);
    let (status, receipt) = client::send_orch_json(
        &client::orch_http_client(&s.audience)?,
        "POST",
        &url,
        body.to_string(),
    )?;
    if status != 200 {
        return Err(err(
            502,
            match status {
                403 => "orch_pair_forbidden",
                409 => "orch_pair_conflict",
                _ => "orch_pair_unavailable",
            },
        ));
    }
    if !receipt["expiresAt"]
        .as_u64()
        .is_some_and(|t| t > direct_connect::now_ms() && t <= timestamp + 150_000)
    {
        return Err(err(502, "orch_pair_expired"));
    }
    Ok(receipt)
}

enum Event {
    HerdrFailed,
    CredentialsFailed,
    Connected(bool, bool),
    Disconnected,
    Drain(bool),
}

fn events(out: std::process::ChildStdout, node: String) -> UplinkResult<mpsc::Receiver<Event>> {
    let (tx, rx) = mpsc::sync_channel(8);
    thread::Builder::new()
        .name("orch-events".into())
        .spawn(move || {
            let mut reader = BufReader::new(out);
            loop {
                let mut line = String::new();
                if reader.by_ref().take(8192).read_line(&mut line).is_err() || !line.ends_with('\n')
                {
                    break;
                }
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let event = match v["event"].as_str() {
                    Some("node_start_failed") if v["node_id"] == node => {
                        match v["stage"].as_str() {
                            Some("herdr") => Event::HerdrFailed,
                            Some("credentials") => Event::CredentialsFailed,
                            _ => continue,
                        }
                    }
                    Some("node_connected") if v["node_id"] == node => {
                        Event::Connected(v["drain"] == 1, v["herdr"] == true)
                    }
                    Some("node_disconnected") => Event::Disconnected,
                    Some("node_drain") => Event::Drain(v["idle"] == true),
                    _ => continue,
                };
                if tx.send(event).is_err() {
                    break;
                }
            }
        })
        .map_err(|_| err(500, "orch_events_unavailable"))?;
    Ok(rx)
}

pub(super) fn run(
    job: &Job,
    exe: &Path,
    grant: &Grant,
    mut info: Value,
    ready: &mut bool,
    recovered: Option<&'static str>,
) -> UplinkResult<package::Package> {
    let s = job.active()?;
    let invalid = || err(409, "orch_node_identity_invalid");
    let workspace = s
        .workspace
        .as_deref()
        .filter(|v| v.len() == 64 && v.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')))
        .ok_or_else(invalid)?;
    let hub = format!("{}/w/{workspace}", client::validate_audience(&s.audience)?);
    let scope = json!([
        s.issuer,
        s.principal,
        hub,
        s.loom_id,
        s.binding_version,
        s.enrollment_generation
    ])
    .to_string();
    let dir = job
        .root
        .join("orch-compute")
        .join(format!("node-{:x}", Sha256::digest(scope)));
    package::private_dir(&dir)?;
    let config = grant
        .herdr
        .as_ref()
        .map(|c| c.snapshot(&job.root, &grant.projects_root, &dir))
        .transpose()?;
    let scratch = dir.join("scratch");
    package::private_dir(&scratch)?;
    let state = dir.join("node.json");
    let (node, code) = match package::read_small(&state)? {
        Some(bytes) => {
            let v: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            if v["hub_url"] != hub {
                return Err(invalid());
            }
            (v["node_id"].clone(), None)
        }
        None => {
            let receipt = pair(job, workspace, &hub)?;
            let code = receipt["pairingCode"]
                .as_str()
                .filter(|v| {
                    v.strip_prefix("orch_loom_").is_some_and(|code| {
                        code.len() == 48 && code.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                })
                .ok_or_else(invalid)?;
            (receipt["nodeId"].clone(), Some(code.to_owned()))
        }
    };
    let expected = local_node(&s);
    let node = node
        .as_str()
        .filter(|n| *n == expected)
        .ok_or_else(invalid)?;
    let mut cmd = command(exe);
    cmd.current_dir(&dir)
        .stdin(Stdio::piped())
        .args([
            "--loom-managed",
            "--hub",
            &hub,
            "--node-id",
            node,
            "--projects-root",
        ])
        .arg(&grant.projects_root)
        .arg("--scratch-dir")
        .arg(scratch)
        .arg("--state-file")
        .arg(state);
    if code.is_some() {
        cmd.args(["--pair-code", "-"]);
    }
    if let Some(path) = config {
        cmd.arg("--herdr-config").arg(path);
    }
    let failed = || err(503, "orch_node_exited");
    let mut child = {
        let _guard = client::UPLINK_LOCK.lock().map_err(|_| super::busy())?;
        job.active()?;
        let mut child = Managed(cmd.spawn().map_err(|_| failed())?);
        if let Some(code) = code {
            writeln!(child.0.stdin.as_mut().ok_or_else(failed)?, "{code}").map_err(|_| failed())?;
        }
        child
    };
    let rx = events(child.0.stdout.take().ok_or_else(failed)?, node.into())?;
    let start = Instant::now();
    let mut candidate = None;
    info["nodeId"] = json!(node);
    loop {
        job.active()?;
        // A fast preflight failure can exit before its last stdout frame has
        // been read. Give the reader one bounded poll, but never authorize or
        // switch using a queued success frame from a dead executor.
        let exited = child.0.try_wait().map_err(|_| failed())?.is_some();
        if *ready && exited {
            return Err(failed());
        }
        if !*ready && start.elapsed() > Duration::from_secs(45) {
            return Err(err(503, "orch_welcome_timeout"));
        }
        if *ready && candidate.is_none() && info["status"] == "connected" {
            if let Some(pkg) = job.upgrade.take()? {
                child
                    .0
                    .stdin
                    .as_mut()
                    .ok_or_else(failed)?
                    .write_all(b"U")
                    .map_err(|_| failed())?;
                candidate = Some(pkg);
            }
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Event::HerdrFailed) if !*ready && grant.herdr.is_some() => {
                return Err(err(409, "orch_herdr_not_ready"));
            }
            Ok(Event::CredentialsFailed) if !*ready => {
                return Err(err(409, "orch_node_credentials_failed"));
            }
            Ok(Event::HerdrFailed | Event::CredentialsFailed) => return Err(failed()),
            _ if exited => return Err(failed()),
            Ok(Event::Connected(can_update, herdr)) => {
                if child.0.try_wait().map_err(|_| failed())?.is_some() {
                    return Err(failed());
                }
                if grant.herdr.is_some() != herdr {
                    return Err(err(409, "orch_herdr_not_ready"));
                }
                if !*ready {
                    job.authorize(grant)?;
                    *ready = true;
                    if recovered.is_some() {
                        job.upgrade.set("restored", recovered)?;
                    } else {
                        job.upgrade.set("current", None)?;
                    }
                }
                info["status"] = json!("connected");
                info["canUpdate"] = json!(can_update);
                info["herdr"] = json!(herdr);
                job.update(info.clone());
            }
            Ok(Event::Drain(idle)) => {
                if let Some(next) = candidate.take() {
                    if idle {
                        return Ok(next);
                    }
                    job.upgrade.set("busy", Some("orch_tasks_active"))?;
                }
            }
            Ok(Event::Disconnected) => {
                if candidate.take().is_some() {
                    job.upgrade.set("failed", Some("orch_drain_disconnected"))?;
                }
                info["status"] = json!("reconnecting");
                job.update(info.clone());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err(failed()),
        }
    }
}
