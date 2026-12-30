use super::*;

#[cfg(windows)]
#[test]
fn naccount_cutover_and_denied_callback_never_reuse_credentials() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(root.path());
    let mut a = Account {
        state: random(),
        verifier: random(),
        client_id: "fixture".into(),
        started: now(),
        ..Default::default()
    };
    store.save(&a).unwrap();
    assert!(store.read().unwrap().is_none());
    a.issuer = ISSUER.into();
    store.save(&a).unwrap();
    assert_eq!(
        callback(
            root.path(),
            "/v1/naccount/callback?error=denied&state=wrong"
        )
        .unwrap_err()
        .status,
        400
    );
    assert!(store.read().unwrap().is_some());
    let denied = format!("/v1/naccount/callback?error=denied&state={}", a.state);
    assert_eq!(
        callback(root.path(), &denied).unwrap_err().code,
        "naccount_authorization_denied"
    );
    assert_eq!(callback(root.path(), &denied).unwrap_err().status, 400);
    assert!(store.read().unwrap().is_none());
}

#[test]
fn naccount_pkce_and_callback_contract() {
    let a = Account {
        client_id: "loom".into(),
        state: random(),
        verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into(),
        started: 100,
        ..Default::default()
    };
    let url = reqwest::Url::parse(&authorization(&a)).unwrap();
    assert_eq!(url.origin().ascii_serialization(), ISSUER);
    assert_eq!(url.path(), "/oauth2/v1/authorize");
    for (name, expected) in [
        ("redirect_uri", CALLBACK),
        ("client_id", "loom"),
        ("response_type", "code"),
        ("state", a.state.as_str()),
        ("code_challenge_method", "S256"),
        (
            "code_challenge",
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        ),
        ("scope", "openid profile offline_access"),
    ] {
        let values: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value)
            .collect();
        assert_eq!(values, [expected], "{name}");
    }
    let mut bind_account = a.clone();
    bind_account.loom_bind = true;
    let bind_url = reqwest::Url::parse(&authorization(&bind_account)).unwrap();
    let bind_scopes: Vec<_> = bind_url
        .query_pairs()
        .filter(|(key, _)| key == "scope")
        .map(|(_, value)| value)
        .collect();
    assert_eq!(bind_scopes, ["openid profile offline_access loom.bind"]);
    assert!(!url.as_str().contains(&a.verifier));
    let path = format!("/v1/naccount/callback?state={}&code=one", a.state);
    assert_eq!(
        callback_code(&path, &a, 101).unwrap().as_deref(),
        Some("one")
    );
    let denial = format!(
        "/v1/naccount/callback?state={}&error=access_denied",
        a.state
    );
    assert_eq!(callback_code(&denial, &a, 101).unwrap(), None);
    assert!(callback_code(&format!("{denial}&code=x"), &a, 101).is_err());
    assert!(callback_code(&format!("{denial}&error=y"), &a, 101).is_err());
    assert!(callback_code(&path, &a, 700).is_err());
    assert!(callback_code(&format!("{path}&code=two"), &a, 101).is_err());
    assert!(callback_code("/v1/naccount/callback?state=wrong&code=x", &a, 101).is_err());
    let visible = view(Some(&a)).to_string();
    assert!(!visible.contains(&a.verifier));
}
