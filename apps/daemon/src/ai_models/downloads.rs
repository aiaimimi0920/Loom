//! One bounded, cancellable host download at a time; driven by Loom's libaria2 / Range download engine.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::download_catalog::Asset;
pub(super) use super::download_catalog::{runtime_available, CATALOG};
use super::{files, transfer, ModelError};
use crate::asset_library::{
    cleanup_download_engine_dir, native_download_engine_available, start_engine_download,
    DownloadEngineState,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cancellation {
    None,
    Pause,
    Discard,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    id: String,
    file: String,
    runtime: bool,
    download_engine: &'static str,
    received_bytes: u64,
    total_bytes: Option<u64>,
    speed_bytes_per_sec: u64,
    state: &'static str,
    message: Option<&'static str>,
    sha256: Option<String>,
}

struct Job {
    progress: Arc<Mutex<Progress>>,
    engine_state: Arc<DownloadEngineState>,
    signal: watch::Sender<Cancellation>,
    worker: JoinHandle<()>,
}

#[derive(Default)]
struct State {
    latest: Option<Job>,
    closed: bool,
}

#[derive(Default)]
pub(super) struct Downloads(Mutex<State>);

impl Downloads {
    pub fn start(&self, root: &Path, value: Value) -> Result<(), ModelError> {
        let asset = Asset::from_request(value)?;
        let parent = files::checked_dir(
            root,
            if asset.runtime {
                &["runtimes"]
            } else {
                &["models"]
            },
            true,
        )?;
        let part_exists = parent.join(format!("{}.part", asset.file)).is_file();
        if !part_exists {
            return self.start_engine_job(parent, asset);
        }
        self.start_asset(root, asset, transfer::download_client)
    }

    fn start_engine_job(&self, parent: PathBuf, asset: Asset) -> Result<(), ModelError> {
        let mut state = self.0.lock()?;
        if state.closed
            || state
                .latest
                .as_ref()
                .is_some_and(|job| !job.worker.is_finished())
        {
            return Err(ModelError::Unavailable(
                "an AI download is active or Loom is shutting down",
            ));
        }
        let destination = destination_for(&parent, &asset);
        if destination.symlink_metadata().is_ok() {
            return Err(ModelError::Invalid(
                "the download destination already exists",
            ));
        }
        let engine_label = if native_download_engine_available() {
            "libaria2"
        } else {
            "loom-engine"
        };
        let engine_state = Arc::new(DownloadEngineState::default());
        if let Some(size) = asset.size {
            engine_state.total.store(size, Ordering::Release);
        }
        let progress = Arc::new(Mutex::new(Progress {
            id: uuid::Uuid::new_v4().simple().to_string(),
            file: asset.file.clone(),
            runtime: asset.runtime,
            download_engine: engine_label,
            received_bytes: 0,
            total_bytes: asset.size,
            speed_bytes_per_sec: 0,
            state: "downloading",
            message: None,
            sha256: None,
        }));
        let (signal, receiver) = watch::channel(Cancellation::None);
        let shared_progress = Arc::clone(&progress);
        let shared_engine = Arc::clone(&engine_state);
        let worker = std::thread::Builder::new()
            .name("loom-ai-engine-download".into())
            .spawn(move || {
                let result = run_engine(
                    parent,
                    destination,
                    asset,
                    receiver,
                    &shared_progress,
                    shared_engine,
                );
                settle_progress(&shared_progress, result);
            })?;
        state.latest = Some(Job {
            progress,
            engine_state,
            signal,
            worker,
        });
        Ok(())
    }

    fn start_asset(
        &self,
        root: &Path,
        asset: Asset,
        make_client: impl FnOnce(&Asset) -> Result<reqwest::Client, transfer::Failure> + Send + 'static,
    ) -> Result<(), ModelError> {
        let mut state = self.0.lock()?;
        if state.closed
            || state
                .latest
                .as_ref()
                .is_some_and(|job| !job.worker.is_finished())
        {
            return Err(ModelError::Unavailable(
                "an AI download is active or Loom is shutting down",
            ));
        }
        let parent = files::checked_dir(
            root,
            if asset.runtime {
                &["runtimes"]
            } else {
                &["models"]
            },
            true,
        )?;
        let destination = destination_for(&parent, &asset);
        if destination.symlink_metadata().is_ok() {
            return Err(ModelError::Invalid(
                "the download destination already exists",
            ));
        }
        let engine_state = Arc::new(DownloadEngineState::default());
        if let Some(size) = asset.size {
            engine_state.total.store(size, Ordering::Release);
        }
        let progress = Arc::new(Mutex::new(Progress {
            id: uuid::Uuid::new_v4().simple().to_string(),
            file: asset.file.clone(),
            runtime: asset.runtime,
            download_engine: "loom-engine",
            received_bytes: 0,
            total_bytes: asset.size,
            speed_bytes_per_sec: 0,
            state: "downloading",
            message: None,
            sha256: None,
        }));
        let (signal, receiver) = watch::channel(Cancellation::None);
        let shared_progress = Arc::clone(&progress);
        let shared_engine = Arc::clone(&engine_state);
        let worker = std::thread::Builder::new()
            .name("loom-ai-download".into())
            .spawn(move || {
                let result = run_part(
                    parent,
                    destination,
                    asset,
                    receiver,
                    &shared_progress,
                    &shared_engine,
                    make_client,
                );
                settle_progress(&shared_progress, result);
            })?;
        state.latest = Some(Job {
            progress,
            engine_state,
            signal,
            worker,
        });
        Ok(())
    }

    pub fn status(&self) -> Result<Value, ModelError> {
        let state = self.0.lock()?;
        let Some(job) = &state.latest else {
            return Ok(Value::Null);
        };
        let mut snapshot = job.progress.lock()?.clone();
        let completed = job.engine_state.completed.load(Ordering::Acquire);
        if completed > snapshot.received_bytes {
            snapshot.received_bytes = completed;
        }
        let total = job.engine_state.total.load(Ordering::Acquire);
        if total > 0 {
            snapshot.total_bytes = Some(total);
        }
        snapshot.speed_bytes_per_sec = if snapshot.state == "downloading" {
            job.engine_state.speed.load(Ordering::Acquire)
        } else {
            0
        };
        Ok(json!(snapshot))
    }

    pub fn pause(&self, id: &str, paused: bool) -> Result<(), ModelError> {
        let state = self.0.lock()?;
        let Some(job) = state.latest.as_ref() else {
            return Err(ModelError::Invalid("unknown AI download"));
        };
        let mut progress = job.progress.lock()?;
        if progress.id != id || !matches!(progress.state, "downloading" | "paused") {
            return Err(ModelError::Invalid("AI download cannot change pause state"));
        }
        job.engine_state
            .control
            .store(if paused { 2 } else { 0 }, Ordering::Release);
        progress.state = if paused { "paused" } else { "downloading" };
        if paused {
            progress.speed_bytes_per_sec = 0;
        }
        Ok(())
    }

    pub fn cancel(&self, id: &str, discard: bool) -> Result<(), ModelError> {
        let state = self.0.lock()?;
        let Some(job) = state.latest.as_ref() else {
            return Err(ModelError::Invalid("unknown AI download"));
        };
        let mut progress = job.progress.lock()?;
        if progress.id != id || !matches!(progress.state, "downloading" | "paused" | "verifying") {
            return Err(ModelError::Invalid("AI download is not cancellable"));
        }
        job.engine_state.control.store(1, Ordering::Release);
        job.signal.send_replace(if discard {
            Cancellation::Discard
        } else {
            Cancellation::Pause
        });
        progress.state = "cancelling";
        progress.speed_bytes_per_sec = 0;
        Ok(())
    }

    pub fn shutdown(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.closed = true;
            if let Some(job) = state.latest.take() {
                job.engine_state.control.store(1, Ordering::Release);
                if *job.signal.borrow() != Cancellation::Discard {
                    job.signal.send_replace(Cancellation::Pause);
                }
                let _ = job.worker.join();
            }
        }
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn destination_for(parent: &Path, asset: &Asset) -> PathBuf {
    parent.join(if asset.runtime {
        "llama-server"
    } else {
        &asset.file
    })
}

fn settle_progress(progress: &Mutex<Progress>, result: Result<String, transfer::Failure>) {
    if let Ok(mut progress) = progress.lock() {
        progress.speed_bytes_per_sec = 0;
        match result {
            Ok(hash) => {
                progress.state = "completed";
                progress.sha256 = Some(hash);
            }
            Err(transfer::Failure::Cancelled) => progress.state = "cancelled",
            Err(error) => {
                progress.state = "failed";
                progress.message = Some(error.message());
            }
        }
    }
}

fn run_engine(
    parent: PathBuf,
    destination: PathBuf,
    asset: Asset,
    signal: watch::Receiver<Cancellation>,
    progress: &Mutex<Progress>,
    engine_state: Arc<DownloadEngineState>,
) -> Result<String, transfer::Failure> {
    let client = transfer::blocking_download_client(&asset)?;
    let engine_dir = parent.join(format!("libaria2-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&engine_dir)?;
    let timeout = Duration::from_secs(4 * 3600);
    let (_relay, task, actual_engine) = match start_engine_download(
        client,
        asset.url.to_string(),
        engine_dir.clone(),
        asset.size.unwrap_or(0),
        timeout,
        Arc::clone(&engine_state),
    ) {
        Ok(started) => started,
        Err(msg) => {
            cleanup_download_engine_dir(&engine_dir);
            return Err(transfer::Failure::Invalid(msg));
        }
    };
    if let Ok(mut view) = progress.lock() {
        view.download_engine = actual_engine;
    }
    let wait_res = task.wait_timeout(timeout + Duration::from_secs(60));
    if wait_res.is_err() {
        cleanup_download_engine_dir(&engine_dir);
        if engine_state.control.load(Ordering::Acquire) == 1
            || *signal.borrow() != Cancellation::None
        {
            return Err(transfer::Failure::Cancelled);
        }
        return Err(transfer::Failure::Network);
    }
    let payload_path = engine_dir.join("payload.zip");
    let outcome = (|| {
        {
            let mut view = progress.lock().map_err(|_| transfer::Failure::Io)?;
            transfer::check_cancel(&signal)?;
            view.received_bytes = engine_state.completed.load(Ordering::Acquire);
            view.state = "verifying";
        }
        let digest = transfer::verify_downloaded_file(&payload_path, &asset, &signal)?;
        publish_verified_payload(
            &parent,
            &destination,
            &payload_path,
            &asset,
            progress,
            &signal,
        )?;
        Ok(digest)
    })();
    cleanup_download_engine_dir(&engine_dir);
    outcome
}

fn run_part(
    parent: PathBuf,
    destination: PathBuf,
    asset: Asset,
    mut signal: watch::Receiver<Cancellation>,
    progress: &Mutex<Progress>,
    engine_state: &DownloadEngineState,
    make_client: impl FnOnce(&Asset) -> Result<reqwest::Client, transfer::Failure>,
) -> Result<String, transfer::Failure> {
    let part = parent.join(format!("{}.part", asset.file));
    let metadata = parent.join(format!("{}.part.json", asset.file));
    let result = (|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let transfer = runtime.block_on(async {
            let client = make_client(&asset)?;
            transfer::download_from(
                &client,
                &asset,
                &part,
                &metadata,
                &mut signal,
                engine_state,
                |bytes, total| {
                    if let Ok(mut view) = progress.lock() {
                        view.received_bytes = bytes;
                        view.total_bytes = total;
                    }
                },
            )
            .await
        })?;
        {
            let mut view = progress.lock().map_err(|_| transfer::Failure::Io)?;
            transfer::check_cancel(&signal)?;
            view.state = "verifying";
        }
        let digest = transfer::verify(&part, &asset, &signal, transfer)?;
        publish_verified_payload(&parent, &destination, &part, &asset, progress, &signal)?;
        Ok(digest)
    })();
    if result.is_ok()
        || matches!(result, Err(transfer::Failure::Invalid(_)))
        || *signal.borrow() == Cancellation::Discard
    {
        let cleanup = remove_if_present(&part).and(remove_if_present(&metadata));
        if result.is_ok() {
            if cleanup.is_err() {
                eprintln!("loom AI download installed, but partial data cleanup failed");
            }
        } else {
            cleanup?;
        }
    }
    result
}

fn publish_verified_payload(
    parent: &Path,
    destination: &Path,
    verified_file: &Path,
    asset: &Asset,
    progress: &Mutex<Progress>,
    signal: &watch::Receiver<Cancellation>,
) -> Result<(), transfer::Failure> {
    if asset.runtime {
        let staging = parent.join(format!(".llama-stage-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&staging)?;
        let install = (|| {
            let file = files::plain_file(verified_file).map_err(|_| transfer::Failure::Io)?;
            loom_security::archive::extract_application_zip_file(&file, &staging)
                .map_err(|_| transfer::Failure::Invalid("invalid official runtime archive"))?;
            files::plain_file(&staging.join(super::process::RUNTIME_EXE)).map_err(|_| {
                transfer::Failure::Invalid("official archive does not contain llama-server")
            })?;
            begin_install(progress, signal)?;
            fs::rename(&staging, destination)?;
            Ok::<_, transfer::Failure>(())
        })();
        if install.is_err() {
            let resolved = staging.canonicalize()?;
            if resolved == staging
                && resolved.parent() == Some(parent)
                && !loom_security::metadata_has_link_semantics(&staging.symlink_metadata()?)
            {
                fs::remove_dir_all(&resolved)?;
            }
        }
        install
    } else {
        // Atomically publish without replacing a model the operator has just copied in.
        begin_install(progress, signal)?;
        fs::hard_link(verified_file, destination)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;

fn begin_install(
    progress: &Mutex<Progress>,
    signal: &watch::Receiver<Cancellation>,
) -> Result<(), transfer::Failure> {
    let mut progress = progress.lock().map_err(|_| transfer::Failure::Io)?;
    transfer::check_cancel(signal)?;
    progress.state = "installing";
    Ok(())
}

pub(super) fn remove_if_present(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
