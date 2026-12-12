//! One short-lived worker per model center; queued pixels and retained results have separate caps.
use super::*;
use loom_gateway::{GatewayImageCapabilities, GatewayImageOperation, GatewayImageRequest};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

const MAX_ACTIVE: usize = 2;
const MAX_RECORDS: usize = 256;
const MAX_RETAINED: usize = 96 * 1024 * 1024;
const RESULT_LIFETIME: Duration = Duration::from_secs(120);
const RECEIPT_LIFETIME: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(Caller, String);

struct Job {
    key: Key,
    access: Access,
    input: wire::Input,
    config_id: String,
}

enum State {
    Queued,
    Running,
    Succeeded(Arc<String>),
    Failed(&'static str),
    Cancelled,
    Expired,
}

impl State {
    fn active(&self) -> bool {
        matches!(self, Self::Running | Self::Queued)
    }

    fn response(&self, id: &str) -> Arc<String> {
        let state = match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded(response) => return response.clone(),
            Self::Failed(_) => "failed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        };
        let mut response = json!({"version":1,"requestId":id,"state":state});
        if let Self::Failed(code) = self {
            response["error"] = json!(code);
        }
        if matches!(self, Self::Cancelled) {
            response["upstreamCancellation"] = json!("notConfirmed");
        }
        Arc::new(response.to_string())
    }
}

struct Record {
    // A control request may finish before the first upload is decoded.
    digest: Option<String>,
    config_id: String,
    state: State,
    deadline: Instant,
    updated: Instant,
}

#[derive(Default)]
struct Queue {
    worker: bool,
    pending: VecDeque<Job>,
    records: HashMap<Key, Record>,
}

impl Queue {
    fn prune(&mut self, now: Instant) {
        self.records.retain(|_, r| {
            if r.state.active() && now >= r.deadline {
                r.state = State::Failed(TIMEOUT.1);
                r.updated = now;
            }
            if !r.state.active() && now.saturating_duration_since(r.updated) >= RESULT_LIFETIME {
                r.state = State::Expired;
            }
            now.saturating_duration_since(r.updated) < RECEIPT_LIFETIME
        });
        self.pending
            .retain(|job| self.records.get(&job.key).is_some_and(|r| r.state.active()));
    }

    fn finish(&mut self, key: &Key, output: Checked<String>) {
        let now = Instant::now();
        self.prune(now);
        let used: usize = self
            .records
            .values()
            .map(|r| match &r.state {
                State::Succeeded(data) => data.len(),
                _ => 0,
            })
            .sum();
        // A cancelled, expired or superseded job must never be revived by a late network reply.
        if let Some(record) = self
            .records
            .get_mut(key)
            .filter(|r| matches!(r.state, State::Running))
        {
            record.updated = now;
            record.state = match output {
                Ok(data) if data.len() <= MAX_RETAINED.saturating_sub(used) => {
                    State::Succeeded(Arc::new(data))
                }
                Ok(_) => State::Failed("image_result_capacity"),
                Err((_, code)) => State::Failed(code),
            };
        }
    }
}

#[derive(Default)]
pub(super) struct Jobs(Mutex<Queue>);

impl Jobs {
    pub fn prune(&self) {
        if let Ok(mut queue) = self.0.lock() {
            queue.prune(Instant::now());
        }
    }

    pub fn revoke(&self) {
        let mut queue = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        queue.pending.clear();
        for record in queue.records.values_mut() {
            record.state = State::Cancelled;
        }
    }

    pub fn submit(
        &self,
        input: wire::Input,
        access: Access,
        config_id: String,
        gateway: &SharedAiGateway,
        devices: &SharedDeviceRegistryStore,
    ) -> Checked<Arc<String>> {
        let key = Key(access.caller.clone(), input.id.clone());
        let mut queue = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let now = Instant::now();
        queue.prune(now);
        if let Some(record) = queue.records.get_mut(&key) {
            if record.config_id != config_id
                || record
                    .digest
                    .as_ref()
                    .is_some_and(|digest| digest != &input.digest)
            {
                return Err((409, "image_request_conflict"));
            }
            // Bind the first late input to its receipt, but never schedule a cancelled task.
            record.digest.get_or_insert(input.digest);
            let response = record.state.response(&key.1);
            drop(queue);
            return Ok(response);
        }
        let active = queue.records.values().filter(|r| r.state.active()).count();
        let retained: usize = queue
            .records
            .values()
            .map(|r| match &r.state {
                State::Succeeded(data) => data.len(),
                _ => 0,
            })
            .sum();
        // Reserve worst-case base64 results before a potentially billable call, not after.
        if active >= MAX_ACTIVE
            || queue.records.len() >= MAX_RECORDS
            || retained + (active + 1) * 44 * 1024 * 1024 > MAX_RETAINED
        {
            return Err(BUSY);
        }
        if !queue.worker {
            let gateway = gateway.clone();
            let devices = devices.clone();
            std::thread::Builder::new()
                .name("loom-ai-images".into())
                .spawn(move || run(gateway, devices))
                .map_err(|_| UNAVAILABLE)?;
            queue.worker = true;
        }
        let response = State::Queued.response(&key.1);
        queue.records.insert(
            key.clone(),
            Record {
                digest: Some(input.digest.clone()),
                config_id: config_id.clone(),
                state: State::Queued,
                deadline: input.deadline,
                updated: now,
            },
        );
        queue.pending.push_back(Job {
            key,
            access,
            input,
            config_id,
        });
        Ok(response)
    }

