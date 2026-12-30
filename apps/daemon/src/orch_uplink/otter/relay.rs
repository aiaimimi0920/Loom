use super::{
    batch, client, compute, err, identity, online, state,
    tunnel::{self, Tunnel},
    wire, Grant, Owner, Registry, UplinkResult, BUSY, DENIED, PLATFORM,
};
use crate::ParsedHttpRequest;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

type Key = (PathBuf, String);
static SESSIONS: Mutex<BTreeMap<Key, Session>> = Mutex::new(BTreeMap::new());
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone)]
struct Authority {
    epoch: u64,
    key: String,
    token: String,
    revoked: Arc<AtomicBool>,
    expires: u64,
}
impl Authority {
    fn valid(&self) -> bool {
        !self.revoked.load(Ordering::Acquire) && self.expires > crate::unix_time_millis()
    }
    // Both grants must still be valid. Renewal never supersedes a revocation,
    // a device-key change, a different epoch or an earlier expiry.
    fn accepts(&self, next: &Self) -> bool {
        self.valid()
            && next.valid()
            && self.epoch == next.epoch
            && self.key == next.key
            && (self.token == next.token || next.expires > self.expires)
    }
}

fn authority(
    registry: &Registry,
    req: &ParsedHttpRequest,
    id: &str,
    input: &wire::Poll,
) -> UplinkResult<Authority> {
    let store = registry.lock().map_err(|_| err(503, BUSY))?;
    let deny = || err(403, DENIED);
    if input.loom_id != store.connection_info().loom_id {
        return Err(deny());
    }
    let (_, expires) =
        crate::otter_locale::report_authority(&store, req, id, crate::unix_time_millis())
            .ok_or_else(deny)?;
    let token = crate::sha256_bytes(
        req.authorization_credential("Device")
            .ok_or_else(deny)?
            .as_bytes(),
    );
    let revoked = store.sessions.get(&token).ok_or_else(deny)?.revoked.clone();
    let (epoch, key) = identity(&store, id)?;
    Ok(Authority {
        epoch,
        key,
        token,
        revoked,
        expires,
    })
}

struct Session {
    auth: Authority,
    node: String,
    grant_id: String,
    session: String,
    next: u64,
    last: Instant,
    tunnel: Option<Tunnel>,
    welcomed: bool,
    status: String,
    version: Option<String>,
    code: Option<String>,
    herdr: bool,
}

impl Session {
    fn fresh(&self) -> bool {
        self.auth.valid() && self.last.elapsed() < TIMEOUT
    }
    fn close(&mut self) {
        self.tunnel = None;
        self.welcomed = false;
        self.herdr = false;
    }
    fn step(
        &mut self,
        root: &Path,
        s: &Owner,
        id: &str,
        input: &wire::Poll,
        reply: &mut Value,
    ) -> UplinkResult<()> {
        if input.reset {
            self.close();
        }
        if let Some(frame) = input.frame.as_deref() {
            if let Some(t) = &self.tunnel {
                t.send(frame)?;
            } else {
                self.tunnel = Some(Tunnel::start(root, s, id, frame)?);
            }
        }
        if let Some(t) = &mut self.tunnel {
            if let Some(frame) = t.poll()? {
                self.welcomed = true;
                reply["frame"] = Value::String(frame);
            }
        }
        self.status = match input.status.as_str() {
            "connected" | "restored" | "busy" if !self.welcomed => "connecting".into(),
            _ => input.status.clone(),
        };
        self.code = input.code.clone();
        self.version = input.version.clone();
        self.herdr = self.welcomed && input.herdr;
        Ok(())
    }
}

