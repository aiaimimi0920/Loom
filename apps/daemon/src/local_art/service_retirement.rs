//! Acknowledge consumed low-risk JSON results, retaining authorization-free replay fences until the signed grant expires.
use super::*;
use std::collections::HashMap;

const MAX_RECEIPTS: usize = 2048;
const MAX_DEVICE_RECEIPTS: usize = 256;

#[derive(Default)]
pub(super) struct Receipts {
    devices: HashMap<String, HashMap<String, Receipt>>,
}

struct Receipt {
    owner_digest: String,
    sequence: u64,
    expires: u64,
    session: Arc<AtomicBool>,
}

// Keep the same replay identity as Table::existing, independent of service name or other inputs.
fn call_key(owner: &Owner) -> String {
    format!("{}\0{}", owner.grant_id, owner.call_id)
}

fn owner_digest(owner: &Owner) -> LocalResult<String> {
    let bytes = serde_json::to_vec(owner).map_err(|_| fail(500, "local_art_reply_invalid"))?;
    Ok(sha256_bytes(&bytes))
}

impl Receipts {
    fn get(&self, owner: &Owner) -> Option<&Receipt> {
        self.devices
            .get(&owner.binding.device_id)?
            .get(&call_key(owner))
    }

    pub(super) fn contains(&self, owner: &Owner) -> bool {
        self.get(owner).is_some()
    }

    pub(super) fn reject_replay(&self, owner: &Owner) -> LocalResult<()> {
        if self.contains(owner) {
            return Err(fail(409, "local_art_call_acknowledged"));
        }
        Ok(())
    }

    pub(super) fn prune(&mut self, now: u64) {
        self.devices.retain(|_, calls| {
            calls.retain(|_, receipt| receipt.expires > now);
            !calls.is_empty()
        });
    }

    fn insert(&mut self, owner: &Owner, receipt: Receipt) -> LocalResult<()> {
        let total: usize = self.devices.values().map(HashMap::len).sum();
        if total >= MAX_RECEIPTS
            || self
                .devices
                .get(&owner.binding.device_id)
                .is_some_and(|calls| calls.len() >= MAX_DEVICE_RECEIPTS)
        {
            // Until the lease expires, keep the full Task rather than forgetting a replay fence.
            return Err(fail(429, "local_art_acknowledgement_capacity"));
        }
        self.devices
            .entry(owner.binding.device_id.clone())
            .or_default()
            .insert(call_key(owner), receipt);
        Ok(())
    }
}

impl Tasks {
    pub(in crate::local_art) fn acknowledge(
        &self,
        owner: &Owner,
        lease: &Lease,
        sequence: u64,
    ) -> LocalResult<()> {
        if service_action::name(&owner.service).is_none() {
            return Err(fail(400, "local_art_acknowledgement_unsupported"));
        }
        let mut table = self
            .state
            .lock()
            .map_err(|_| fail(503, "local_art_tasks_unavailable"))?;
        if table.stopped {
            return Err(fail(503, "local_art_stopping"));
        }
        if !lease.valid_for(true) {
            return Err(fail(403, "local_art_authorization_changed"));
        }
        let digest = owner_digest(owner)?;
        if let Some(receipt) = table.retired.get(owner) {
            if !Arc::ptr_eq(&receipt.session, lease.session()) {
                return Err(fail(403, "local_art_authorization_changed"));
            }
            return if receipt.owner_digest == digest && sequence == receipt.sequence {
                Ok(())
            } else {
                Err(fail(409, "local_art_call_conflict"))
            };
        }
        let index = table
            .entries
            .iter()
            .position(|entry| &entry.task.owner == owner)
            .ok_or_else(|| fail(404, "local_art_call_not_found"))?;
        let task = &table.entries[index].task;
        if !task.art_action || task.image_output || task.gate.is_some() {
            return Err(fail(400, "local_art_acknowledgement_unsupported"));
        }
        if !task.lease.same_session(lease) || !task.authorized() {
            return Err(fail(403, "local_art_authorization_changed"));
        }
        let state = task
            .state
            .lock()
            .map_err(|_| fail(503, "local_art_task_unavailable"))?;
        if !terminal(state.reply.status) || state.reply.sequence != sequence {
            return Err(fail(409, "local_art_acknowledgement_not_terminal"));
        }
        drop(state);
        let receipt = Receipt {
            owner_digest: digest,
            sequence,
            expires: task.lease.grant_expires(),
            session: lease.session().clone(),
        };
        table.retired.prune(unix_time_millis());
        table.retired.insert(owner, receipt)?;
        // A terminal reply can precede worker exit. Do not detach a worker or join a live task
        // while holding the table lock. The regular reaper handles that case.
        if table.entries[index].worker.is_finished() {
            let entry = table.entries.swap_remove(index);
            drop(table);
            let _ = entry.worker.join();
        }
        Ok(())
    }
}
