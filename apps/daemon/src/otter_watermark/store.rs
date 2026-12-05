//! Ephemeral reports and one-shot requests, scoped by registry ID and session epoch.
use super::model::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
pub(crate) struct Store(BTreeMap<String, Receiver>);

struct Receiver {
    id: String,
    epoch: u64,
    generation: String,
    seen: u64,
    until: u64,
    snapshot: Option<Snapshot>,
    requests: VecDeque<Request>,
}

struct Request {
    intent: Intent,
    expires: u64,
    result: Option<Outcome>,
}

impl Request {
    fn pending(&self, now: u64) -> bool {
        self.result.is_none() && now < self.expires
    }

    fn receipt(&self, now: u64) -> Value {
        match &self.result {
            Some(result) => json!(result),
            None => json!({
                "requestId": self.intent.request_id,
                "status": if self.pending(now) { "pending" } else { "unknown" }
            }),
        }
    }

    fn deliver(&self, now: u64) -> Value {
        let mut value = json!(self.intent);
        value["validForMs"] = json!(self.expires - now);
        value
    }
}

impl Receiver {
    fn active(&self, now: u64) -> bool {
        now < self.seen.saturating_add(TTL) && now < self.until
    }

    fn settle(&mut self, snapshot: Option<&Snapshot>, result: Outcome, now: u64) -> Checked<bool> {
        let request = self
            .requests
            .iter_mut()
            .find(|r| r.intent.request_id == result.request_id)
            .ok_or((409, "watermark_request_unknown"))?;
        if let Some(old) = &request.result {
            return if old == &result {
                Ok(false)
            } else {
                Err((409, "watermark_receipt_conflict"))
            };
        }
        if !request.pending(now) {
            return Err((409, "watermark_request_expired"));
        }
        if result.status == Status::Applied
            && !snapshot.is_some_and(|s| {
                s.mark == request.intent.mark && s.revision != request.intent.expected_revision
            })
        {
            return Err((409, "watermark_receipt_conflict"));
        }
        request.result = Some(result);
        Ok(true)
    }
}

impl Store {
    pub(crate) fn revoke(&mut self, device: &str) {
        self.0.remove(device);
    }

    pub(super) fn report(
        &mut self,
        device: &str,
        epoch: u64,
        until: u64,
        report: Report,
        now: u64,
    ) -> Checked<Value> {
        if !report.valid() {
            return Err(INVALID);
        }
        self.0.retain(|_, r| now < r.seen.saturating_add(KEEP));
        let active = self
            .0
            .get(device)
            .filter(|r| r.epoch == epoch && r.active(now));
        if let Some(generation) = &report.receiver_generation {
            if !active.is_some_and(|r| &r.generation == generation && r.id == report.receiver_id) {
                return Err((409, "watermark_receiver_changed"));
            }
        } else if let Some(r) = active {
            if r.id != report.receiver_id {
                return Err((409, "watermark_receiver_busy"));
            }
        } else {
            if !self.0.contains_key(device) && self.0.len() >= 256 {
                return Err((429, "watermark_capacity"));
            }
            self.0.insert(
                device.into(),
                Receiver {
                    id: report.receiver_id,
                    epoch,
                    generation: uuid::Uuid::new_v4().to_string(),
                    seen: now,
                    until,
                    snapshot: None,
                    requests: VecDeque::new(),
                },
            );
        }
        let r = self.0.get_mut(device).expect("receiver registered");
        let fresh = match report.result {
            Some(result) => r.settle(report.snapshot.as_ref(), result, now)?,
            None => true,
        };
        if fresh {
            r.snapshot = report.snapshot;
        }
        r.seen = now;
        r.until = until;
        let request = r
            .requests
            .back()
            .filter(|q| report.receiver_generation.is_some() && q.pending(now) && now < until)
            .map(|q| q.deliver(now));
        Ok(json!({
            "protocol": PROTOCOL, "deviceId": device, "receiverGeneration": r.generation,
            "request": request
        }))
    }

    pub(super) fn view(&self, device: &str, epoch: u64, online: bool, now: u64) -> Value {
        let r = self.0.get(device).filter(|r| r.epoch == epoch);
        let state = match r {
            Some(r) if r.active(now) => {
                if r.snapshot.is_some() {
                    "ready"
                } else {
                    "unavailable"
                }
            }
            Some(_) => "offline",
            None if online => "unsupported",
            None => "offline",
        };
        let active = r.filter(|r| r.active(now));
        json!({
            "protocol": PROTOCOL,
            "deviceId": device,
            "state": state,
            "receiverGeneration": active.map(|r| &r.generation),
            "snapshot": active.and_then(|r| r.snapshot.as_ref()),
            "receipts": active.map(|r| r.requests.iter().map(|q| q.receipt(now)).collect::<Vec<_>>()).unwrap_or_default()
        })
    }

    pub(super) fn submit(
        &mut self,
        device: &str,
        epoch: u64,
        intent: Intent,
        now: u64,
    ) -> Checked<(u16, Value)> {
        if !intent.valid() {
            return Err(INVALID);
        }
        let r = self
            .0
            .get_mut(device)
            .filter(|r| r.epoch == epoch && r.active(now))
            .ok_or((409, "watermark_receiver_offline"))?;
        if r.generation != intent.receiver_generation {
            return Err((409, "watermark_receiver_changed"));
        }
        if let Some(q) = r
            .requests
            .iter()
            .find(|q| q.intent.request_id == intent.request_id)
        {
            return if q.intent == intent {
                Ok((200, q.receipt(now)))
            } else {
                Err((409, "watermark_request_id_conflict"))
            };
        }
        let snapshot = r
            .snapshot
            .as_ref()
            .ok_or((409, "watermark_profile_unavailable"))?;
        if snapshot.revision != intent.expected_revision {
            return Err((409, "watermark_revision_conflict"));
        }
        if snapshot.mark == intent.mark {
            return Err((409, "watermark_no_change"));
        }
        if r.requests.back().is_some_and(|q| q.pending(now)) {
            return Err((409, "watermark_request_in_flight"));
        }
        r.requests.retain(|q| now < q.expires.saturating_add(KEEP));
        if r.requests.len() >= 32 {
            return Err((429, "watermark_capacity"));
        }
        let q = Request {
            intent,
            expires: now.saturating_add(TTL).min(r.until),
            result: None,
        };
        let view = q.receipt(now);
        r.requests.push_back(q);
        Ok((202, view))
    }
}
