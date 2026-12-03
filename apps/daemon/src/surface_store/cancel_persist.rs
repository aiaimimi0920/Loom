// Action cancellation, acknowledgement updates, rollback transactions, and durable replacement.
include!("cold_index.rs");

impl SurfaceInstanceStore {
    pub(crate) fn request_cancel(
        &mut self,
        request: SurfaceActionCancelRequest,
    ) -> Result<(SurfaceEvent, SurfaceActionAck), SurfaceStoreError> {
        validate_surface_action_cancel_request(&request)
            .map_err(|error| SurfaceStoreError::Invalid(error.to_string()))?;
        self.transaction(|instances| {
            let instance = instance_mut(instances, &request.instance_id)?;
            let ack = instance
                .event_acks
                .values()
                .find(|ack| ack.request_id == request.request_id)
                .cloned()
                .ok_or_else(|| SurfaceStoreError::NotFound(request.request_id.clone()))?;
            if !matches!(
                ack.status,
                SurfaceActionStatus::Queued
                    | SurfaceActionStatus::Running
                    | SurfaceActionStatus::CancelRequested
            ) {
                return Err(SurfaceStoreError::Conflict(format!(
                    "Surface action cannot be cancelled while {:?}",
                    ack.status
                )));
            }
            let event = instance
                .pending_events
                .iter()
                .find(|event| event.event_id == ack.event_id)
                .cloned()
                .ok_or_else(|| {
                    SurfaceStoreError::Conflict(
                        "Surface action is no longer pending or running".to_owned(),
                    )
                })?;
            let attachment = instance
                .attachments
                .get(&event.attachment_id)
                .ok_or_else(|| SurfaceStoreError::NotFound(event.attachment_id.clone()))?;
            if attachment.descriptor.device_id != request.device_id {
                return Err(SurfaceStoreError::Invalid(
                    "Surface cancel device does not own the action attachment".to_owned(),
                ));
            }
            let mut cancel_ack = ack;
            cancel_ack.status = SurfaceActionStatus::CancelRequested;
            cancel_ack.error = None;
            instance
                .event_acks
                .insert(cancel_ack.event_id.clone(), cancel_ack.clone());
            instance.touch_durable_event(&cancel_ack.event_id);
            Ok((event, cancel_ack))
        })
    }

    pub(crate) fn update_event_ack(
        &mut self,
        mut ack: SurfaceActionAck,
        remove_pending: bool,
    ) -> Result<SurfaceActionAck, SurfaceStoreError> {
        validate_surface_protocol(&ack.protocol_version)
            .map_err(|error| SurfaceStoreError::Invalid(error.to_string()))?;
        validate_identity(&ack.instance_id, "instance id")?;
        validate_identity(&ack.event_id, "event id")?;
        validate_identity(&ack.request_id, "request id")?;
        self.transaction(|instances| {
            let instance = instance_mut(instances, &ack.instance_id)?;
            if let Some(previous) = instance.event_acks.get(&ack.event_id) {
                if previous.request_id != ack.request_id {
                    return Err(SurfaceStoreError::Conflict(
                        "Surface event request identity changed".to_owned(),
                    ));
                }
                ack.accepted = previous.accepted;
            }
            instance
                .event_acks
                .insert(ack.event_id.clone(), ack.clone());
            if remove_pending {
                instance
                    .pending_events
                    .retain(|event| event.event_id != ack.event_id);
            }
            instance.touch_durable_event(&ack.event_id);
            Ok(ack)
        })
    }

    fn transaction<T>(
        &mut self,
        change: impl FnOnce(
            &mut BTreeMap<String, SurfaceInstanceRecord>,
        ) -> Result<T, SurfaceStoreError>,
    ) -> Result<T, SurfaceStoreError> {
        self.prepare_persisted_digest()?;
        let previous = self.instances.clone();
        let output = match change(&mut self.instances) {
            Ok(output) => output,
            Err(error) => {
                self.instances = previous;
                return Err(error);
            }
        };
        if let Err(error) = self.persist() {
            self.instances = previous;
            return Err(error);
        }
        Ok(output)
    }

    fn persist(&mut self) -> Result<(), SurfaceStoreError> {
        self.prepare_persisted_digest()?;
        let parent = self.path.parent().ok_or_else(|| {
            SurfaceStoreError::Invalid("Surface store path has no parent".to_owned())
        })?;
        let mut bytes = Vec::new();
        write_document(&self.instances, &mut bytes, MAX_SURFACE_STORE_BYTES)?;
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        if self.persisted_digest == Some(digest) {
            return Ok(());
        }
        // Never install a document that recovery would reject. Generated JSON has valid
        // syntax; only the depth budget and a possible serde representation marker need checking.
        validate_store_depth(&bytes)?;
        if std::str::from_utf8(&bytes)
            .expect("serialized JSON is UTF-8")
            .contains("\"$serde_json::private::RawValue\"")
        {
            serde_json::from_slice::<CheckedJson>(&bytes)
                .map_err(|error| invalid_persisted_store(error.to_string()))?;
        }
        fs::create_dir_all(parent)?;
        let (temporary, mut file) = create_sensitive_temporary(&self.path)?;
        let result = (|| -> Result<ColdIndex, SurfaceStoreError> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            let source = disk_json::DiskSource::pin_written(&temporary, &bytes)?;
            let cold = source
                .with_input(&bytes, || serde_json::from_slice::<ColdIndex>(&bytes))
                .map_err(|error| invalid_persisted_store(error.to_string()))?;
            disk_json::replace_generation(&temporary, &self.path)?;
            Ok(cold)
        })();
        let cold = result.inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })?;
        // A failed sync/replace must leave both the old state and its fingerprint intact.
        self.persisted_digest = Some(digest);
        cold.install(&mut self.instances);
        Ok(())
    }

    fn prepare_persisted_digest(&mut self) -> Result<(), SurfaceStoreError> {
        if self.deferred_digest {
            // Legacy formatting/defaults need the canonical baseline, not a hash of the input.
            self.persisted_digest = Some(document_digest(&self.instances)?);
            self.deferred_digest = false;
        }
        Ok(())
    }
}
