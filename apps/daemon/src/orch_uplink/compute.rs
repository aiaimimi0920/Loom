//! One executor per daemon, separate from the catalog/control socket. No ambient grant on connect.
mod herdr;
pub(super) mod package;
mod process;
mod source;
#[cfg(test)]
mod tests;
mod upgrade;

use super::{
    client, direct_connect, err, naccount,
    state::{self, PrincipalUplinkState as Owner},
    SharedDeviceRegistryStore, UplinkResult,
};
use crate::asset_library::DownloadEngineState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Grant {
    projects_root: PathBuf,
    manifest: package::Manifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    herdr: Option<herdr::Config>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Enable {
    projects_root: PathBuf,
    herdr_config: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prepare {
    platform: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Empty {}

struct Job {
    root: PathBuf,
    owner: Owner,
    engine: Arc<DownloadEngineState>,
    stopped: AtomicBool,
    done: AtomicBool,
    view: Mutex<Value>,
    upgrade: upgrade::State,
}
static JOB: Mutex<Option<Arc<Job>>> = Mutex::new(None);
fn busy() -> super::UplinkError {
    err(409, "orch_compute_busy")
}
fn inactive() -> super::UplinkError {
    err(409, "orch_compute_inactive")
}
pub(super) fn current(root: &Path) -> UplinkResult<Owner> {
    let session = naccount::current_session(root)
        .map_err(|e| err(e.status, e.code))?
        .ok_or_else(|| err(401, "naccount_signed_out"))?;
    state::read_principal_state(root, &session.issuer, &session.principal)?.ok_or_else(inactive)
}
pub(super) fn matches(s: &Owner, expected: &Owner) -> bool {
    s.can_execute
        && s.halted_reason.is_none()
        && s.issuer == expected.issuer
        && s.principal == expected.principal
        && s.loom_id == expected.loom_id
        && s.workspace == expected.workspace
        && s.audience == expected.audience
        && s.binding_version == expected.binding_version
        && s.enrollment_generation == expected.enrollment_generation
}
pub(super) fn check_restore(prior: Option<&Owner>, expected: &Owner) -> UplinkResult<()> {
    prior
        .filter(|s| matches(s, expected) && has_grants(s))
        .map(|_| ())
        .ok_or_else(inactive)
}

impl Job {
    fn active(&self) -> UplinkResult<Owner> {
        let s = current(&self.root)?;
        if self.stopped.load(Ordering::Acquire) || !matches(&s, &self.owner) {
            return Err(inactive());
        }
        Ok(s)
    }
    fn update(&self, view: Value) {
        if let Ok(mut v) = self.view.lock() {
            *v = view;
        }
    }
    fn authorize(&self, grant: &Grant) -> UplinkResult<()> {
        let _guard = client::UPLINK_LOCK.lock().map_err(|_| busy())?;
        let mut s = self.active()?;
        s.local_compute = Some(grant.clone());
        state::write_principal_state(&self.root, s)?;
        Ok(())
    }
    fn run(
        &self,
        p: &str,
        projects: Option<(PathBuf, Option<herdr::Config>)>,
        saved: Option<&package::Manifest>,
    ) -> UplinkResult<()> {
        self.active()?;
        let active = self.owner.local_compute.as_ref().map(|g| &g.manifest);
        let pkg = package::obtain(&self.root, p, saved, active, self.engine.clone())?;
        let mut info = json!({"status":"prepared","platform":p,"version":pkg.manifest.version,"cacheHit":pkg.hit});
        self.active()?;
        let Some((root, herdr)) = projects else {
            self.update(info);
            return Ok(());
        };
        let projects_root = process::validate(&self.root, &root)?;
        info["status"] = json!("starting");
        self.update(info.clone());
        process::probe(&pkg.path)?;
        for _ in 0..50 {
            self.active()?;
            if direct_connect::is_worker_connected(&self.owner.loom_id) {
                return upgrade::supervise(self, pkg, projects_root, herdr);
            }
            thread::sleep(Duration::from_millis(200));
        }
        Err(err(409, "orch_control_offline"))
    }
}

fn start(
    root: &Path,
    owner: Owner,
    p: String,
    projects: Option<(PathBuf, Option<herdr::Config>)>,
    resume: bool,
) -> UplinkResult<Value> {
    package::check_platform(&p)?;
    if !owner.can_execute || owner.halted_reason.is_some() || owner.workspace.is_none() {
        return Err(inactive());
    }
    let mut slot = JOB.lock().map_err(|_| busy())?;
    if slot
        .as_ref()
        .is_some_and(|j| !j.done.load(Ordering::Acquire))
    {
        return Err(busy());
    }
    let view = json!({"status":"preparing","platform":p});
    let job = Arc::new(Job {
        root: root.into(),
        owner,
        engine: Arc::default(),
        stopped: AtomicBool::new(false),
        done: AtomicBool::new(false),
        view: Mutex::new(view.clone()),
        upgrade: Default::default(),
    });
    let worker = job.clone();
    thread::Builder::new()
        .name("orch-compute".into())
        .spawn(move || {
            let saved = worker
                .owner
                .local_compute
                .as_ref()
                .filter(|_| resume)
                .map(|g| &g.manifest);
            let result = worker.run(&p, projects, saved);
            worker.upgrade.finish();
            if worker.stopped.load(Ordering::Acquire) {
                worker.update(json!({"status":"disabled"}));
            } else if let Err(e) = result {
                worker.update(json!({"status":"failed","code":e.code}));
            }
            worker.done.store(true, Ordering::Release);
        })
        .map_err(|_| busy())?;
    *slot = Some(job);
    Ok(view)
}

pub(super) fn enable(root: &Path, input: Enable) -> UplinkResult<Value> {
    let projects = process::validate(root, &input.projects_root)?;
    let config = input
        .herdr_config
        .map(|path| herdr::Config::approve(root, &projects, path))
        .transpose()?;
    let _guard = client::UPLINK_LOCK.lock().map_err(|_| busy())?;
    start(
        root,
        current(root)?,
        package::platform(),
        Some((projects, config)),
        false,
    )
}
pub(super) fn prepare(root: &Path, input: Prepare) -> UplinkResult<Value> {
    let _guard = client::UPLINK_LOCK.lock().map_err(|_| busy())?;
    start(root, current(root)?, input.platform, None, false)
}
pub(super) fn status(root: &Path) -> UplinkResult<Value> {
    let mut view = current_view(root)?;
    view["localPlatform"] = json!(package::platform());
    view["packageConfigured"] = json!(package::configured());
    Ok(view)
}
fn current_view(root: &Path) -> UplinkResult<Value> {
    let s = current(root)?;
    let slot = JOB.lock().map_err(|_| busy())?;
    if let Some(j) = slot
        .as_ref()
        .filter(|j| j.root == root && matches(&s, &j.owner))
    {
        if j.stopped.load(Ordering::Acquire) {
            return Ok(
                json!({"status":if j.done.load(Ordering::Acquire){"disabled"}else{"stopping"}}),
            );
        }
        let mut view = j.view.lock().map(|v| v.clone()).map_err(|_| busy())?;
        j.upgrade.describe(&mut view)?;
        return Ok(view);
    }
    Ok(json!({"status":if s.local_compute.is_some(){"offline"}else{"disabled"}}))
}
pub(super) fn stop(root: &Path) {
    if let Ok(slot) = JOB.lock() {
        if let Some(j) = slot.as_ref().filter(|j| j.root == root) {
            j.stopped.store(true, Ordering::Release);
            j.engine.control.store(1, Ordering::Release);
        }
    }
}
pub(super) fn disable(root: &Path, _: Empty) -> UplinkResult<Value> {
    let _guard = client::UPLINK_LOCK.lock().map_err(|_| busy())?;
    stop(root);
    let mut s = current(root)?;
    s.local_compute = None;
    state::write_principal_state(root, s)?;
    status(root)
}

pub(super) fn resume_locked(root: &Path, s: &Owner) {
    if let Some(grant) = &s.local_compute {
        if let Err(e) = start(
            root,
            s.clone(),
            package::platform(),
            Some((grant.projects_root.clone(), grant.herdr.clone())),
            true,
        ) {
            eprintln!("loom compute resume: {}", e.code);
        }
    }
}

pub(super) use upgrade::request as update;

fn has_grants(s: &Owner) -> bool {
    s.local_compute.is_some() || !s.otter_compute.is_empty()
}
pub(crate) fn restore(root: &Path, registry: &SharedDeviceRegistryStore) {
    if !state::load_document(root).is_ok_and(|doc| doc.principals.values().any(has_grants)) {
        return;
    }
    let root = root.to_owned();
    let registry = registry.clone();
    thread::spawn(move || {
        let Ok(s) = current(&root) else { return };
        if has_grants(&s) && s.can_execute && s.halted_reason.is_none() {
            if let Err(e) =
                direct_connect::connect(&root, &s.audience, None, false, &registry, Some(&s))
            {
                eprintln!("loom compute restore: {}", e.code);
            }
        }
    });
}
