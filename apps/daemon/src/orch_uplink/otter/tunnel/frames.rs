//! Validate both sides before forwarding. Re-encode the parsed value, never a
//! second interpretation of duplicate JSON keys or untrusted pipe delimiters.
use super::{err, UplinkError, UplinkResult, Value, LIMIT};
use std::collections::{BTreeMap, BTreeSet};

fn invalid() -> UplinkError {
    err(400, "orch_otter_frame_invalid")
}

fn parse(text: &str) -> UplinkResult<Value> {
    if text.len() > LIMIT || text.contains(['\r', '\n']) {
        return Err(invalid());
    }
    loom_security::json::parse_within_limits(text, "Otter frame", LIMIT, 16).map_err(|_| invalid())
}

pub(super) fn encode(value: &Value) -> UplinkResult<String> {
    let text = value.to_string();
    if text.len() > LIMIT {
        return Err(invalid());
    }
    Ok(text)
}

pub(super) fn safe_reply(frame: &Value, token: &str) -> UplinkResult<String> {
    let text = encode(frame)?;
    if frame.get("delegated_mcp_token").is_some() || text.contains(token) {
        return Err(invalid());
    }
    Ok(text)
}

fn empty_array(value: &Value) -> bool {
    value.as_array().is_some_and(Vec::is_empty)
}

