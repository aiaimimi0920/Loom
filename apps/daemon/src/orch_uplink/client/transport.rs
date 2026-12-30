use super::{err, validate_audience, UplinkResult};
use loom_security::network::{secure_client, OutboundPolicy};
use reqwest::{blocking::Client, Method, Url};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};

pub(crate) struct OrchClient {
    origin: Url,
    http: Client,
}

impl OrchClient {
    pub(crate) fn into_http(self) -> Client {
        self.http
    }

    fn endpoint(&self, raw: &str) -> UplinkResult<Url> {
        let invalid = || err(400, "orch_uplink_endpoint_invalid");
        let url = Url::parse(raw).map_err(|_| invalid())?;
        if url.origin() != self.origin.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid());
        }
        Ok(url)
    }
}

pub(crate) fn orch_http_client(audience: &str) -> UplinkResult<OrchClient> {
    // Receipts and retries may originate from persisted state, not a fresh enrollment.
    let canonical = validate_audience(audience)?;
    if canonical != audience {
        return Err(err(400, "orch_uplink_audience_invalid"));
    }
    let origin = Url::parse(&canonical).map_err(|_| err(400, "orch_uplink_audience_invalid"))?;
    let http = secure_client(
        "Loom-OrchUplink/1",
        Duration::from_secs(10),
        OutboundPolicy {
            allow_http_loopback: origin.scheme() == "http",
            max_redirects: 0,
            ..OutboundPolicy::default()
        },
    )
    .map_err(|_| err(503, "orch_uplink_network_unavailable"))?;
    Ok(OrchClient { origin, http })
}

pub(crate) fn send_orch_json(
    client: &OrchClient,
    method: &str,
    url: &str,
    raw_body: String,
) -> UplinkResult<(u16, Value)> {
    let method = match method {
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        _ => return Err(err(400, "orch_uplink_method_invalid")),
    };
    let endpoint = client.endpoint(url)?;
    let response = client
        .http
        .request(method, endpoint)
        .header("Content-Type", "application/json")
        .body(raw_body)
        .send()
        .map_err(|_| err(503, "orch_uplink_transport_unconfirmed"))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    response
        .take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|_| err(503, "orch_uplink_transport_unconfirmed"))?;
    if bytes.len() > 65_536 {
        return Err(err(502, "orch_uplink_response_invalid"));
    }
    let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|_| json!({}));
    Ok((status, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_origin_must_be_canonical_and_secure() {
        for raw in [
            "http://orch.example.org",
            "http://127.0.0.1:0",
            "https://127.0.0.1",
            "https://orch.example.org/path",
            "https://orch.example.org/",
        ] {
            assert!(orch_http_client(raw).is_err(), "{raw}");
        }
        let local = orch_http_client("http://127.0.0.1:9123").unwrap();
        assert!(local
            .endpoint("http://127.0.0.1:9123/v1/loom/enroll")
            .is_ok());
        assert!(local
            .endpoint("http://127.0.0.1:9124/v1/loom/enroll")
            .is_err());
    }

    #[test]
    fn signed_json_is_bound_to_the_exact_origin_before_io() {
        let client = orch_http_client("https://orch.example.org").unwrap();
        assert!(client
            .endpoint("https://orch.example.org/v1/loom/connect")
            .is_ok());
        for target in [
            "http://orch.example.org/v1",
            "https://orch.example.org.other.test/v1",
            "https://orch.example.org:8443/v1",
            "https://name@orch.example.org/v1",
            "https://orch.example.org/v1?q",
            "https://orch.example.org/v1#f",
        ] {
            for method in ["POST", "PUT"] {
                let failure = send_orch_json(&client, method, target, "{}".into()).unwrap_err();
                assert_eq!(failure.code, "orch_uplink_endpoint_invalid");
            }
        }
    }
}
