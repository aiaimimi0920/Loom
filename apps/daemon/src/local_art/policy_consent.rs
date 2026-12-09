//! Administrator consent for one immutable, verified Local Art on one paired device.
use super::*;

pub(super) const PREVIEW: &str = "/v1/art/local/approvals/preview";
pub(super) const CHANGE: &str = "/v1/art/local/approvals/change";
const APPROVAL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preview {
    art_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    art_id: String,
    art_version: String,
    package_digest: String,
    device_id: String,
    expected_device_public_key: Option<String>,
    expected_revision: u64,
    decision: Decision,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Allow,
    AllowUntilRevoked,
    Revoke,
}

fn verified_scope(
    s: &Services<'_>,
    art: &str,
    (version, digest): &(String, String),
) -> LocalResult<(Vec<Permission>, Vec<String>)> {
    let context = "approval-preview";
    // This synthetic grant is never signed or returned. The resolver validates the full
    // declared scope against the same contract used for prepare.
    let grant = Grant {
        protocol_version: PROTOCOL.into(),
        grant_id: context.into(),
        binding: Binding {
            origin: "https://localhost".into(),
            request_id: context.into(),
            device_id: context.into(),
            workspace_id: context.into(),
            instance_id: context.into(),
            generation: 1,
            art_id: art.into(),
            art_version: version.clone(),
            package_digest: digest.clone(),
            sdk_version: SDK.into(),
        },
        execution_owner: "otter".into(),
        result_owner: "otter_workspace".into(),
        permissions: vec![],
        services: vec![],
        issued_at_ms: 1,
        expires_at_ms: 2,
        offline_until_ms: 0,
        source: Source {
            resource_id: format!("sha256:{}", "0".repeat(64)),
            digest: "0".repeat(64),
            size: 1,
        },
    };
    let _admission = s.tasks.enter_preparation()?;
    let loaded = source::resolve_scoped(s, &grant, true)?;
    for entry in &loaded.resources {
        source_resources::read(s, &loaded.directory, entry)?;
    }
    Ok((loaded.declared_permissions, loaded.declared_services))
}

fn still_active(s: &Services<'_>, art: &str, identity: &(String, String)) -> LocalResult<()> {
    if describe::identity(s, art).ok().as_ref() != Some(identity) {
        return Err(fail(409, "local_art_package_changed"));
    }
    Ok(())
}

fn preview(s: &Services<'_>, request: &ParsedHttpRequest) -> LocalResult<Value> {
    let input: Preview = parse(&request.body)?;
    let active = describe::identity(s, &input.art_id)?;
    let (permissions, services) = verified_scope(s, &input.art_id, &active)?;
    let _lock = policy::LOCK
        .lock()
        .map_err(|_| fail(503, "local_art_policy_unavailable"))?;
    still_active(s, &input.art_id, &active)?;
    let document = policy::load_unlocked(s.root)?;
    let approvals: Vec<_> = document
        .approvals
        .into_iter()
        .filter(|row| {
            row.art_id == input.art_id
                && row.art_version == active.0
                && row.package_digest == active.1
        })
        .collect();
    Ok(json!({
        "revision": document.revision, "artId": input.art_id,
        "artVersion": active.0, "packageDigest": active.1,
        "permissions": permissions, "services": services,
        "approvalDurationMs": APPROVAL_MS, "supportsPermanentApproval": true,
        "approvals": approvals,
    }))
}

fn change(s: &Services<'_>, request: &ParsedHttpRequest) -> LocalResult<Value> {
    let input: Change = parse(&request.body)?;
    let identity = (input.art_version, input.package_digest);
    let scope = match input.decision {
        Decision::Allow | Decision::AllowUntilRevoked => {
            still_active(s, &input.art_id, &identity)?;
            Some(verified_scope(s, &input.art_id, &identity)?)
        }
        Decision::Revoke => None, // Revocation also works after upgrade, disable, or unpair.
    };
    let _lock = policy::LOCK
        .lock()
        .map_err(|_| fail(503, "local_art_policy_unavailable"))?;
    let mut document = policy::load_unlocked(s.root)?;
    if input.expected_revision != document.revision {
        return Err(fail(409, "local_art_policy_conflict"));
    }
    let before = document.approvals.len();
    document.approvals.retain(|row| {
        row.device_id != input.device_id
            || row.art_id != input.art_id
            || row.art_version != identity.0
            || row.package_digest != identity.1
    });
    if let Some((permissions, services)) = scope {
        still_active(s, &input.art_id, &identity)?;
        let devices = s
            .devices
            .lock()
            .map_err(|_| fail(503, "device_registry_unavailable"))?;
        let public_key = devices
            .devices
            .get(&input.device_id)
            .filter(|d| !d.is_local && d.enabled && d.approval == "approved")
            .and_then(|d| d.public_key.as_ref())
            .ok_or_else(|| fail(403, "local_art_device_not_paired"))?;
        if input.expected_device_public_key.as_ref() != Some(public_key) {
            return Err(fail(409, "local_art_device_changed"));
        }
        let now = unix_time_millis();
        document.approvals.retain(|row| row.valid_until_ms > now);
        document.approvals.push(policy::Approval {
            device_id: input.device_id,
            device_public_key: Some(public_key.clone()),
            art_id: input.art_id,
            art_version: identity.0,
            package_digest: identity.1,
            permissions,
            services,
            valid_until_ms: if matches!(input.decision, Decision::AllowUntilRevoked) {
                policy::UNTIL_REVOKED_MS
            } else {
                now.saturating_add(APPROVAL_MS)
            },
            offline_ttl_ms: 0,
        });
        policy::save_unlocked(s.root, &mut document)?;
    } else if before != document.approvals.len() {
        policy::save_unlocked(s.root, &mut document)?;
    }
    Ok(json!({"revision": document.revision}))
}

pub(super) fn handle(
    request: &ParsedHttpRequest,
    path: &str,
    s: &Services<'_>,
) -> LocalResult<Value> {
    if request.method != "POST" {
        return Err(fail(405, "local_art_method_not_allowed"));
    }
    if path == PREVIEW {
        preview(s, request)
    } else {
        change(s, request)
    }
}