fn monitor() -> UplinkResult<()> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("loom-otter-leases".into())
        .spawn(|| loop {
            std::thread::sleep(Duration::from_secs(1));
            let Ok(mut slots) = SESSIONS.lock() else {
                return;
            };
            let mut owners = BTreeMap::new();
            slots.retain(|(root, id), slot| {
                let owner = owners
                    .entry(root.clone())
                    .or_insert_with(|| compute::current(root).ok().filter(online));
                slot.fresh()
                    && owner.as_ref().is_some_and(|s| {
                        s.otter_compute
                            .get(id)
                            .is_some_and(|g| g.grant_id == slot.grant_id)
                            && s.shared_device_ids.contains(id)
                            && tunnel::node_id(s, id) == slot.node
                    })
            });
            if slots.is_empty() {
                RUNNING.store(false, Ordering::Release);
                return;
            }
        })
        .map_err(|_| {
            RUNNING.store(false, Ordering::Release);
            err(503, BUSY)
        })?;
    Ok(())
}

pub(super) fn retire(root: &Path, ids: Option<&BTreeSet<String>>) {
    if let Ok(mut slots) = SESSIONS.lock() {
        slots.retain(|(r, id), _| r != root || ids.is_some_and(|v| !v.contains(id)));
    }
}

pub(super) fn describe(root: &Path, id: &str, g: &Grant, row: &mut Value) -> UplinkResult<()> {
    let sessions = SESSIONS.lock().map_err(|_| err(503, BUSY))?;
    if let Some(slot) = sessions
        .get(&(root.into(), id.into()))
        .filter(|p| p.grant_id == g.grant_id && p.fresh())
    {
        row["status"] = json!(slot.status);
        row["code"] = json!(slot.code);
        row["version"] = json!(slot.version);
        row["herdr"] = json!(slot.herdr);
    } else {
        row["status"] = json!("awaiting_consent");
    }
    Ok(())
}

fn bind(root: &Path, owner: &Owner, id: &str, machine: &str) -> UplinkResult<()> {
    let _guard = client::UPLINK_LOCK.lock().map_err(|_| err(503, BUSY))?;
    let mut s = compute::current(root)?;
    let bad = || err(409, "orch_otter_machine_conflict");
    if !compute::matches(&s, owner)
        || s.otter_compute
            .iter()
            .any(|(other, g)| other != id && g.machine.as_deref() == Some(machine))
    {
        return Err(bad());
    }
    let g = s.otter_compute.get_mut(id).ok_or_else(bad)?;
    if g.grant_id != owner.otter_compute[id].grant_id
        || g.machine.as_ref().is_some_and(|m| m != machine)
    {
        return Err(bad());
    }
    g.machine = Some(machine.to_owned());
    state::write_principal_state(root, s)?;
    Ok(())
}

