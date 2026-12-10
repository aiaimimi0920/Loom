//! A signed Local Art can invoke its own explicitly approved, read-only MCP
//! framework actions. Only JSON crosses this adapter; no Surface is created.
use super::*;
use loom_protocol::{
    local_art::service::{Status, Submit},
    SurfaceActionDefinition, SurfaceActionInvocation, SurfaceActionResponse, SurfaceActionRisk,
    SurfaceEventClass, SurfaceOfflinePolicy, SurfacePortValue, SURFACE_PROTOCOL_VERSION,
};
use loom_tool_registry::{ToolDefinition, ToolExecution, ToolRegistryError};
use std::collections::BTreeMap;

pub(super) fn name(service: &str) -> Option<&str> {
    service.strip_prefix("art-action:")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Context {
    payload: serde_json::Map<String, Value>,
    state: serde_json::Map<String, Value>,
}

pub(super) struct Action {
    tool: ToolDefinition,
    registry: ToolRegistry,
    timeout_ms: u64,
    invocation: SurfaceActionInvocation,
}

impl Action {
    pub(super) fn new(
        tool: ToolDefinition,
        registry: ToolRegistry,
        id: &str,
        submit: &Submit,
    ) -> LocalResult<Self> {
        let definition = permitted(&tool, id)?;
        let context: Context = serde_json::from_value(submit.input.clone())
            .map_err(|_| fail(400, "local_art_action_input_invalid"))?;
        let owner = &submit.owner;
        // The script supplies local presentation context, not a target, an
        // attachment, an MCP tool name, or any of Loom's authoritative state.
        let invocation = SurfaceActionInvocation {
            protocol_version: SURFACE_PROTOCOL_VERSION.into(),
            instance_id: owner.binding.instance_id.clone(),
            attachment_id: "local-art".into(),
            request_id: format!("local-art:{}", Uuid::new_v4()),
            event_id: owner.call_id.clone(),
            action_id: definition.id,
            event_class: SurfaceEventClass::Discrete,
            generation: owner.binding.generation,
            base_revision: 0,
            payload: Value::Object(context.payload),
            authoritative_state: Value::Object(context.state),
        };
        Ok(Self {
            tool,
            registry,
            invocation,
            timeout_ms: submit
                .timeout_ms
                .min(definition.timeout_ms.unwrap_or(30_000)),
        })
    }

    pub(super) fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    pub(super) fn run(self, task: &service_tasks::Task) {
        let deadline = task.deadline;
        let remaining = || deadline.saturating_duration_since(std::time::Instant::now());
        let token = &task.action_cancelled;
        let (sender, receiver) = mpsc::sync_channel(1);
        let result = thread::scope(|scope| {
            if !task.authorized() {
                return Err("local_art_authorization_changed");
            }
            if remaining().is_zero() || token.load(Ordering::Acquire) {
                return Err("local_art_service_timeout");
            }
            // The scope joins before the task exits. Timeout and revocation
            // flow to the managed process, not merely to the HTTP response.
            scope.spawn(|| {
                let result = self
                    .registry
                    .execute(
                        &self.tool,
                        &[],
                        json!({"surfaceAction": &self.invocation}),
                        Some(remaining()),
                        Some(token),
                    )
                    .map_err(|error| match error {
                        ToolRegistryError::FrameworkProcessTimeout { .. } => {
                            "local_art_service_timeout"
                        }
                        _ => "local_art_action_failed",
                    })
                    .and_then(|output| project(&self.tool, output));
                let _ = sender.send(result);
            });
            loop {
                let budget = remaining();
                let error = if !task.authorized() {
                    Some("local_art_authorization_changed")
                } else if budget.is_zero() {
                    Some("local_art_service_timeout")
                } else if token.load(Ordering::Acquire) {
                    Some("local_art_action_cancelled")
                } else {
                    None
                };
                if let Some(error) = error {
                    token.store(true, Ordering::Release);
                    return Err(error);
                }
                match receiver.recv_timeout(budget.min(Duration::from_millis(50))) {
                    Ok(result) => return result,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => return Err("local_art_action_failed"),
                }
            }
        });
        match result {
            Ok(output) => task.finish(Status::Succeeded, Some(output), None),
            Err(error) => task.finish(Status::Failed, None, Some(error)),
        }
    }
}

fn permitted(tool: &ToolDefinition, id: &str) -> LocalResult<SurfaceActionDefinition> {
    let denied = || fail(403, "local_art_action_not_authorized");
    if !matches!(&tool.execution, ToolExecution::FrameworkArt { framework } if framework == "mcp") {
        return Err(denied());
    }
    tool.surface_manifest()
        .map_err(|_| denied())?
        .ok_or_else(denied)?
        .actions
        .into_iter()
        .find(|action| {
            action.id == id
                && action.risk == SurfaceActionRisk::Low
                && action.offline_policy == SurfaceOfflinePolicy::Reject
                && action.idempotent
                && action.cancelable
                && !action.confirmation
        })
        .ok_or_else(denied)
}

fn project(tool: &ToolDefinition, mut value: Value) -> Result<Value, &'static str> {
    let invalid = "local_art_action_response_invalid";
    let value = value
        .as_object_mut()
        .and_then(|output| output.remove("surfaceAction"))
        .ok_or(invalid)?;
    let response: SurfaceActionResponse = serde_json::from_value(value).map_err(|_| invalid)?;
    if response.protocol_version != SURFACE_PROTOCOL_VERSION
        || !response.resource_uploads.is_empty()
        || response.preview.is_some()
    {
        return Err(invalid);
    }
    let patches = response
        .patches
        .into_iter()
        .map(|patch| {
            if patch.attachment_id.is_some()
                || !patch.resources.is_empty()
                || !patch.resource_leases.is_empty()
                || !patch.state_patch.is_object()
            {
                return Err(invalid);
            }
            Ok(patch.state_patch)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut outputs = BTreeMap::new();
    if let Some(result) = response.result {
        if !(result.state_patch.is_null()
            || result
                .state_patch
                .as_object()
                .is_some_and(|obj| obj.is_empty()))
        {
            return Err(invalid);
        }
        let ports = source_ports::resolve(tool).map_err(|_| invalid)?;
        for (port_id, output) in result.outputs {
            let SurfacePortValue::Value { value } = output else {
                return Err(invalid);
            };
            if !ports
                .outputs
                .iter()
                .any(|port| port.name == port_id && port.kind != "image")
            {
                return Err(invalid);
            }
            outputs.insert(port_id, value);
        }
    }
    Ok(json!({"statePatches": patches, "outputs": outputs}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool() -> ToolDefinition {
        serde_json::from_value(json!({
            "id": "test", "name": "Test", "description": "Test", "enabled": true,
            "execution": {"type":"framework_art","framework":"mcp"},
            "outputs": [{"name": "quote", "type": "object"}, {"name": "img", "type": "image"}],
            "metadata": {"capabilities": {"surface": {
                "protocolVersion":"loom.surface.v1", "apiVersion":"1.0", "actions":[
                    {"id":"read","risk":"low","offlinePolicy":"reject","concurrency":"serial",
                     "confirmation":false,"idempotent":true,"cancelable":true}
                ]
            }}}
        }))
        .unwrap()
    }

    #[test]
    fn declared_action_only_and_no_confirmation_or_offline_downgrade() {
        let tool = tool();
        assert!(permitted(&tool, "read").is_ok());
        assert!(permitted(&tool, "unknown").is_err());
        assert!(permitted(&tool, "another-art:read").is_err());
        for (field, invalid) in [
            ("risk", json!("medium")),
            ("confirmation", json!(true)),
            ("offlinePolicy", json!("queue")),
            ("idempotent", json!(false)),
            ("cancelable", json!(false)),
        ] {
            let mut denied = tool.clone();
            denied.metadata.as_mut().unwrap()["capabilities"]["surface"]["actions"][0][field] =
                invalid;
            assert!(permitted(&denied, "read").is_err(), "{field}");
        }
        let mut other = tool;
        other.execution = ToolExecution::FrameworkArt {
            framework: "process".into(),
        };
        assert!(permitted(&other, "read").is_err());
    }

    #[test]
    fn service_input_cannot_choose_scope_or_tool() {
        assert!(serde_json::from_value::<Context>(json!({"state": {}, "payload": {}})).is_ok());
        for input in [
            json!({"state": {}, "payload": {}, "toolName": "other"}),
            json!({"state": {}, "payload": {}, "scope": "other"}),
            json!({"state": {}, "payload": []}),
            json!({"state": {}}),
        ] {
            assert!(serde_json::from_value::<Context>(input).is_err());
        }
    }

    #[test]
    fn only_json_state_patches_and_declared_value_ports_leave_the_adapter() {
        let tool = tool();
        let valid = json!({"surfaceAction": {
            "patches":[{"operations":[{"op":"set","nodeId":"status","path":"/props/text","value":"ignored"}],"statePatch":{"price":24}}],
            "result":{"outputs":{"quote":{"kind":"value","value":{"price":24}}}}
        }});
        assert_eq!(
            project(&tool, valid).unwrap(),
            json!({"statePatches":[{"price":24}],"outputs":{"quote":{"price":24}}})
        );
        for payload in [
            json!({"patches":[{"attachmentId":"other","statePatch":{}}]}),
            json!({"patches":[{"statePatch":null}]}),
            json!({"preview":{"portId":"quote","value":{"kind":"value","value":24}}}),
            json!({"resourceUploads":[{"id":"x","kind":"image","mime":"image/png","dataBase64":"Zg=="}]}),
            json!({"result":{"outputs":{"other":{"kind":"value","value":24}}}}),
            json!({"result":{"outputs":{"img":{"kind":"value","value":"fake-image"}}}}),
        ] {
            assert!(
                project(&tool, json!({"surfaceAction":payload})).is_err(),
                "{payload}"
            );
        }
    }
}
