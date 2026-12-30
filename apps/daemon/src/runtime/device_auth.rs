// Device input validation, session authentication, and attachment authorization.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedDeviceInput {
    name: String,
    kind: ManagedDeviceKind,
    address: String,
    #[serde(default)]
    public_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedDeviceUpdate {
    name: String,
    kind: ManagedDeviceKind,
    address: String,
    enabled: bool,
}

fn validate_device_auth_identifier(
    label: &str,
    value: &str,
) -> std::result::Result<(), DeviceAuthError> {
    if value.is_empty()
        || value.len() > 160
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:/-".contains(&byte))
    {
        return Err(DeviceAuthError::new(
            400,
            "device_auth_invalid",
            format!("{label} is not a valid protocol identifier"),
        ));
    }
    Ok(())
}

fn validate_device_auth_nonce(nonce: &str) -> std::result::Result<(), DeviceAuthError> {
    if nonce.len() < 16
        || nonce.len() > 160
        || !nonce
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(DeviceAuthError::new(
            400,
            "device_nonce_invalid",
            "device request nonce must be 16 to 160 URL-safe characters",
        ));
    }
    Ok(())
}

fn decode_device_public_key(encoded: &str) -> std::result::Result<VerifyingKey, DeviceAuthError> {
    let bytes = BASE64.decode(encoded.trim()).map_err(|_| {
        DeviceAuthError::new(
            400,
            "device_public_key_invalid",
            "device public key is not valid Base64",
        )
    })?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|_| {
        DeviceAuthError::new(
            400,
            "device_public_key_invalid",
            "device public key must contain 32 Ed25519 bytes",
        )
    })?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| {
        DeviceAuthError::new(
            400,
            "device_public_key_invalid",
            "device public key is not a valid Ed25519 key",
        )
    })
}

fn device_public_key_fingerprint(encoded: &str) -> std::result::Result<String, DeviceAuthError> {
    let key = decode_device_public_key(encoded)?;
    Ok(format!("sha256:{}", sha256_bytes(key.as_bytes())))
}

fn is_public_device_auth_route(method: &str, path: &str) -> bool {
    path == "/health"
        || (method == "GET" && path == "/v1/otter/identity")
        || (method == "POST"
            && matches!(
                path,
                "/v1/otter/connections/request"
                    | "/v1/otter/connections/status"
                    | "/v1/otter/connections/cancel"
            ))
        || (method == "POST"
            && matches!(
                path,
                "/v1/devices/requests" | "/v1/device-sessions/challenges" | "/v1/device-sessions"
            ))
}

fn device_session_route_allowed(method: &str, path: &str) -> bool {
    if local_art::device_route(method, path) || ai_models::images::device_route(method, path) {
        return true;
    }
    if method == "POST"
        && matches!(
            path,
            "/v1/otter/connections/activate"
                | "/v1/otter/connections/disconnect"
                | "/v1/otter/locale-report"
                | crate::orch_uplink::OTTER_COMPUTE
                | "/v1/otter/shortcut-report"
                | otter_pin_interaction::REPORT
                | otter_visual_wire::ROUTE
                | "/v1/otter/watermark-report"
                | "/v1/otter/relay/register"
                | "/v1/otter/relay/results"
        )
    {
        return true;
    }
    if method == "POST"
        && (PROJECTION_ROUTES.contains(&path) || PROJECTION_V2_ROUTES.contains(&path))
    {
        return true;
    }
    if wall_device_route_allowed(method, path) {
        return true;
    }
    if method == "POST" && path == "/v1/otter-sync/history/archive"
        || (method == "POST" && path == "/v1/cloud-relay/projection/send")
        || (method == "POST"
            && path_id_with_suffix(path, "/v1/otter-sync/devices/", "/state").is_some())
        || (method == "POST"
            && path_id_with_suffix(path, "/v1/otter-sync/devices/", "/canvas").is_some())
    {
        return true;
    }
    if method == "GET" {
        return path == "/v1/otter/connection-info"
            || path == "/v1/otter/relay/pending"
            || path == "/v1/otter-sync/devices"
            || path == "/v1/otter-sync/history"
            || path == "/v1/cloud-relay/status"
            || path == "/v1/cloud-relay/projection/inbox"
            || path == "/v1/capabilities"
            || path == "/v1/ai/status"
            || path == "/v1/ai/models"
            || path == "/v1/surfaces/stream"
            || path.starts_with("/v1/surfaces/resources/")
            || path == "/v1/live/sessions"
            || path.starts_with("/v1/live/sessions/")
            || path == "/v1/hook-bridge/status";
    }
    if method != "POST" {
        return false;
    }
    path == "/v1/ai/chat/completions"
        || path == "/v1/surfaces/actions/cancel"
        || path == "/v1/live/sessions"
        || path.starts_with("/v1/live/sessions/")
        || path == "/v1/surfaces/attach"
        || path == "/v1/surfaces/confirmations/decision"
        || path_id_with_suffix(path, "/v1/surfaces/instances/", "/attachments").is_some()
        || path_id_with_suffix(path, "/v1/surfaces/instances/", "/events").is_some()
        || path_id_with_suffix(path, "/v1/surfaces/instances/", "/lifecycle").is_some()
}

