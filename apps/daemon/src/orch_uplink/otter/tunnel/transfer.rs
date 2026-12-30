//! Mirror the Worker output grant. No client-provided URL or path is accepted.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;
use sha2::{Digest, Sha256};

const CHUNK: usize = 384 * 1024;
pub(super) const SINGLE: &str = "loom-output-v1";
pub(super) const BUNDLE: &str = "loom-bundle-v1";

pub(super) fn task_id(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        !matches!(*s, "" | "." | "..")
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    })
}

fn compiler_output(p: &Value) -> Option<()> {
    let name = p["command"].as_str()?.rsplit(['/', '\\']).next()?;
    let command = name.strip_suffix(".exe").unwrap_or(name);
    let args = p["args"].as_array()?;
    let leaf = task_id(args.last()?)?;
    (matches!(
        command,
        "rustc" | "cc" | "gcc" | "g++" | "clang" | "clang++"
    ) && args.len() >= 3
        && args.iter().all(Value::is_string)
        && args.iter().position(|v| v == "-o") == Some(args.len() - 2)
        && leaf.len() <= 96
        && !leaf.starts_with(['.', '-'])
        && !leaf.ends_with('.'))
    .then_some(())
}

pub(super) struct Transfer {
    pub(super) task: String,
    pub(super) created: u64,
    pub(super) failed: bool,
    limit: u64,
    next: u64,
    size: u64,
    hash: String,
    digest: Sha256,
}

impl Transfer {
    // Scope::downstream already validated the approval, node pin and workspace.
    pub(super) fn authorized(task: &Value, single: bool, bundle: bool) -> Option<Self> {
        let req = &task["req"];
        if task["state"] != "dispatched" || req["payload"]["kind"] != "build_test" {
            return None;
        }
        let tags = req["required_tags"].as_array()?;
        let wants = |name: &str| {
            tags.iter()
                .any(|v| v.as_str().is_some_and(|v| v.eq_ignore_ascii_case(name)))
        };
        let limit = match (wants(SINGLE), wants(BUNDLE)) {
            (true, false) if single => {
                compiler_output(&req["payload"])?;
                16 * 1024 * 1024
            }
            (false, true) if bundle => 64 * 1024 * 1024,
            _ => return None,
        };
        Some(Self {
            task: task_id(&task["task_id"])?.into(),
            created: task["created_at_ms"].as_u64()?,
            limit,
            next: 0,
            size: 0,
            hash: String::new(),
            digest: Sha256::new(),
            failed: false,
        })
    }

    pub(super) fn accept(&mut self, f: &Value, node: &str, idx: u64) -> Option<()> {
        let size = f["size"].as_u64()?;
        let hash = f["hash"].as_str()?;
        let data = f["data"].as_str()?;
        if self.failed
            || f.as_object()?.len() != 8
            || f["type"] != "otter_output"
            || f["node_id"] != node
            || f["task"] != self.task
            || f["created"].as_u64()? != self.created
            || idx != self.next
            || !(1..=self.limit).contains(&size)
            || hash.len() != 64
            || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return None;
        }
        if idx != 0 && (self.size != size || self.hash != hash) {
            return None;
        }
        let remaining = size.checked_sub(idx.checked_mul(CHUNK as u64)?)? as usize;
        let len = remaining.min(CHUNK);
        if len == 0 || data.len() != len.div_ceil(3) * 4 {
            return None;
        }
        let bytes = STANDARD.decode(data).ok()?;
        if bytes.len() != len {
            return None;
        }
        let mut digest = self.digest.clone();
        digest.update(bytes);
        if remaining == len && format!("{:x}", digest.clone().finalize()) != hash {
            return None;
        }
        self.digest = digest;
        if idx == 0 {
            self.size = size;
            self.hash = hash.into();
        }
        self.next += 1;
        Some(())
    }
}

#[test]
fn only_explicit_supported_output_grants_are_admitted() {
    use serde_json::json;
    let mut task = json!({"state":"dispatched","task_id":"job","created_at_ms":1,
        "req":{"required_tags":[SINGLE],"payload":{"kind":"build_test","command":"C:\\Tools\\clang.exe","args":["main.c","-o","main.obj"]}}});
    assert!(Transfer::authorized(&task, false, true).is_none());
    assert_eq!(
        Transfer::authorized(&task, true, true).unwrap().limit,
        16 * 1024 * 1024
    );
    task["req"]["payload"]["args"][2] = json!("../bad.obj");
    assert!(Transfer::authorized(&task, true, true).is_none());
    task["req"]["required_tags"] = json!([BUNDLE, SINGLE]);
    assert!(Transfer::authorized(&task, true, true).is_none());
    task["req"]["required_tags"] = json!([BUNDLE]);
    assert!(Transfer::authorized(&task, true, false).is_none());
    assert_eq!(
        Transfer::authorized(&task, true, true).unwrap().limit,
        64 * 1024 * 1024
    );
    task["state"] = json!("succeeded");
    assert!(Transfer::authorized(&task, true, true).is_none());
}
