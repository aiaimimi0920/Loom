use super::{active_issuer, error, is_loopback_issuer_active, Result};
use loom_security::network::{secure_client, OutboundPolicy};
use reqwest::blocking::{Client, Response};
use serde_json::Value;
use std::{io::Read, time::Duration};

pub(super) fn client() -> Result<Client> {
    secure_client(
        "Loom-NAccount/1",
        Duration::from_secs(10),
        OutboundPolicy {
            allow_http_loopback: is_loopback_issuer_active(),
            allow_private_networks: false,
            allowed_domains: vec![],
            max_redirects: 0,
        },
    )
    .map_err(|_| error(503, "naccount_network_unavailable"))
}
pub(super) fn json(response: Response) -> Result<Value> {
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(error(
            if status == 400 || status == 401 {
                401
            } else {
                503
            },
            "naccount_request_rejected",
        ));
    }
    let mut bytes = Vec::new();
    response
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| error(503, "naccount_network_unavailable"))?;
    if bytes.len() > 65536 {
        return Err(error(502, "naccount_response_invalid"));
    }
    serde_json::from_slice(&bytes).map_err(|_| error(502, "naccount_response_invalid"))
}
pub(super) fn token(url: &str, params: &[(&str, &str)]) -> Result<Value> {
    json(
        client()?
            .post(url)
            .form(params)
            .send()
            .map_err(|_| error(503, "naccount_network_unavailable"))?,
    )
}
pub(super) fn profile(url: &str, token: &str) -> Result<Value> {
    json(
        client()?
            .get(url)
            .bearer_auth(token)
            .send()
            .map_err(|_| error(503, "naccount_network_unavailable"))?,
    )
}
pub(super) fn revoke(client_id: &str, refresh: &str) -> bool {
    let Ok(client) = client() else {
        return false;
    };
    let Ok(provider) = super::oidc::Provider::discover() else {
        return false;
    };
    client
        .post(provider.revoke)
        .basic_auth(client_id, Some(""))
        .form(&[("token", refresh), ("token_type_hint", "refresh_token")])
        .send()
        .is_ok_and(|response| response.status().is_success())
}

pub(super) fn vault_request(
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Value> {
    if !path.starts_with("/api/vault/v1/") {
        return Err(error(400, "hosted_account_invalid"));
    }
    let http = client()?;
    let url = format!("{}{path}", active_issuer());
    let builder = match method {
        "GET" => http.get(url),
        "POST" => http.post(url),
        "PUT" => http.put(url),
        "DELETE" => http.delete(url),
        _ => return Err(error(400, "hosted_account_invalid")),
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
            401 => error(401, "naccount_login_required"),
            403 => error(403, "naccount_login_required"),
            404 => error(404, "hosted_account_not_found"),
            409 => error(409, "hosted_account_conflict"),
            400 => error(400, "hosted_account_invalid"),
            _ => error(503, "naccount_request_rejected"),
        });
    }
    let mut bytes = Vec::new();
    response
        .take(131_073)
        .read_to_end(&mut bytes)
        .map_err(|_| error(503, "naccount_network_unavailable"))?;
    if bytes.len() > 131_072 {
        return Err(error(502, "naccount_response_invalid"));
    }
    serde_json::from_slice(&bytes).map_err(|_| error(502, "naccount_response_invalid"))
}
