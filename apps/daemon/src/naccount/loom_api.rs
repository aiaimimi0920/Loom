use super::{error, refresh, store::Store, transport, Result, ISSUER, LOCK};
use serde_json::Value;
use std::{io::Read, path::Path};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ActiveSession {
    pub issuer: String,
    pub client_id: String,
    pub principal: String,
}

fn parse_loopback_origin(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Some(url.origin().ascii_serialization())
    } else {
        None
    }
}

pub(crate) fn active_issuer() -> String {
    std::env::var("LOOM_TEST_NACCOUNT_ISSUER")
        .ok()
        .and_then(|raw| parse_loopback_origin(&raw))
        .unwrap_or_else(|| ISSUER.to_owned())
}

pub(crate) fn is_loopback_issuer_active() -> bool {
    active_issuer() != ISSUER
}

pub(crate) fn expected_callback_origin() -> String {
    if is_loopback_issuer_active() {
        if let Ok(raw) = std::env::var("LOOM_TEST_NACCOUNT_CALLBACK_ORIGIN") {
            if let Some(origin) = parse_loopback_origin(&raw) {
                return origin;
            }
        }
    }
    "http://127.0.0.1:8765".to_owned()
}

pub(crate) fn active_callback_url() -> String {
    format!("{}/v1/naccount/callback", expected_callback_origin())
}

pub(crate) fn current_session(root: &Path) -> Result<Option<ActiveSession>> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    Ok(Store::new(root)
        .read()?
        .filter(|a| !a.access_token.is_empty() && !a.principal.is_empty())
        .map(|a| ActiveSession {
            issuer: a.issuer,
            client_id: a.client_id,
            principal: a.principal,
        }))
}

fn send_loom_request(
    issuer: &str,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Value> {
    if !path.starts_with("/api/loom/v1/") && path != "/api/orch/v1/loom-uplink" {
        return Err(error(400, "loom_enrollment_invalid"));
    }
    let http = transport::client()?;
    let url = format!("{issuer}{path}");
    let builder = match method {
        "GET" => http.get(url),
        "POST" => http.post(url),
        "DELETE" => http.delete(url),
        _ => return Err(error(400, "loom_enrollment_invalid")),
    }
    .bearer_auth(token);
    let builder = if let Some(payload) = body {
        builder.json(payload)
    } else {
        builder
    };
    let response = builder
        .send()
        .map_err(|_| error(503, "naccount_network_unavailable"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(match status {
            400 => error(400, "loom_enrollment_input_invalid"),
            401 => error(401, "naccount_login_required"),
            403 => error(403, "loom_enrollment_actor_denied"),
            404 => error(404, "loom_binding_not_found"),
            409 => error(409, "loom_binding_conflict"),
            _ => error(503, "naccount_request_rejected"),
        });
    }
    let mut bytes = Vec::new();
    response
        .take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|_| error(503, "naccount_network_unavailable"))?;
    if bytes.len() > 65_536 {
        return Err(error(502, "naccount_response_invalid"));
    }
    serde_json::from_slice(&bytes).map_err(|_| error(502, "naccount_response_invalid"))
}

pub(crate) fn loom_call<F>(
    root: &Path,
    method: &str,
    path: &str,
    build_body: F,
) -> Result<(ActiveSession, Value)>
where
    F: FnOnce(&ActiveSession) -> Result<Option<Value>>,
{
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    let store = Store::new(root);
    let mut a = store.read()?.ok_or(error(401, "naccount_signed_out"))?;
    if a.access_token.is_empty() || a.principal.is_empty() {
        return Err(error(401, "naccount_signed_out"));
    }
    let session = ActiveSession {
        issuer: a.issuer.clone(),
        client_id: a.client_id.clone(),
        principal: a.principal.clone(),
    };
    let body = build_body(&session)?;
    match send_loom_request(
        &session.issuer,
        method,
        path,
        &a.access_token,
        body.as_ref(),
    ) {
        Ok(value) => Ok((session, value)),
        Err(first) if first.status == 401 && !a.refresh_token.is_empty() => {
            let refreshed = refresh(&mut a);
            if refreshed.as_ref().is_err_and(|e| e.status == 401) {
                store.clear()?;
                return Err(error(401, "naccount_signed_out"));
            }
            refreshed?;
            if a.principal != session.principal {
                store.clear()?;
                return Err(error(401, "naccount_identity_changed"));
            }
            store.save(&a)?;
            let value = send_loom_request(
                &session.issuer,
                method,
                path,
                &a.access_token,
                body.as_ref(),
            )?;
            Ok((session, value))
        }
        Err(err) => Err(err),
    }
}