fn authenticate_http_device_session(
    request: &ParsedHttpRequest,
    device_registry: &SharedDeviceRegistryStore,
) -> std::result::Result<Option<String>, DeviceAuthError> {
    let Some(token) = request.authorization_credential("Device") else {
        return Ok(None);
    };
    let nonce = request.header("X-Loom-Device-Nonce").ok_or_else(|| {
        DeviceAuthError::new(
            400,
            "device_nonce_missing",
            "authenticated device requests require X-Loom-Device-Nonce",
        )
    })?;
    let device_id = device_registry
        .lock()
        .map_err(|_| {
            DeviceAuthError::new(
                503,
                "device_registry_unavailable",
                "device registry is unavailable",
            )
        })?
        .authenticate_device_session(token, nonce)?;
    Ok(Some(device_id))
}

fn validate_authenticated_device_identity(
    authenticated_device_id: Option<&str>,
    expected_device_id: &str,
) -> std::result::Result<(), DeviceAuthError> {
    if authenticated_device_id.is_some_and(|device_id| device_id != expected_device_id) {
        return Err(DeviceAuthError::new(
            403,
            "device_identity_mismatch",
            "device session cannot act on behalf of another device",
        ));
    }
    Ok(())
}

fn validate_authenticated_surface_attachment(
    authenticated_device_id: Option<&str>,
    instance_id: &str,
    attachment_id: &str,
    surface_instances: &SharedSurfaceInstanceStore,
) -> std::result::Result<(), DeviceAuthError> {
    let Some(authenticated_device_id) = authenticated_device_id else {
        return Ok(());
    };
    let store = surface_instances.lock().map_err(|_| {
        DeviceAuthError::new(
            503,
            "surface_store_unavailable",
            "Surface instance store is unavailable",
        )
    })?;
    let instance = store.get(instance_id).ok_or_else(|| {
        DeviceAuthError::new(
            404,
            "surface_instance_not_found",
            "Surface instance was not found",
        )
    })?;
    let attachment = instance.attachments.get(attachment_id).ok_or_else(|| {
        DeviceAuthError::new(
            404,
            "surface_attachment_not_found",
            "Surface attachment was not found",
        )
    })?;
    if attachment.ephemeral {
        return Err(DeviceAuthError::new(
            403,
            "wall_surface_binding_required",
            "connection-owned Surface views require their wall presenter binding",
        ));
    }
    validate_authenticated_device_identity(
        Some(authenticated_device_id),
        &attachment.descriptor.device_id,
    )
}

fn validate_authenticated_surface_cancellation(
    actor: Option<&str>,
    instance_id: &str,
    request_id: &str,
    instances: &SharedSurfaceInstanceStore,
) -> std::result::Result<(), DeviceAuthError> {
    if actor.is_none() {
        return Ok(());
    }
    let attachment_id = {
        let store = instances.lock().map_err(|_| {
            DeviceAuthError::new(
                503,
                "surface_store_unavailable",
                "Surface store is unavailable",
            )
        })?;
        store.get(instance_id).and_then(|instance| {
            instance
                .pending_events
                .iter()
                .chain(
                    instance
                        .pending_confirmations
                        .values()
                        .map(|pending| &pending.event),
                )
                .find(|event| {
                    instance
                        .event_acks
                        .get(&event.event_id)
                        .is_some_and(|ack| ack.request_id == request_id)
                })
                .map(|event| event.attachment_id.clone())
        })
    };
    if let Some(attachment_id) = attachment_id {
        validate_authenticated_surface_attachment(actor, instance_id, &attachment_id, instances)?;
    }
    Ok(())
}