    pub fn lookup(
        &self,
        caller: Caller,
        id: String,
        config: &str,
        cancel: bool,
    ) -> Checked<Arc<String>> {
        let key = Key(caller, id);
        let mut queue = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let now = Instant::now();
        queue.prune(now);
        // Cancel uses a separate executor. Serialize its tombstone with submit under
        // the same lock and retain it under the same bounded replay policy.
        if cancel && !queue.records.contains_key(&key) {
            if queue.records.len() >= MAX_RECORDS {
                return Err(BUSY);
            }
            queue.records.insert(
                key.clone(),
                Record {
                    digest: None,
                    config_id: config.into(),
                    state: State::Cancelled,
                    deadline: now,
                    updated: now,
                },
            );
        }
        let record = queue
            .records
            .get_mut(&key)
            .ok_or((404, "image_task_unknown"))?;
        if record.config_id != config {
            return Err(CHANGED);
        }
        if cancel && (record.state.active() || matches!(record.state, State::Succeeded(_))) {
            record.state = State::Cancelled;
            record.updated = now;
        }
        let response = record.state.response(&key.1);
        if cancel {
            queue.pending.retain(|j| j.key != key);
        }
        drop(queue);
        Ok(response)
    }
}

fn run(gateway: SharedAiGateway, devices: SharedDeviceRegistryStore) {
    let Some(center) = gateway.model_center() else {
        return;
    };
    let jobs = &center.images.jobs;
    loop {
        let job = {
            let Ok(mut queue) = jobs.0.lock() else { return };
            queue.prune(Instant::now());
            let Some(job) = queue.pending.pop_front() else {
                queue.worker = false;
                return;
            };
            let Some(record) = queue.records.get_mut(&job.key) else {
                continue;
            };
            record.state = State::Running;
            job
        };
        let key = job.key.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute(job, &gateway, center, &devices)
        }))
        .unwrap_or(Err(UNAVAILABLE));
        let Ok(mut queue) = jobs.0.lock() else { return };
        queue.finish(&key, result);
    }
}

pub(super) fn inventory(models: &Value, req: &GatewayImageRequest) -> Checked<()> {
    if !super::super::external::extract_model_ids(models).contains(&req.model) {
        return Err((502, "image_model_missing"));
    }
    // Unknown inventory metadata is not evidence of support. Only explicitly opted-in
    // trials reach here; an explicit upstream restriction can narrow, never expand, a grant.
    if let Some(caps) = GatewayImageCapabilities::from_models(models, &req.model) {
        if !caps.operations.contains(&req.operation)
            || req.references.len() > caps.max_references
            || !req.references.is_empty()
                && !caps.operations.contains(&GatewayImageOperation::Reference)
        {
            return Err((422, "image_operation_unsupported"));
        }
    }
    Ok(())
}

