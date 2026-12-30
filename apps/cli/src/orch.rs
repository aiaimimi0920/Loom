use super::*;
use serde_json::json;

mod otter;

fn devices(options: &CliOptions) -> Result<Vec<Value>> {
    let body = http_get(
        &options.daemon_url,
        "/v1/devices/hierarchy",
        options.daemon_token.as_deref(),
    )?;
    let data: Value = serde_json::from_str(&body)?;
    let mut rows = Vec::new();
    for h in data["hosts"].as_array().context("invalid device list")? {
        let otter = h["apps"]
            .as_array()
            .and_then(|apps| apps.iter().find(|a| a["appId"] == "otter"));
        let local = h["isLocal"].as_bool().context("invalid device scope")?;
        if !local && otter.is_none() {
            continue;
        }
        rows.push(
            json!({"hostId":h["hostId"].as_str().context("invalid host ID")?,
            "name":h["name"],"isLocal":local,"enabled":h["enabled"],"online":h["online"],
            "otterConnected":otter.map(|a| &a["connected"])}),
        );
    }
    Ok(rows)
}

pub(super) fn run(options: &CliOptions, command: &[&str], writer: &mut impl Write) -> Result<()> {
    let host = parse_http_url(&options.daemon_url)?.host;
    if !host.eq_ignore_ascii_case("localhost")
        && !host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    {
        bail!("orch requires a local Loom daemon");
    }
    let (action, body) = match command {
        [name, ids @ ..] if name.starts_with("otter-") => {
            return otter::run(options, &name[6..], ids, writer);
        }
        ["devices"] => {
            writeln!(writer, "{}", Value::Array(devices(options)?))?;
            return Ok(());
        }
        ["status"] => ("status", None),
        ["compute-status"] => ("compute-status", None),
        ["enable", root] => ("compute-enable", Some(json!({"projectsRoot":root}))),
        ["enable", root, "--herdr-config", path] => (
            "compute-enable",
            Some(json!({"projectsRoot":root,"herdrConfig":path})),
        ),
        ["update"] => ("compute-update", Some(json!({}))),
        ["disable"] => ("compute-disable", Some(json!({}))),
        ["prepare", platform] => ("compute-prepare", Some(json!({"platform":platform}))),
        ["connect", audience] => ("connect", Some(json!({"audience": audience}))),
        ["disconnect"] => ("disconnect", Some(json!({}))),
        ["unshare-all"] => ("publish", Some(json!({"sharedDeviceIds":[]}))),
        ["share", ids @ ..] if !ids.is_empty() => {
            let available = devices(options)?;
            if !ids.iter().all(|id| {
                available
                    .iter()
                    .any(|h| h["isLocal"] == false && h["hostId"] == *id)
            }) {
                bail!("unknown Otter device; check `loom orch devices`");
            }
            ("publish", Some(json!({"sharedDeviceIds":ids})))
        }
        _ => bail!("invalid orch command; see loom --help"),
    };
    let response = http_request(
        &options.daemon_url,
        &format!("/v1/orch-uplink/{action}"),
        options.daemon_token.as_deref(),
        body.as_ref(),
    )?;
    let data: Value = serde_json::from_str(&response)?;
    let mut result = json!({"status":data["status"].as_str().context("invalid uplink response")?});
    for key in [
        "loomId",
        "workspace",
        "audience",
        "wsConnected",
        "lastConfirmedRevision",
        "catalogRevision",
        "sharedDeviceIds",
        "hostCount",
        "haltedReason",
        "nodeId",
        "version",
        "platform",
        "localPlatform",
        "packageConfigured",
        "cacheHit",
        "herdr",
        "canUpdate",
        "updateStatus",
        "updateError",
        "code",
    ] {
        if !data[key].is_null() {
            result[key] = data[key].clone();
        }
    }
    writeln!(writer, "{result}")?;
    Ok(())
}