fn projects(value: &Value) -> UplinkResult<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    let mut root = None;
    for entry in value
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(invalid)?
    {
        let name = entry["project_id"].as_str().ok_or_else(invalid)?;
        let path = entry["root_path"].as_str().ok_or_else(invalid)?;
        let (parent, leaf) = path.rsplit_once(['/', '\\']).ok_or_else(invalid)?;
        let plain = path.strip_prefix(r"\\?\").unwrap_or(path);
        if name != leaf
            || name.is_empty()
            || name.trim() != name
            || name.starts_with(['.', '_'])
            || name == "Release"
            || parent.is_empty()
            || path.chars().any(char::is_control)
            || !(plain.starts_with('/') && !plain.starts_with("//")
                || matches!(plain.as_bytes(), [b'C' | b'c', b':', b'/' | b'\\', ..]))
            || plain
                .split(['/', '\\'])
                .any(|part| matches!(part, "." | ".."))
            || root.replace(parent).is_some_and(|prev| prev != parent)
            || entry["is_primary_worktree"] != true
            || !entry["lan_git_url"].is_null()
            || result.insert(name.to_owned(), path.to_owned()).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(result)
}

const HERDR: &str = "herdr:v1:agent:codex:";
const WRITE: &str = "herdr:write:v1:agent:codex:";

pub(super) struct Scope {
    node: String,
    projects: BTreeMap<String, String>,
    herdr: BTreeSet<String>,
    write: BTreeSet<String>,
}

impl Scope {
    pub(super) fn authenticate(text: &str, node: &str) -> UplinkResult<(Self, Value)> {
        let frame = parse(text)?;
        let profile = &frame["profile"];
        if frame["type"] != "authenticate"
            || frame["attempt_version"] != 1
            || frame["node_id"] != node
            || frame["node_token"] != ""
            || profile["node_id"] != node
            || profile["metrics"]["max_concurrency"] != 1
            || !empty_array(&profile["agents"])
            || !empty_array(&profile["apps"])
            || !profile["lan"]["peer_probe_port"].is_null()
            || encode(&frame)?.len() + "orch_node_".len() + 48 > LIMIT
        {
            return Err(invalid());
        }
        let projects = projects(&profile["workspaces"])?;
        let tags = profile["tags"].as_array().ok_or_else(invalid)?;
        if !tags.iter().any(|s| s == "loom-otter-v1")
            || !tags.iter().any(|s| s == "loom-managed-v1")
        {
            return Err(invalid());
        }
        let mut herdr = BTreeSet::new();
        let mut write = BTreeSet::new();
        for tag in tags {
            let tag = tag.as_str().ok_or_else(invalid)?;
            if let Some(id) = tag.strip_prefix(HERDR) {
                if !projects.contains_key(id) {
                    return Err(invalid());
                }
                herdr.insert(id.to_owned());
            } else if let Some(id) = tag.strip_prefix(WRITE) {
                write.insert(id.to_owned());
            } else if tag.starts_with("herdr:") || tag == "loom:draining" {
                return Err(invalid());
            }
        }
        if !write.is_subset(&herdr) {
            return Err(invalid());
        }
        Ok((
            Self {
                node: node.into(),
                projects,
                herdr,
                write,
            },
            frame,
        ))
    }

    pub(super) fn upstream(&self, text: &str) -> UplinkResult<Value> {
        let frame = parse(text)?;
        if frame["type"] == "otter_output" {
            // Private frames have a separate validator and negative receipts.
            return Ok(frame);
        }
        if frame.get("node_token").is_some()
            || frame
                .get("node_id")
                .is_some_and(|v| v.as_str() != Some(self.node.as_str()))
            || frame.get("delegated_mcp_token").is_some()
        {
            return Err(invalid());
        }
        match frame["type"].as_str().ok_or_else(invalid)? {
            "heartbeat"
                if frame["node_id"] == self.node
                    && projects(&frame["workspaces"])? == self.projects
                    && frame["metrics"]["max_concurrency"]
                        .as_u64()
                        .is_some_and(|n| n <= 1) =>
            {
                ()
            }
            "loom_drain" | "loom_resume" | "pong" | "task_state_update" | "task_log"
            | "task_log_batch" | "terminal_snapshot" => (),
            "resident_inventory" | "resident_host_exited" if !self.herdr.is_empty() => (),
            _ => return Err(invalid()),
        }
        Ok(frame)
    }

    fn dispatch(&self, frame: &mut Value) -> UplinkResult<()> {
        let task = &frame["task"];
        let req = &task["req"];
        let project = req["project_id"].as_str().ok_or_else(invalid)?;
        let root = self.projects.get(project).ok_or_else(invalid)?;
        let plan = &task["sync_plan"];
        if task["assigned_node_id"] != self.node
            || req["pinned_node_id"] != self.node
            || req["requires_approval"] != true
            || req["max_retries"] != 0
            || task["retry_count"] != 0
            || !empty_array(&task["granted_leases"])
            || !empty_array(&req["resource_leases"])
            || plan["strategy"] != "local_closed_loop"
            || plan["workspace_path"] != root.as_str()
        {
            return Err(invalid());
        }
        let payload = &req["payload"];
        match payload["kind"].as_str() {
            Some("build_test")
                if task["session"].is_null()
                    && frame["delegated_mcp_token"].is_null()
                    && payload["env"].as_object().is_some_and(|env| env.is_empty()) =>
            {
                Ok(())
            }
            Some("agent_dispatch")
                if payload["session_mode"] == "herdr_interactive"
                    && payload["agent"] == "codex"
                    && self.herdr.contains(project)
                    && payload["inject_mcp_url"].is_null()
                    && empty_array(&payload["extra_args"])
                    && payload["role_template"] != "verifier"
                    && (payload["role_template"] != "implementer"
                        || self.write.contains(project))
                    && task["session"]["node_id"] == self.node
                    && task["session"]["mode"] == "herdr_interactive"
                    && task["session"]["resident_release"].is_null() =>
            {
                // Even the turn's single-use ask credential belongs to Loom.
                frame
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .remove("delegated_mcp_token");
                Ok(())
            }
            _ => Err(invalid()),
        }
    }

    pub(super) fn downstream(&self, text: &str, welcomed: bool) -> UplinkResult<Value> {
        let mut frame = parse(text)?;
        if frame.get("node_token").is_some()
            || frame
                .get("node_id")
                .is_some_and(|v| v.as_str() != Some(self.node.as_str()))
        {
            return Err(invalid());
        }
        match (welcomed, frame["type"].as_str().ok_or_else(invalid)?) {
            (false, "welcome")
                if frame["node_id"] == self.node && frame["server_time_ms"].is_u64() =>
            {
                ()
            }
            (true, "dispatch_task") => self.dispatch(&mut frame)?,
            (
                true,
                "ping" | "cancel_task" | "interrupt_task" | "read_terminal" | "loom_drain_ack",
            ) => (),
            (true, "release_resident" | "resident_exit_recorded") if !self.herdr.is_empty() => (),
            _ => return Err(invalid()),
        }
        Ok(frame)
    }
}
