use super::*;
use serde_json::json;

#[test]
#[ignore = "read-only production preflight; run explicitly with network access"]
fn naccount_public_discovery_and_jwks() {
    let provider = Provider::discover().unwrap();
    assert!(get(&provider.jwks).unwrap()["keys"]
        .as_array()
        .unwrap()
        .iter()
        .any(|key| key["kty"] == "RSA"
            && key["alg"] == "RS256"
            && key["kid"].is_string()
            && DecodingKey::from_rsa_components(
                key["n"].as_str().unwrap(),
                key["e"].as_str().unwrap()
            )
            .is_ok()));
}

#[test]
fn naccount_signed_token_requires_matching_key_issuer_audience_and_subject_claims() {
    // Offline signatures made with a disposable test-only key; no private key is retained.
    let fixture: Value = serde_json::from_str(include_str!("oidc_vectors.json")).unwrap();
    let keys = &fixture["jwks"];
    let valid = fixture["valid"].as_str().unwrap();
    assert_eq!(
        verified_subject(valid, "loom-test", keys).unwrap(),
        "test-user"
    );
    assert!(verified_subject(valid, "wrong-client", keys).is_err());
    for token in fixture["invalid"].as_array().unwrap() {
        assert!(verified_subject(token.as_str().unwrap(), "loom-test", keys).is_err());
    }
    let duplicate = json!({"keys":[keys["keys"][0], keys["keys"][0]]});
    assert!(verified_subject(valid, "loom-test", &duplicate).is_err());
    let mut broken = valid.as_bytes().to_vec();
    let signature = valid.rfind('.').unwrap() + 1;
    broken[signature] = if broken[signature] == b'A' {
        b'B'
    } else {
        b'A'
    };
    assert!(verified_subject(std::str::from_utf8(&broken).unwrap(), "loom-test", keys).is_err());
}

#[test]
fn naccount_discovery_rejects_foreign_endpoints_and_missing_public_client_support() {
    let doc = json!({"issuer": ISSUER, "authorization_endpoint":format!("{ISSUER}/oauth2/v1/authorize"),
        "token_endpoint":format!("{ISSUER}/token"),"userinfo_endpoint":format!("{ISSUER}/userinfo"),
        "jwks_uri":format!("{ISSUER}/keys"),"revocation_endpoint":format!("{ISSUER}/revoke"),
        "end_session_endpoint":format!("{ISSUER}/logout"),"code_challenge_methods_supported":["S256"],
        "token_endpoint_auth_methods_supported":["none"],"id_token_signing_alg_values_supported":["RS256"]});
    assert!(Provider::parse(&doc).is_ok());
    for field in [
        "issuer",
        "authorization_endpoint",
        "token_endpoint",
        "userinfo_endpoint",
        "jwks_uri",
        "revocation_endpoint",
        "end_session_endpoint",
    ] {
        let mut bad = doc.clone();
        bad[field] = json!("https://account.aiaimimi.com/");
        assert!(Provider::parse(&bad).is_err());
    }
    let mut bad = doc;
    bad["token_endpoint_auth_methods_supported"] = json!(["client_secret_basic"]);
    assert!(Provider::parse(&bad).is_err());
}