pub(super) fn exchange(
    root: &Path,
    registry: &Registry,
    req: &ParsedHttpRequest,
    id: &str,
    input: wire::Poll,
) -> UplinkResult<Value> {
    let auth = authority(registry, req, id, &input)?;
    let mut reply = input.reply();
    let Ok(s) = compute::current(root) else {
        return Ok(reply);
    };
    let Some(g) = s
        .otter_compute
        .get(id)
        .filter(|_| online(&s) && s.shared_device_ids.contains(id))
    else {
        return Ok(reply);
    };
    if auth.key != g.key || auth.epoch != g.epoch {
        return Err(err(403, DENIED));
    }
    #[cfg(windows)]
    if wire::local_machine(&input.loom_id)? == input.machine {
        return Err(err(409, "orch_otter_machine_conflict"));
    }
    if input
        .grant_id
        .as_ref()
        .is_some_and(|wanted| wanted != &g.grant_id)
    {
        return Ok(reply);
    }
    if let Some(m) = &g.machine {
        if m != &input.machine {
            return Err(err(409, "orch_otter_machine_conflict"));
        }
    } else if input.platform == PLATFORM {
        bind(root, &s, id, &input.machine)?;
    }
    let node = tunnel::node_id(&s, id);
    let mut slots = SESSIONS.lock().map_err(|_| err(503, BUSY))?;
    let key = (root.to_path_buf(), id.to_owned());
    // Re-check after waiting for a bind or retirement; never deliver on a stale generation.
    let current = compute::current(root)?;
    if !auth.valid()
        || !compute::matches(&current, &s)
        || !online(&current)
        || !current.shared_device_ids.contains(id)
    {
        return Ok(reply);
    }
    // An update replaces the batch but not the grant. Never signal revocation or
    // drop a frame just because the owner requested an upgrade during this poll.
    let Some(g) = current.otter_compute.get(id).filter(|now| {
        now.grant_id == g.grant_id
            && now.epoch == auth.epoch
            && now.key == auth.key
            && (input.platform != PLATFORM || now.machine.as_ref() == Some(&input.machine))
    }) else {
        return Ok(reply);
    };
    if input.grant_id.is_none() {
        if slots
            .get(&key)
            .is_some_and(|old| old.fresh() && old.session == input.session)
        {
            return Err(err(409, "orch_otter_replay"));
        }
        monitor()?;
        slots.insert(
            key.clone(),
            Session {
                auth: auth.clone(),
                node: node.clone(),
                grant_id: g.grant_id.clone(),
                session: input.session.clone(),
                next: input.seq,
                last: Instant::now(),
                tunnel: None,
                welcomed: false,
                status: String::new(),
                version: None,
                code: None,
                herdr: false,
            },
        );
    }
    let slot = slots
        .get_mut(&key)
        .filter(|p| {
            p.fresh()
                && p.node == node
                && p.grant_id == g.grant_id
                && p.session == input.session
                && p.auth.accepts(&auth)
                && p.next == input.seq
        })
        .ok_or_else(|| err(409, "orch_otter_session_invalid"))?;
    slot.next += 1;
    slot.auth = auth;
    slot.last = Instant::now();
    if input.platform != PLATFORM {
        slot.status = "unsupported".into();
        slot.close();
        return Ok(reply);
    }
    reply["enabled"] = json!(true);
    reply["nodeId"] = json!(node);
    reply["grantId"] = json!(g.grant_id);
    reply["batch"] = json!(g.batch);
    if let Err(e) = slot.step(root, &current, id, &input, &mut reply) {
        slot.close();
        slot.status = "failed".into();
        slot.code = Some(e.code.to_owned());
        reply["tunnelError"] = json!(e.code);
        return Ok(reply);
    }
    // The in-flight tunnel frame is independent of package availability. A
    // cache read failure must not turn a consumed task frame into a lost reply.
    let offer = batch::offer(root, &current, g).unwrap_or_else(|e| Some(Err(e.code)));
    match offer {
        Some(Ok(pkg)) => {
            if let Some(offset) = input
                .offset
                .filter(|_| input.sha256.as_ref() == Some(&pkg.manifest.sha256))
            {
                match batch::chunk(&pkg, offset) {
                    Ok(chunk) => reply["chunk"] = chunk,
                    Err(e) if e.code == "orch_cache_unavailable" => {
                        batch::invalidate(root, g);
                        slot.status = if slot.welcomed {
                            "updating"
                        } else {
                            "preparing"
                        }
                        .into();
                        return Ok(reply);
                    }
                    Err(e) => return Err(e),
                }
            }
            reply["manifest"] = json!(pkg.manifest);
        }
        Some(Err(code)) => {
            slot.status = if slot.welcomed { "restored" } else { "failed" }.into();
            slot.code = Some(code.into());
            reply["packageError"] = json!(code);
        }
        None => {
            slot.status = if slot.welcomed {
                "updating"
            } else {
                "preparing"
            }
            .into();
        }
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_only_accepts_a_newer_live_session_of_the_same_device_generation() {
        let old = Authority {
            key: "key".into(),
            epoch: 9,
            token: "old".into(),
            expires: crate::unix_time_millis() + 60_000,
            revoked: Arc::new(AtomicBool::new(false)),
        };
        let mut next = Authority {
            token: "new".into(),
            expires: old.expires + 100,
            revoked: Arc::new(AtomicBool::new(false)),
            ..old.clone()
        };
        assert!(old.accepts(&old));
        assert!(old.accepts(&next));
        assert!(!next.accepts(&old));
        next.epoch += 1;
        assert!(!old.accepts(&next));
        next.epoch = old.epoch;
        next.key = "other".into();
        assert!(!old.accepts(&next));
        next.key = old.key.clone();
        old.revoked.store(true, Ordering::Release);
        assert!(!old.accepts(&next));
    }
}
