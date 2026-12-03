//! Device epoch and receiver generation jointly fence revocation, profile swaps and delayed reports.
use super::model::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
const TTL: u64 = 15_000;
const KEEP: u64 = 300_000;
#[derive(Default)]
pub(crate) struct Store {
    devices: BTreeMap<String, Device>,
}
struct Device {
    epoch: u64,
    gen: String,
    seen: u64,
    until: u64,
    report: Report,
    requests: VecDeque<Record>,
}
struct Record {
    intent: Intent,
    expires: u64,
    result: Option<Outcome>,
}
impl Record {
    fn pending(&self, now: u64) -> bool {
        now < self.expires && self.result.is_none()
    }
    fn status(&self, now: u64) -> Value {
        if let Some(r) = &self.result {
            return json!(r);
        }
        json!({"requestId":self.intent.request_id,"status":if self.pending(now){"pending"}else{"unknown"}})
    }
}
impl Device {
    fn active(&self, now: u64) -> bool {
        now < self.seen.saturating_add(TTL) && now < self.until
    }
    fn view(&self, now: u64) -> Value {
        json!({"protocol":PROTOCOL,"receiverGeneration":self.gen,"active":self.active(now),"revision":self.report.revision,
            "policy":self.report.policy,"registered":self.report.registered,"enabled":self.report.enabled,"suppressed":self.report.suppressed,
            "request":self.requests.back().map(|r|r.status(now))})
    }
}
impl Store {
    pub(crate) fn revoke(&mut self, device: &str) {
        self.devices.remove(device);
    }
    pub(crate) fn view(&self, device: &str, epoch: u64, now: u64) -> Value {
        self.devices
            .get(device)
            .filter(|d| d.epoch == epoch)
            .map_or(Value::Null, |d| d.view(now))
    }
    pub(super) fn report(
        &mut self,
        device: &str,
        epoch: u64,
        until: u64,
        r: Report,
        now: u64,
    ) -> Checked<Value> {
        r.policy.validate()?;
        if r.protocol != PROTOCOL
            || !identifier(&r.receiver_id)
            || r.revision > MAX
            || r.receiver_generation
                .as_deref()
                .is_some_and(|g| !identifier(g))
            || (r.receiver_generation.is_none() && r.result.is_some())
        {
            return Err(INVALID);
        }
        self.devices
            .retain(|_, d| now < d.seen.saturating_add(KEEP));
        let previous = self.devices.get(device);
        if let Some(g) = &r.receiver_generation {
            if !previous.is_some_and(|d| {
                d.epoch == epoch
                    && d.gen == *g
                    && d.report.receiver_id == r.receiver_id
                    && d.active(now)
            }) {
                return Err((409, "shortcut_receiver_changed"));
            }
        } else if let Some(d) = previous.filter(|d| d.epoch == epoch && d.active(now)) {
            if d.report.receiver_id != r.receiver_id {
                return Err((409, "shortcut_receiver_busy"));
            }
        } else {
            if previous.is_none() && self.devices.len() >= 256 {
                return Err((429, "shortcut_capacity"));
            }
            self.devices.insert(
                device.into(),
                Device {
                    epoch,
                    gen: uuid::Uuid::new_v4().to_string(),
                    seen: now,
                    until,
                    report: r.clone(),
                    requests: VecDeque::new(),
                },
            );
        }
        let d = self.devices.get_mut(device).expect("receiver claimed");
        if r.revision < d.report.revision
            || r.revision == d.report.revision && r.policy != d.report.policy
        {
            return Err((409, "shortcut_report_conflict"));
        }
        if let Some(outcome) = &r.result {
            if !identifier(&outcome.code)
                || !identifier(&outcome.request_id)
                || !matches!(outcome.status.as_str(), "applied" | "rejected" | "conflict")
            {
                return Err(INVALID);
            }
            let record = d
                .requests
                .iter_mut()
                .find(|q| q.intent.request_id == outcome.request_id)
                .ok_or((409, "shortcut_request_unknown"))?;
            if record.result.as_ref().is_some_and(|old| old != outcome)
                || if outcome.status == "applied" {
                    outcome.code != "applied"
                        || outcome.applied_revision != Some(record.intent.expected_revision + 1)
                        || outcome.applied_revision.is_some_and(|rev| {
                            rev > r.revision
                                || rev == r.revision && r.policy != record.intent.policy
                        })
                } else {
                    outcome.applied_revision.is_some()
                }
            {
                return Err((409, "shortcut_receipt_conflict"));
            }
            record.result = Some(outcome.clone());
        }
        d.report = r;
        d.seen = now;
        d.until = until;
        let request = d.requests.back().filter(|q| q.pending(now)).map(|q| {
            let mut v = json!(q.intent);
            v["expiresAt"] = json!(q.expires);
            v["validForMs"] = json!(q.expires - now);
            v
        });
        Ok(
            json!({"protocol":PROTOCOL,"deviceId":device,"receiverGeneration":d.gen,"request":request}),
        )
    }
    pub(super) fn submit(
        &mut self,
        device: &str,
        epoch: u64,
        intent: Intent,
        now: u64,
    ) -> Checked<(u16, Value)> {
        intent.policy.validate()?;
        if !identifier(&intent.receiver_generation)
            || !identifier(&intent.request_id)
            || intent.expected_revision >= MAX
        {
            return Err(INVALID);
        }
        let d = self
            .devices
            .get_mut(device)
            .filter(|d| d.epoch == epoch && d.gen == intent.receiver_generation)
            .ok_or((409, "shortcut_receiver_changed"))?;
        if let Some(q) = d
            .requests
            .iter()
            .find(|q| q.intent.request_id == intent.request_id)
        {
            return if q.intent == intent {
                Ok((200, q.status(now)))
            } else {
                Err((409, "shortcut_request_id_conflict"))
            };
        }
        if !d.active(now) {
            return Err((409, "shortcut_receiver_offline"));
        }
        if d.report.revision != intent.expected_revision {
            return Err((409, "shortcut_revision_conflict"));
        }
        if d.requests.back().is_some_and(|q| q.pending(now)) {
            return Err((409, "shortcut_request_in_flight"));
        }
        d.requests.retain(|q| now < q.expires.saturating_add(KEEP));
        if d.requests.len() >= 32 {
            return Err((429, "shortcut_capacity"));
        }
        let q = Record {
            intent,
            expires: now.saturating_add(TTL).min(d.until),
            result: None,
        };
        let status = q.status(now);
        d.requests.push_back(q);
        Ok((202, status))
    }
}
