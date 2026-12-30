//! Private pipe frames terminate at Loom. A managed node has one execution
//! slot; only its current, approved build may stream one ordered output.
use super::transfer::{task_id, Transfer, BUNDLE, SINGLE};
use super::{
    client, enqueue, err, frames, thread, Arc, JoinHandle, Pairing, Stop, SyncSender, UplinkResult,
    Value,
};
use reqwest::blocking::Client;
use serde_json::json;
use std::io::Read;

struct Pending {
    task: String,
    idx: u64,
    worker: JoinHandle<bool>,
    current: bool,
}

fn confirmed(http: Client, url: String, body: String) -> bool {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Receipt {
        ok: bool,
    }
    let Ok(response) = http
        .post(url)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
    else {
        return false;
    };
    let mut bytes = Vec::new();
    response.status().as_u16() == 200
        && response.take(1025).read_to_end(&mut bytes).is_ok()
        && bytes.len() <= 1024
        && bytes.trim_ascii_start().starts_with(b"{")
        && serde_json::from_slice::<Receipt>(&bytes).is_ok_and(|r| r.ok)
}

pub(super) struct Outputs<'a> {
    target: &'a Pairing,
    token: &'a str,
    stop: &'a Arc<Stop>,
    single: bool,
    bundle: bool,
    active: Option<Transfer>,
    pending: Option<Pending>,
    http: Option<Client>,
}

impl<'a> Outputs<'a> {
    pub(super) fn new(
        target: &'a Pairing,
        token: &'a str,
        tags: &Value,
        stop: &'a Arc<Stop>,
    ) -> Self {
        let has = |s: &str| tags.as_array().is_some_and(|a| a.iter().any(|v| v == s));
        Self {
            target,
            token,
            stop,
            single: has(SINGLE),
            bundle: has(BUNDLE),
            active: None,
            pending: None,
            http: None,
        }
    }

    pub(super) fn observe(&mut self, frame: &Value) {
        let kind = frame["type"].as_str();
        if kind == Some("dispatch_task") {
            let task = &frame["task"];
            if self
                .active
                .as_ref()
                .is_some_and(|a| task["task_id"] == a.task && task["created_at_ms"] == a.created)
            {
                return; // A duplicate delivery cannot reset the part sequence.
            }
            self.active = Transfer::authorized(task, self.single, self.bundle);
        } else if (matches!(kind, Some("cancel_task" | "interrupt_task"))
            || (kind == Some("task_state_update") && frame["state"] != "running"))
            && self
                .active
                .as_ref()
                .is_some_and(|a| frame["task_id"] == a.task)
        {
            self.active = None;
        } else {
            return;
        }
        if let Some(pending) = &mut self.pending {
            pending.current = false;
        }
    }

    fn ack(
        &self,
        incoming: &SyncSender<String>,
        task: &str,
        idx: u64,
        ok: bool,
    ) -> UplinkResult<()> {
        self.stop.check()?;
        let ack = json!({"type":"otter_output_ack","task":task,"idx":idx,"ok":ok});
        enqueue(incoming, frames::safe_reply(&ack, self.token)?)
    }

    pub(super) fn submit(
        &mut self,
        mut frame: Value,
        incoming: &SyncSender<String>,
    ) -> UplinkResult<()> {
        let malformed = || err(400, "orch_otter_frame_invalid");
        let task = task_id(&frame["task"]).ok_or_else(malformed)?.to_owned();
        let idx = frame["idx"].as_u64().ok_or_else(malformed)?;
        if let Some(p) = &mut self.pending {
            if p.task == task && p.idx == idx {
                // Ambiguous re-submission: never issue another POST, or send
                // success for a payload the second frame may have replaced.
                if let Some(a) = self.active.as_mut().filter(|_| p.current) {
                    a.failed = true;
                }
                p.current = false;
                return Ok(());
            }
            return self.ack(incoming, &task, idx, false);
        }
        if self
            .active
            .as_mut()
            .and_then(|a| a.accept(&frame, &self.target.node, idx))
            .is_none()
        {
            return self.ack(incoming, &task, idx, false);
        }
        frame.as_object_mut().ok_or_else(malformed)?.remove("type");
        frame["action"] = json!("part");
        frame["token"] = json!(self.token);
        if let Some(worker) = self.post(frame.to_string()) {
            self.pending = Some(Pending {
                task,
                idx,
                worker,
                current: true,
            });
            return Ok(());
        }
        if let Some(a) = &mut self.active {
            a.failed = true;
        }
        self.ack(incoming, &task, idx, false)
    }

    // One outstanding POST, no retries. Keep the WS responsive to cancellation
    // and let Drop interrupt its socket without ever joining a blocked POST.
    fn post(&mut self, body: String) -> Option<JoinHandle<bool>> {
        if self.http.is_none() {
            self.http = Some(
                client::orch_http_client(&self.target.origin)
                    .ok()?
                    .into_http(),
            );
        }
        let http = self.http.clone()?;
        let url = format!("{}/v1/loom-outputs", self.target.hub);
        let stop = Arc::clone(self.stop);
        thread::Builder::new()
            .name("orch-otter-part".into())
            .spawn(move || stop.check().is_ok() && confirmed(http, url, body))
            .ok()
    }

    pub(super) fn poll(&mut self, incoming: &SyncSender<String>) -> UplinkResult<()> {
        let Some(p) = self.pending.take_if(|p| p.worker.is_finished()) else {
            return Ok(());
        };
        let ok = p.worker.join().unwrap_or(false) && p.current;
        if let Some(a) = self.active.as_mut().filter(|_| p.current && !ok) {
            a.failed = true;
        }
        self.ack(incoming, &p.task, p.idx, ok)
    }
}