fn execute(
    job: Job,
    gateway: &SharedAiGateway,
    center: &ModelCenter,
    devices: &SharedDeviceRegistryStore,
) -> Checked<String> {
    let Job {
        key,
        access,
        input,
        config_id,
    } = job;
    let wire::Input {
        request,
        deadline,
        reviewed,
        ..
    } = input;
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|t| *t >= Duration::from_millis(1))
            .ok_or(TIMEOUT)
    };
    let check = || {
        remaining()?;
        if center.shutting_down.load(Ordering::Acquire) {
            return Err(UNAVAILABLE);
        }
        let grant = center.images.grant()?;
        let endpoints = Snapshot::read(gateway, center, false)?;
        if grant.id(&endpoints, &center.images.boot) != config_id
            || !grant.allows(&access.caller)
            || grant.reason(&endpoints).is_some()
        {
            return Err(CHANGED);
        }
        access.review(devices, reviewed)?;
        let queue = center.images.jobs.0.lock().map_err(|_| UNAVAILABLE)?;
        if !queue
            .records
            .get(&key)
            .is_some_and(|r| matches!(r.state, State::Running))
        {
            return Err((409, "image_cancelled"));
        }
        Ok((endpoints, grant.channel))
    };
    let (endpoints, channel) = check()?;
    let client = endpoints.client(channel, gateway, center)?;
    let models = client
        .list_models_with_timeout(remaining()?.min(Duration::from_secs(15)))
        .map_err(upstream)?;
    inventory(&models, &request)?;
    check()?;
    let response = client
        .edit_image_guarded(request, remaining()?, || check().is_ok())
        .map_err(upstream)?;
    check()?;
    wire::success(&key.1, response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(deadline: Instant) -> (Jobs, Key) {
        let jobs = Jobs::default();
        let key = Key(Caller::Admin, Uuid::new_v4().to_string());
        jobs.0.lock().unwrap().records.insert(
            key.clone(),
            Record {
                digest: Some("fixture".into()),
                config_id: "one".into(),
                state: State::Running,
                deadline,
                updated: Instant::now(),
            },
        );
        (jobs, key)
    }

    #[test]
    #[ignore = "Measure retained image lookup only, not the network or model"]
    fn measure_retained_image_lookup() {
        let (jobs, key) = running(Instant::now() + Duration::from_secs(60));
        let bytes = 32 * 1024 * 1024;
        jobs.0.lock().unwrap().finish(&key, Ok("a".repeat(bytes)));
        let mut samples = [0; 21];
        for sample in &mut samples {
            let start = Instant::now();
            let body = jobs
                .lookup(Caller::Admin, key.1.clone(), "one", false)
                .unwrap();
            *sample = start.elapsed().as_nanos();
            assert_eq!(std::hint::black_box(&body).len(), bytes);
        }
        samples.sort_unstable();
        println!(
            "retained-lookup bytes={bytes} median_ns={} p95_ns={}",
            samples[10], samples[19]
        );
    }

    #[test]
    fn cancel_does_not_claim_provider_success_or_publish_a_late_result() {
        let (jobs, key) = running(Instant::now() + Duration::from_secs(60));
        let stranger = Caller::Device {
            id: "other".into(),
            binding: "other-key".into(),
        };
        assert_eq!(
            jobs.lookup(stranger.clone(), key.1.clone(), "one", false),
            Err((404, "image_task_unknown"))
        );
        jobs.lookup(stranger, key.1.clone(), "one", true).unwrap();
        assert!(matches!(
            jobs.0.lock().unwrap().records[&key].state,
            State::Running
        ));
        assert_eq!(
            jobs.lookup(Caller::Admin, key.1.clone(), "two", true),
            Err(CHANGED)
        );
        let cancelled = jobs
            .lookup(Caller::Admin, key.1.clone(), "one", true)
            .unwrap();
        let receipt: Value = serde_json::from_str(&cancelled).unwrap();
        assert_eq!(receipt["state"], "cancelled");
        assert_eq!(receipt["upstreamCancellation"], "notConfirmed");
        jobs.0
            .lock()
            .unwrap()
            .finish(&key, Ok("late sensitive result".into()));
        assert_eq!(
            jobs.lookup(Caller::Admin, key.1, "one", false).unwrap(),
            cancelled
        );
    }

    #[test]
    fn early_cancel_receipts_are_scoped_bounded_and_do_not_renew_on_replay() {
        let jobs = Jobs::default();
        let key = Key(Caller::Admin, Uuid::new_v4().to_string());
        let cancel = |id| jobs.lookup(Caller::Admin, id, "one", true);
        let first = cancel(key.1.clone()).unwrap();
        let created = jobs.0.lock().unwrap().records[&key].updated;
        assert_eq!(
            jobs.lookup(Caller::Admin, key.1.clone(), "two", false),
            Err(CHANGED)
        );
        for _ in 1..MAX_RECORDS {
            cancel(Uuid::new_v4().to_string()).unwrap();
        }
        assert_eq!(cancel(Uuid::new_v4().to_string()), Err(BUSY));
        assert_eq!(cancel(key.1.clone()).unwrap(), first);
        let mut queue = jobs.0.lock().unwrap();
        assert_eq!(queue.records[&key].updated, created);
        queue.prune(created + RESULT_LIFETIME);
        assert!(matches!(queue.records[&key].state, State::Expired));
        queue.prune(created + RECEIPT_LIFETIME);
        assert!(!queue.records.contains_key(&key));
    }

    #[test]
    fn timeout_and_retention_release_payload_before_removing_replay_tombstone() {
        let (jobs, key) = running(Instant::now());
        {
            let mut queue = jobs.0.lock().unwrap();
            queue.finish(&key, Ok("late result".into()));
            assert!(matches!(
                queue.records[&key].state,
                State::Failed("image_timeout")
            ));
        }
        let (jobs, key) = running(Instant::now() + Duration::from_secs(60));
        let mut queue = jobs.0.lock().unwrap();
        queue.finish(&key, Ok("on time result".into()));
        assert!(matches!(queue.records[&key].state, State::Succeeded(_)));
        let updated = queue.records[&key].updated;
        queue.prune(updated + RESULT_LIFETIME);
        assert!(matches!(queue.records[&key].state, State::Expired));
        queue.prune(updated + RECEIPT_LIFETIME);
        assert!(!queue.records.contains_key(&key));
    }
}
