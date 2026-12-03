// Index just the durable payload fields. Never round-trip live attachments or pending work.
#[derive(Deserialize)]
struct ColdIndex {
    instances: BTreeMap<String, ColdRecord>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColdRecord {
    authoritative_state: lazy_state::LazyState,
    latest_result: Option<StoredResult>,
    #[serde(default)]
    attachments: BTreeMap<String, ColdAttachment>,
    #[serde(default)]
    migration_history: Vec<ColdCheckpoint>,
}

#[derive(Deserialize)]
struct ColdAttachment {
    snapshot: Option<ColdSnapshot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColdSnapshot {
    #[serde(default)]
    authoritative_state: lazy_state::LazyState,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColdCheckpoint {
    authoritative_state: lazy_state::LazyState,
    latest_result: Option<StoredResult>,
}

impl ColdIndex {
    fn install(self, live: &mut BTreeMap<String, SurfaceInstanceRecord>) {
        for (id, cold) in self.instances {
            // These IDs and history lengths came from the projection of this exact locked store.
            let record = live
                .get_mut(&id)
                .expect("durable projection of live record");
            record.authoritative_state = cold.authoritative_state;
            record.latest_result = cold.latest_result;
            for (id, entry) in cold.attachments {
                if let Some(snapshot) = entry.snapshot {
                    let live = record
                        .attachments
                        .get_mut(&id)
                        .and_then(|a| a.snapshot.as_mut())
                        .expect("durable projection of live snapshot");
                    live.authoritative_state = snapshot.authoritative_state;
                }
            }
            debug_assert_eq!(record.migration_history.len(), cold.migration_history.len());
            for (checkpoint, recovered) in record
                .migration_history
                .iter_mut()
                .zip(cold.migration_history)
            {
                checkpoint.authoritative_state = recovered.authoritative_state;
                checkpoint.latest_result = recovered.latest_result;
            }
        }
    }
}
