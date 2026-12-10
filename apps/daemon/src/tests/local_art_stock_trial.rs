// Explicit opt-in: unchanged trial-signed bundles and real read-only market data.
const OFFICIAL_STOCK_ART: &str = "neuro.official/custom-stock-monitor";

fn stock_trial_fixture() -> (Fixture, Value) {
    let read = |key| {
        let path = PathBuf::from(std::env::var_os(key).expect(key))
            .canonicalize()
            .expect(key);
        assert!(
            path.to_string_lossy().starts_with(r"\\?\C:\"),
            "{key} must be on C:"
        );
        fs::read(&path).expect(key)
    };
    let mut trust: loom_plugin_security::TrustStore =
        serde_json::from_slice(&read("LOOM_STOCK_TRIAL_TRUST")).unwrap();
    assert_eq!(trust.publishers.len(), 1);
    let publisher = &trust.publishers[0];
    assert_eq!(publisher.publisher_id, "neuro.official");
    assert!(!publisher.revoked && publisher.key_id.starts_with("trial-only-"));
    trust.trusted_publishers.clear();
    trust.set_policy(loom_plugin_security::TrustPolicy::RequireTrusted);

    let framework_zip = read("LOOM_STOCK_TRIAL_FRAMEWORK");
    let server_zip = read("LOOM_STOCK_TRIAL_MCP");
    let art_zip = read("LOOM_STOCK_TRIAL_ART");
    let root = unique_temp_dir(&format!("stock-trial-{}", Uuid::new_v4()));
    trust.write_atomic(&root.join("plugin-trust.json")).unwrap();
    let daemon = LoomDaemon::bind(
        DaemonConfig::localhost(0)
            .with_control_plane_root(&root)
            .with_bounded_request_executor(4, 16),
    )
    .unwrap();
    daemon
        .runtime
        .framework_registry
        .install_framework_package_from_zip(&framework_zip)
        .unwrap();
    let (status, body) = install_mcp_server_bytes(
        &server_zip,
        &daemon.runtime.mcp_servers,
        &root,
        &root.join("mcp/servers.json"),
        Some(("neuro.official/stock-api", &semver::Version::new(2, 9, 0))),
    )
    .unwrap();
    assert_eq!(status, 200, "{body}");
    assert!(daemon.runtime.mcp_servers.lock().unwrap()["stock-api"]
        .credential_bindings
        .is_empty());
    loom_tool_registry::install::install_art_from_zip(
        &art_zip,
        &root,
        &daemon.runtime.framework_registry,
        &daemon.runtime.tool_registry,
    )
    .unwrap();

    let metadata = daemon
        .runtime
        .tool_registry
        .get_tool(OFFICIAL_STOCK_ART)
        .unwrap()
        .unwrap()
        .metadata
        .unwrap();
    let execution = &metadata["otterExecution"];
    let f = Fixture::with_installed_scope(
        daemon,
        root,
        OFFICIAL_STOCK_ART,
        execution["permissions"].clone(),
        execution["services"].clone(),
    );
    let evidence = json!({
        "artSha256": sha256_bytes(&art_zip),
        "mcpSha256": sha256_bytes(&server_zip),
        "frameworkSha256": sha256_bytes(&framework_zip),
        "sourceDigest": execution["sourceDigest"],
    });
    (f, evidence)
}

fn stock_trial_consent(f: &Fixture, decision: &str, revision: u64) {
    let binding = &f.request["binding"];
    let (status, body) = admin(
        f.port,
        "POST",
        "/v1/art/local/approvals/change",
        Some(json!({
            "artId": OFFICIAL_STOCK_ART, "artVersion": binding["artVersion"], "packageDigest": binding["packageDigest"],
            "deviceId": f.device, "expectedRevision": revision, "decision": decision,
            "expectedDevicePublicKey": BASE64.encode(f.key.verifying_key().as_bytes())
        })),
    );
    assert_eq!(status, 200, "{body}");
}

fn rotate_stock_trial_device(f: &Fixture) {
    // Keep the pairing key and Art consent. Change only the device's session epoch.
    for enabled in [false, true] {
        let (status, body) = admin(
            f.port,
            "PUT",
            &format!("/v1/devices/{}", f.device),
            Some(json!({
                "name":"Local Art client","kind":"computer","address":"127.0.0.1","enabled":enabled
            })),
        );
        assert_eq!(status, 200, "{body}");
    }
}

fn stock_trial_quote(f: &Fixture, call: &str) -> String {
    let submit = f.scoped_service_submit(
        call, "art-action:stock_refresh",
        json!({"payload":{"code":"SZ000034"},"state":{"code":"SZ000034","period":"minute","intervalSeconds":5}}),
        60_000,
    );
    let (status, body) = f.service("submit", submit.clone());
    assert_eq!(status, 200, "{body}");
    let reply = f.service_final_within(&submit, Duration::from_secs(65));
    assert_eq!(reply["status"], "succeeded", "{reply}");
    let quote = &reply["output"]["outputs"]["quote"];
    assert_eq!(quote["code"], "SZ000034", "{reply}");
    assert!(
        quote["price"].as_f64().is_some_and(|price| price > 0.0),
        "{quote}"
    );
    assert!(reply["output"]["statePatches"]
        .as_array()
        .unwrap()
        .iter()
        .any(|patch| patch["status"] == "ready"));
    let (status, body) = f.service(
        "acknowledge",
        json!({
            "control": Fixture::service_control(&submit), "sequence": reply["sequence"]
        }),
    );
    assert_eq!(status, 200, "{body}");
    submit["owner"]["grantId"].as_str().unwrap().to_owned()
}

#[test]
#[ignore = "requires trial-only signed Art, MCP and framework archives, plus public quote API access"]
fn official_stock_trial_uses_signed_local_art_and_real_quote() {
    let (mut f, evidence) = stock_trial_fixture();
    assert_eq!(f.prepare(f.request.clone()).0, 403);
    stock_trial_consent(&f, "allow", 0);
    let first = stock_trial_quote(&f, "call:public-quote");

    rotate_stock_trial_device(&f);
    f.request["binding"]["instanceId"] = json!("instance:reopened");
    f.request["binding"]["requestId"] = json!("request:reopened");
    let (status, denied) = f.prepare(f.request.clone());
    assert_eq!(
        (status, denied["error"]["code"].as_str()),
        (401, Some("device_session_invalid"))
    );
    let (status, session) = issue_session(f.port, &f.device, &f.key);
    // Never print the successful session response, since it contains the bearer token.
    assert_eq!(status, 201);
    let token = session["token"].as_str().unwrap();
    assert!(f.token != token);
    f.token = token.to_owned();
    let second = stock_trial_quote(&f, "call:reopened-public-quote");
    assert_ne!(first, second);

    stock_trial_consent(&f, "revoke", 1);
    assert_eq!(f.prepare(f.request.clone()).0, 403);
    let retired =
        loom_tool_registry::framework_process::invalidate_persistent_mcp_framework_hosts();
    assert!(retired.drained);
    println!(
        "OFFICIAL_STOCK_ART {} MCP {} FRAMEWORK {} oldSessionRejected=true freshExecutionGrant=true realQuoteAfterReissue=true",
        evidence["artSha256"].as_str().unwrap(),
        evidence["mcpSha256"].as_str().unwrap(),
        evidence["frameworkSha256"].as_str().unwrap(),
    );
}
