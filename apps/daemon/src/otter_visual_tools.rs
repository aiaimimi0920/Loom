//! Authenticated HTTP admission and separately scoped MCP read access.
use super::{
    mcp_share_tokens::{McpShareGrant, McpShareScope},
    otter_visual_inbox::Inbox,
    otter_visual_wire as wire, *,
};

const READ: &str = "otter_get_visual_context";
const LIST: &str = "otter_list_visual_contexts";

pub(super) fn receive(
    runtime: &DaemonRuntime,
    request: &ParsedHttpRequest,
) -> Result<(u16, String)> {
    if request.method != "POST" || request.path != wire::ROUTE {
        return failure(405, "visual_context_requires_exact_post");
    }
    if runtime.shutting_down.load(Ordering::Acquire) {
        return failure(503, "daemon_shutting_down");
    }
    if request.header("Origin").is_some() || request.header("Cookie").is_some() {
        return failure(403, "visual_context_requires_native_client");
    }
    if !request.has_admin_credential(&runtime.auth_token) {
        match authenticate_http_device_session(request, &runtime.device_registry) {
            Ok(Some(_)) => {}
            Ok(None) => return failure(401, "visual_context_unauthorized"),
            Err(error) => return device_auth_error_response(error),
        }
    }
    if request
        .header("Content-Type")
        .and_then(|s| s.split(';').next())
        != Some("application/json")
    {
        return failure(415, "visual_context_requires_json");
    }
    if request.body.len() > wire::MAX_BODY {
        return failure(413, "visual_context_too_large");
    }
    let loom_id = runtime.offline_peers.loom_id()?;
    match runtime.otter_visual_inbox.accept(&request.body, &loom_id) {
        Ok(value) => Ok((201, serde_json::to_string(&value)?)),
        Err((status, code)) => failure(status, code),
    }
}

fn failure(status: u16, code: &'static str) -> Result<(u16, String)> {
    structured_error(status, json!({"code": code, "message": code}))
}

pub(super) fn append_tools(grant: &McpShareGrant, tools: &mut Vec<Value>) {
    if !grant.allows(McpShareScope::OtterVisualContextRead) {
        return;
    }
    tools.extend([
        json!({
            "name": READ,
            "description": "Read an explicitly shared, flattened Otter screenshot. A burn-on-read handle is consumed by this call.",
            "inputSchema": {
                "type": "object", "properties": {"handle": {"type": "string"}},
                "required": ["handle"], "additionalProperties": false
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        }),
        json!({
            "name": LIST,
            "description": "List active Otter visual handles and note previews without consuming them.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }),
    ]);
}

pub(super) fn call(
    inbox: &Inbox,
    grant: &McpShareGrant,
    name: &str,
    args: &Value,
) -> Option<std::result::Result<Value, (i32, String)>> {
    if !matches!(name, LIST | READ) {
        return None;
    }
    Some((|| {
        if !grant.allows(McpShareScope::OtterVisualContextRead) {
            return Err((
                -32003,
                "MCP token lacks scope `otter:visual-context:read`".into(),
            ));
        }
        let args = args
            .as_object()
            .ok_or((-32602, "Expected object arguments".into()))?;
        if name == LIST {
            if !args.is_empty() {
                return Err((-32602, "No arguments expected".into()));
            }
            return inbox
                .list()
                .map(mcp_text_result)
                .ok_or((-32603, "Visual inbox unavailable".into()));
        }
        let id = args
            .get("handle")
            .filter(|_| args.len() == 1)
            .and_then(Value::as_str)
            .and_then(wire::context_id)
            .ok_or((-32602, "Invalid Otter handle".into()))?;
        inbox
            .read(id)
            .ok_or((-32004, "Visual context expired or unavailable".into()))
    })())
}
