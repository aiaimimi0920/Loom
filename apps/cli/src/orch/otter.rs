//! Local administrator controls for Otter compute. Never send package or project settings.
use super::*;
use std::collections::BTreeSet;

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn valid_version(version: &str) -> bool {
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| (1..=9).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

fn public_view(reply: &Value, action: &str, ids: &[&str]) -> Result<Value> {
    let configured = reply["packageConfigured"]
        .as_bool()
        .context("invalid package status")?;
    let devices = reply["devices"].as_array().context("invalid Otter list")?;
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for device in devices {
        let id = device["hostId"]
            .as_str()
            .filter(|id| valid_id(id))
            .context("invalid Otter ID")?;
        let status = device["status"].as_str().context("invalid Otter status")?;
        let name = device["name"].as_str().context("invalid Otter name")?;
        let enabled = device["enabled"].as_bool().context("invalid Otter grant")?;
        let online = device["online"]
            .as_bool()
            .context("invalid Otter presence")?;
        let herdr = device["herdr"]
            .as_bool()
            .context("invalid Otter Herdr state")?;
        let version = match device.get("version") {
            Some(Value::Null) => None,
            Some(Value::String(v)) if valid_version(v) => Some(v),
            _ => bail!("invalid Otter executor version"),
        };
        if !seen.insert(id)
            || name.trim().is_empty()
            || name.chars().count() > 256
            || name.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            || !matches!(
                status,
                "disabled"
                    | "offline"
                    | "awaiting_consent"
                    | "unsupported"
                    | "preparing"
                    | "installing"
                    | "connecting"
                    | "connected"
                    | "updating"
                    | "busy"
                    | "restored"
                    | "failed"
            )
            || (status == "connected" && !(enabled && online))
            || (status == "disabled" && enabled)
        {
            bail!("invalid Otter compute response");
        }
        // Acknowledging a grant does not imply that Otter has installed or started a node.
        if ids.contains(&id) && enabled != (action != "disable") {
            bail!("Otter compute change unconfirmed; check `loom orch otter-status`");
        }
        let code = device["code"].as_str().filter(|s| {
            s.len() <= 80
                && (s.starts_with("orch_") || s.starts_with("otter_"))
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        });
        result.push(
            json!({"hostId":id,"name":name,"enabled":enabled,"online":online,
            "status":status,"version":version,"code":code,"herdr":herdr}),
        );
    }
    if !ids.iter().all(|id| seen.contains(id)) {
        bail!("missing Otter receipt; check `loom orch otter-status`");
    }
    Ok(json!({"packageConfigured":configured, "devices":result}))
}

pub(super) fn run(
    options: &CliOptions,
    action: &str,
    ids: &[&str],
    writer: &mut impl Write,
) -> Result<()> {
    let body = match action {
        "status" if ids.is_empty() => None,
        "enable" | "disable" | "update"
            if (1..=127).contains(&ids.len())
                && ids.iter().all(|id| valid_id(id))
                && ids.iter().collect::<BTreeSet<_>>().len() == ids.len() =>
        {
            Some(json!({"action":action, "deviceIds":ids}))
        }
        _ => bail!("invalid Otter compute command or device IDs; see loom --help"),
    };
    let reply = http_request(
        &options.daemon_url,
        "/v1/orch-uplink/otter-compute",
        options.daemon_token.as_deref(),
        body.as_ref(),
    )?;
    let view = public_view(&serde_json::from_str(&reply)?, action, ids)?;
    writeln!(writer, "{view}")?;
    Ok(())
}

#[cfg(test)]
mod tests;
