//! Stage off the supervision loop. The old process remains the only writer until
//! the Hub fences new dispatches and the node confirms it owns no work.
use super::*;
use package::Package;

#[derive(Default)]
pub(super) struct State(Mutex<Progress>, Mutex<Staging>);

#[derive(Default)]
struct Staging {
    closed: bool,
    handle: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Progress {
    phase: &'static str,
    error: Option<&'static str>,
    candidate: Option<Package>,
}

impl State {
    // Don't release the single cache writer slot while staging is in flight.
    pub(super) fn finish(&self) {
        let mut slot = self.1.lock().unwrap_or_else(|e| e.into_inner());
        slot.closed = true;
        if let Some(handle) = slot.handle.take() {
            if handle.join().is_err() {
                eprintln!("orch upgrade worker panicked");
            }
        }
    }
    pub(super) fn describe(&self, view: &mut Value) -> UplinkResult<()> {
        let u = self.0.lock().map_err(|_| busy())?;
        if !u.phase.is_empty() {
            view["updateStatus"] = json!(u.phase);
        }
        if let Some(code) = u.error {
            view["updateError"] = json!(code);
        }
        Ok(())
    }
    pub(super) fn set(&self, phase: &'static str, error: Option<&'static str>) -> UplinkResult<()> {
        *self.0.lock().map_err(|_| busy())? = Progress {
            phase,
            error,
            candidate: None,
        };
        Ok(())
    }
    pub(super) fn take(&self) -> UplinkResult<Option<Package>> {
        let mut u = self.0.lock().map_err(|_| busy())?;
        let next = u.candidate.take();
        if next.is_some() {
            u.phase = "draining";
        }
        Ok(next)
    }
}

pub(in crate::orch_uplink) fn request(root: &Path, _: Empty) -> UplinkResult<Value> {
    let job = JOB
        .lock()
        .map_err(|_| busy())?
        .clone()
        .filter(|j| j.root == root && !j.done.load(Ordering::Acquire))
        .ok_or_else(inactive)?;
    let mut slot = job.upgrade.1.lock().map_err(|_| busy())?;
    if slot.closed {
        return Err(inactive());
    }
    let grant = job.active()?.local_compute.ok_or_else(inactive)?;
    {
        let mut state = job.upgrade.0.lock().map_err(|_| busy())?;
        if matches!(
            state.phase,
            "checking" | "draining" | "switching" | "recovering"
        ) {
            return Err(busy());
        }
        let view = job.view.lock().map_err(|_| busy())?;
        if view["status"] != "connected"
            || view["canUpdate"] != true
            || view["version"] != grant.manifest.version
        {
            return Err(inactive());
        }
        *state = Progress {
            phase: "checking",
            ..Default::default()
        };
    }
    let worker = job.clone();
    match thread::Builder::new()
        .name("orch-upgrade".into())
        .spawn(move || {
            let result = stage(&worker, &grant);
            if let Err(e) = result {
                let _ = worker.upgrade.set("failed", Some(e.code));
            }
        }) {
        Ok(handle) => slot.handle = Some(handle),
        Err(_) => {
            job.upgrade.set("failed", Some("orch_compute_busy"))?;
            return Err(busy());
        }
    }
    Ok(json!({"status":"checking"}))
}

fn stage(job: &Job, grant: &Grant) -> UplinkResult<()> {
    let pkg = package::obtain(
        &job.root,
        &package::platform(),
        None,
        Some(&grant.manifest),
        job.engine.clone(),
    )?;
    job.active()?;
    if pkg.manifest.version == grant.manifest.version {
        return job.upgrade.set("current", None);
    }
    process::probe(&pkg.path)?;
    job.active()?;
    job.upgrade.0.lock().map_err(|_| busy())?.candidate = Some(pkg);
    Ok(())
}

pub(super) fn supervise(
    job: &Job,
    mut package: Package,
    projects_root: PathBuf,
    herdr: Option<herdr::Config>,
) -> UplinkResult<()> {
    let mut fallback = None;
    let mut recovered = None;
    loop {
        job.active()?;
        let grant = Grant {
            projects_root: projects_root.clone(),
            manifest: package.manifest.clone(),
            herdr: herdr.clone(),
        };
        let info = json!({"status":"starting","version":grant.manifest.version,"platform":grant.manifest.platform,"cacheHit":package.hit});
        job.update(info.clone());
        let mut ready = false;
        let outcome = (|| {
            process::validate(&job.root, &projects_root)?;
            package.manifest.verify_file(&package.path)?;
            process::run(job, &package.path, &grant, info, &mut ready, recovered)
        })();
        match outcome {
            Ok(next) => {
                fallback = Some(grant.manifest);
                recovered = None;
                package = next;
                job.upgrade.set("switching", None)?;
            }
            Err(e) if !ready && fallback.is_some() => {
                job.active()?;
                recovered = Some(e.code);
                job.upgrade.set("recovering", recovered)?;
                package = package::obtain(
                    &job.root,
                    &package::platform(),
                    fallback.take().as_ref(),
                    None,
                    job.engine.clone(),
                )?;
                process::probe(&package.path)?;
            }
            Err(e) => return Err(e),
        }
    }
}
