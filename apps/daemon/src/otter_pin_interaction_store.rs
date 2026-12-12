//! Bounded, per-device receiver state. Session epoch and receiver generation fence every intent.
use super::*;
use std::collections::BTreeMap;

const HEARTBEAT: u64 = 15_000;
const RETAIN: u64 = 300_000;
const CAPACITY: usize = 256;

#[derive(Default)]
pub(crate) struct Store(BTreeMap<String, Device>);

struct Device {
    epoch: u64,
    receiver: String,
    generation: String,
    seen: u64,
    until: u64,
    revision: u64,
    policy: Policy,
    supported: Vec<Action>,
    pending: Option<Request>,
    receipt: Option<Receipt>,
}
impl Device {
    fn online(&self, now: u64) -> bool {
        now < self.until && now < self.seen.saturating_add(HEARTBEAT)
    }
    fn expire(&mut self, now: u64) {
        let pending = self.pending.take_if(|p| now >= p.expires_at);
        if let Some(p) = pending {
            self.receipt = Some(Self::expiration(&p));
        }
    }
    fn expiration(p: &Request) -> Receipt {
        Receipt {
            request_id: p.request_id.clone(),
            status: "expired".into(),
            code: "request_expired".into(),
            applied_revision: None,
        }
    }
    fn view(&mut self, now: u64) -> Value {
        self.expire(now);
        json!({"online":self.online(now),"receiverGeneration":self.generation,"revision":self.revision,
            "policy":self.policy,"supportedDoubleClickActions":self.supported,
            "pendingRequestId":self.pending.as_ref().map(|p| &p.request_id),"lastReceipt":self.receipt})
    }
    fn settle(&mut self, r: &Report) -> Checked<()> {
        let Some(receipt) = &r.result else {
            return Ok(());
        };
        let conflict = (409, "pin_interaction_receipt_conflict");
        if let Some(old) = self
            .receipt
            .as_ref()
            .filter(|old| old.request_id == receipt.request_id)
        {
            // An acknowledgement fetch can be lost. A late receipt cannot reopen an expired intent.
            return if old == receipt || old.status == "expired" {
                Ok(())
            } else {
                Err(conflict)
            };
        }
        let pending = self
            .pending
            .as_ref()
            .filter(|p| p.request_id == receipt.request_id)
            .ok_or(conflict)?;
        if receipt.status == "applied" {
            if receipt.code != "ok"
                || receipt.applied_revision != Some(r.revision)
                || r.revision != pending.expected_revision + 1
                || r.policy != pending.policy
            {
                return Err(conflict);
            }
        } else if !matches!(receipt.status.as_str(), "rejected" | "conflict")
            || receipt.applied_revision.is_some()
        {
            return Err(conflict);
        }
        self.pending = None;
        self.receipt = Some(receipt.clone());
        Ok(())
    }
}
impl Store {
    pub(crate) fn image_review_required(&self, id: &str, epoch: u64, now: u64) -> Option<bool> {
        let d = self
            .0
            .get(id)
            .filter(|d| d.epoch == epoch && d.online(now))?;
        Some(
            d.policy.force_redaction
                || d.pending
                    .as_ref()
                    .is_some_and(|p| p.expires_at > now && p.policy.force_redaction),
        )
    }

    pub(super) fn matches_generation(&self, id: &str, epoch: u64, generation: &str) -> bool {
        self.0
            .get(id)
            .is_some_and(|d| d.epoch == epoch && d.generation == generation)
    }
    pub(crate) fn revoke(&mut self, id: &str) {
        self.0.remove(id);
    }
    pub(super) fn view(&mut self, id: &str, epoch: u64, now: u64) -> Value {
        self.0.get_mut(id).filter(|d| d.epoch == epoch).map_or_else(
            || json!({"online":false,"receiverGeneration":null,"revision":0,"policy":Policy::default(),
                "supportedDoubleClickActions":[],"pendingRequestId":null,"lastReceipt":null}),
            |d| d.view(now),
        )
    }
    pub(super) fn report(
        &mut self,
        loom: &str,
        id: &str,
        epoch: u64,
        until: u64,
        r: Report,
        now: u64,
    ) -> Checked<Value> {
        if r.protocol != PROTOCOL
            || !identifier(&r.receiver_id)
            || r.revision > MAX_REVISION
            || r.supported_double_click_actions.len() > 5
            || !r
                .supported_double_click_actions
                .contains(&r.policy.double_click_action)
            || r.supported_double_click_actions
                .iter()
                .enumerate()
                .any(|(i, action)| r.supported_double_click_actions[..i].contains(action))
            || r.result.as_ref().is_some_and(|p| {
                r.receiver_generation.is_none()
                    || !identifier(&p.request_id)
                    || !identifier(&p.code)
            })
        {
            return Err(INVALID);
        }
        self.0.retain(|_, d| now < d.seen.saturating_add(RETAIN));
        let previous = self.0.get(id);
        let same =
            previous.filter(|d| d.epoch == epoch && d.receiver == r.receiver_id && d.online(now));
        if let Some(generation) = &r.receiver_generation {
            if !same.is_some_and(|d| d.generation == *generation) {
                return Err((409, "pin_interaction_receiver_changed"));
            }
        } else if same.is_none() {
            if previous.is_none() && self.0.len() >= CAPACITY {
                return Err((429, "pin_interaction_capacity"));
            }
            self.0.insert(
                id.into(),
                Device {
                    epoch,
                    receiver: r.receiver_id.clone(),
                    generation: uuid::Uuid::new_v4().simple().to_string(),
                    seen: now,
                    until,
                    revision: r.revision,
                    policy: r.policy,
                    supported: Vec::new(),
                    pending: None,
                    receipt: None,
                },
            );
        }
        let d = self.0.get_mut(id).expect("receiver established");
        if r.revision < d.revision || (r.revision == d.revision && r.policy != d.policy) {
            return Err((409, "pin_interaction_report_conflict"));
        }
        d.expire(now);
        d.settle(&r)?;
        d.revision = r.revision;
        d.policy = r.policy;
        d.supported = r.supported_double_click_actions;
        d.seen = now;
        d.until = until;
        // A report without a known generation can bootstrap identity, but cannot receive intent.
        let request = r.receiver_generation.as_ref().and(d.pending.as_ref());
        Ok(json!({"protocol":PROTOCOL,"loomId":loom,"deviceId":id,
            "receiverGeneration":d.generation,"request":request}))
    }
    pub(super) fn submit(
        &mut self,
        id: &str,
        epoch: u64,
        intent: Intent,
        now: u64,
    ) -> Checked<Value> {
        let d = self
            .0
            .get_mut(id)
            .filter(|d| d.epoch == epoch && d.online(now))
            .ok_or((409, "pin_interaction_receiver_offline"))?;
        d.expire(now);
        if intent.expected_revision != d.revision || intent.expected_revision >= MAX_REVISION {
            return Err((409, "pin_interaction_revision_conflict"));
        }
        if !d.supported.contains(&intent.policy.double_click_action) {
            return Err((422, "pin_interaction_action_unsupported"));
        }
        if d.pending.is_some() {
            return Err((409, "pin_interaction_request_in_flight"));
        }
        let expires_at = now.saturating_add(TTL);
        d.pending = Some(Request {
            request_id: format!("pin_act_{}", uuid::Uuid::new_v4().simple()),
            expected_revision: intent.expected_revision,
            receiver_generation: d.generation.clone(),
            expires_at,
            valid_for_ms: TTL,
            policy: intent.policy,
        });
        Ok(d.view(now))
    }
}
