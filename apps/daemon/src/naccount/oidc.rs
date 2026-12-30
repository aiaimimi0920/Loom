//! Discovery and signed ID-token validation for Loom's single trusted issuer.
#[cfg(test)]
use super::ISSUER;
use super::{active_issuer, error, now, transport, Result};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::Value;

#[cfg(test)]
#[path = "oidc_tests.rs"]
mod tests;

fn invalid() -> super::Error {
    error(502, "naccount_response_invalid")
}

pub(super) struct Provider {
    pub token: String,
    pub userinfo: String,
    pub jwks: String,
    pub revoke: String,
}

pub(super) fn get(url: &str) -> Result<Value> {
    transport::json(
        transport::client()?
            .get(url)
            .send()
            .map_err(|_| error(503, "naccount_network_unavailable"))?,
    )
}

impl Provider {
    pub fn discover() -> Result<Self> {
        let issuer = active_issuer();
        Self::parse_for(
            &issuer,
            &get(&format!("{issuer}/.well-known/openid-configuration"))?,
        )
    }

    #[cfg(test)]
    fn parse(doc: &Value) -> Result<Self> {
        Self::parse_for(ISSUER, doc)
    }

    fn parse_for(issuer: &str, doc: &Value) -> Result<Self> {
        let endpoint = |key: &str| -> Result<String> {
            let raw = doc[key].as_str().ok_or_else(invalid)?;
            let url = reqwest::Url::parse(raw).map_err(|_| invalid())?;
            if url.origin().ascii_serialization() != issuer
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
                || url.query().is_some()
            {
                return Err(invalid());
            }
            Ok(url.into())
        };
        let supports = |key: &str, value: &str| {
            doc[key]
                .as_array()
                .is_some_and(|values| values.iter().any(|v| v == value))
        };
        if doc["issuer"].as_str() != Some(issuer)
            || endpoint("authorization_endpoint")? != format!("{issuer}/oauth2/v1/authorize")
            || !supports("code_challenge_methods_supported", "S256")
            || !supports("token_endpoint_auth_methods_supported", "none")
            || !supports("id_token_signing_alg_values_supported", "RS256")
        {
            return Err(invalid());
        }
        endpoint("end_session_endpoint")?;
        Ok(Self {
            token: endpoint("token_endpoint")?,
            userinfo: endpoint("userinfo_endpoint")?,
            revoke: endpoint("revocation_endpoint")?,
            jwks: endpoint("jwks_uri")?,
        })
    }
}

#[derive(Clone, Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    iat: u64,
    exp: u64,
    #[serde(default)]
    azp: Option<String>,
}

pub(super) fn verified_subject(jwt: &str, client_id: &str, keys: &Value) -> Result<String> {
    let header = decode_header(jwt).map_err(|_| invalid())?;
    let kid = header
        .kid
        .filter(|kid| !kid.is_empty())
        .ok_or_else(invalid)?;
    if header.alg != Algorithm::RS256 {
        return Err(invalid());
    }
    let mut matching = keys["keys"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|key| key["kid"] == kid);
    let key = matching.next().ok_or_else(invalid)?;
    if matching.next().is_some()
        || key["kty"] != "RSA"
        || key.get("alg").is_some_and(|v| v != "RS256")
        || key.get("use").is_some_and(|v| v != "sig")
    {
        return Err(invalid());
    }
    let key = DecodingKey::from_rsa_components(
        key["n"].as_str().ok_or_else(invalid)?,
        key["e"].as_str().ok_or_else(invalid)?,
    )
    .map_err(|_| invalid())?;
    let issuer = active_issuer();
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.set_audience(&[client_id]);
    validation.set_issuer(&[issuer.as_str()]);
    validation.leeway = 0;
    let claims = decode::<Claims>(jwt, &key, &validation)
        .map_err(|_| invalid())?
        .claims;
    let time = now();
    if claims.iss != issuer
        || claims.sub.trim().is_empty()
        || claims.sub.len() > 200
        || claims.iat > time
        || claims.exp <= time
        || claims.exp <= claims.iat
        || claims.azp.as_deref().is_some_and(|v| v != client_id)
    {
        return Err(invalid());
    }
    Ok(claims.sub)
}
