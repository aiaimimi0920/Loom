// Loom daemon tests fragment 8; included into the shared crate test module.
#[test]
fn otter_art_rejects_tampered_art_packages_before_execution() {
    let _guard = lock_ignoring_poison(&ENV_LOCK);
    let root = unique_temp_dir("otter-art-package-integrity");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));
    runtime
        .framework_registry
        .install_framework_package_from_zip(&framework_package_zip("process", "1.0.0"))
        .expect("install framework");
    let install = loom_tool_registry::install::install_art_from_zip(
        &art_package_zip("integrity-art", "1.0.0", b"never-executed"),
        &root,
        &runtime.framework_registry,
        &runtime.tool_registry,
    )
    .expect("install Art");
    let payload_path = install.art_dir.join("bin/tool.exe");
    let mut permissions = fs::metadata(&payload_path)
        .expect("payload metadata")
        .permissions();
    permissions.set_readonly(false);
    fs::set_permissions(&payload_path, permissions).expect("unlock installed payload");
    fs::write(&payload_path, b"tampered").expect("tamper installed payload");

    let otter_response = run_otter_bridge_text(
        &runtime,
        &formal_art_execute_request(
            "integrity-request",
            "integrity-node",
            "integrity-art",
            None,
            json!({}),
        ),
    );
    assert!(
        otter_response
            .to_string()
            .contains("integrity verification failed"),
        "unexpected Otter response: {otter_response}"
    );
    let otter_run_id = otter_response["data"]["executionId"]
        .as_str()
        .expect("Otter run id");
    {
        let store = runtime.run_store.lock().expect("run store");
        assert_eq!(
            store.get_run(otter_run_id).unwrap().unwrap()["status"],
            "failed"
        );
        let events = store.get_events(otter_run_id).unwrap().unwrap();
        assert_eq!(events.last().unwrap()["kind"], "external_tool_failed");
    }

    drop(runtime);
    fs::remove_dir_all(&root).ok();
}

#[test]
fn installed_art_resolution_preserves_mutable_registry_state() {
    let root = unique_temp_dir("art-package-enabled-state");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));
    runtime
        .framework_registry
        .install_framework_package_from_zip(&framework_package_zip("process", "1.0.0"))
        .expect("install framework");
    loom_tool_registry::install::install_art_from_zip(
        &art_package_zip("disabled-art", "1.0.0", b"never-executed"),
        &root,
        &runtime.framework_registry,
        &runtime.tool_registry,
    )
    .expect("install Art");

    let mut registered = runtime
        .tool_registry
        .get_tool("disabled-art")
        .expect("read registered Art")
        .expect("registered Art");
    registered.enabled = false;
    registered
        .metadata
        .as_mut()
        .and_then(Value::as_object_mut)
        .expect("registered metadata")
        .insert(
            "artUserSettings".to_owned(),
            json!({ "credentialBindings": { "api_key": "stored-secret" } }),
        );
    let resolved = resolve_registered_tool_package(
        &registered,
        &runtime.tool_registry,
        &runtime.framework_registry,
        &root,
    )
    .expect("resolve immutable Art package");

    assert!(!resolved.enabled);
    assert_eq!(
        resolved
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.pointer("/artUserSettings/credentialBindings/api_key")),
        Some(&Value::String("stored-secret".to_owned()))
    );
    fs::remove_dir_all(&root).ok();
}

#[test]
fn workflow_art_install_registers_its_packaged_definition() {
    let root = unique_temp_dir("workflow-art-package-install");
    let runtime = test_daemon_runtime_from_config(&root, DaemonConfig::localhost(0));
    runtime
        .framework_registry
        .install_framework_package_from_zip(&framework_package_zip("workflow", "1.0.0"))
        .expect("install workflow framework");
    let zip = workflow_art_package_zip("packaged-workflow-art", "packaged-workflow");
    let body = serde_json::to_string(&json!({
        "zipBase64": format!("data:application/zip;base64,{}", BASE64.encode(zip))
    }))
    .expect("install request");

    let (status, response) = install_art(
        &body,
        &runtime.tool_registry,
        &runtime.framework_registry,
        &runtime.workflow_store,
        &root,
        &runtime.hook_bridge,
        &runtime.bundled_art_sha256_allowlist,
    )
    .expect("install workflow Art");

    assert_eq!(status, 200, "body={response}");
    assert_eq!(
        runtime
            .workflow_store
            .load_workflow("packaged-workflow")
            .expect("load packaged workflow"),
        "name: Package Flow\nnodes: []\n"
    );
    drop(runtime);
    fs::remove_dir_all(root).ok();
}

#[test]
fn plugin_trust_routes_add_list_and_revoke_publishers() {
    let root = unique_temp_dir("plugin-trust-routes");
    let registry = FrameworkRegistry::new(&root);
    let public_key = BASE64.encode([7u8; 32]);
    let add_body = serde_json::to_string(&json!({
        "publisherId": "example.vendor",
        "keyId": "example-key",
        "publicKey": public_key,
        "revoked": false
    }))
    .expect("add body");
    let (status, body) = trust_plugin_publisher(&add_body, &registry).expect("trust");
    assert_eq!(status, 200);
    assert!(body.contains("example.vendor"));

    let (status, body) = list_plugin_trust(&registry).expect("list");
    assert_eq!(status, 200);
    assert!(body.contains("example-key"));
    let (status, body) =
        set_plugin_trust_policy(r#"{"policy":"require_trusted"}"#, &registry).expect("set policy");
    assert_eq!(status, 200);
    assert!(body.contains("\"policy\":\"require_trusted\""));
    assert_eq!(
        registry.trust_store().unwrap().policy,
        TrustPolicy::RequireTrusted
    );

    let revoke_body = serde_json::to_string(&json!({
        "publisherId": "example.vendor",
        "keyId": "example-key"
    }))
    .expect("revoke body");
    let (status, body) = revoke_plugin_publisher(&revoke_body, &registry).expect("revoke");
    assert_eq!(status, 200);
    assert!(body.contains("\"revoked\":true"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn plugin_credential_save_and_list_hide_secrets_but_reveal_returns_one() {
    let root = unique_temp_dir("plugin-credential-routes");
    let body = serde_json::to_string(&json!({
        "name": "api_key",
        "value": "top-secret",
        "scope": {
            "frameworkId": "cloud_api",
            "artId": "example-art"
        }
    }))
    .expect("credential body");
    let (status, response) = save_plugin_credential(&body, &root).expect("save");
    assert_eq!(status, 200);
    assert!(!response.contains("top-secret"));
    assert!(response.contains("\"valueType\":\"string\""));

    let (status, response) = list_plugin_credentials(&root).expect("list");
    assert_eq!(status, 200);
    assert!(response.contains("api_key"));
    assert!(response.contains("\"valueType\":\"string\""));
    assert!(!response.contains("top-secret"));

    let delete = serde_json::to_string(&json!({
        "name": "api_key",
        "scope": {
            "frameworkId": "cloud_api",
            "artId": "example-art"
        }
    }))
    .expect("delete body");
    let (status, response) = reveal_plugin_credential(&delete, &root).expect("reveal");
    assert_eq!(status, 200);
    assert!(response.contains("top-secret"));
    let (status, _) = delete_plugin_credential(&delete, &root).expect("delete");
    assert_eq!(status, 200);
    let _ = fs::remove_dir_all(root);
}

// Cloud API authoring accepts object headers and descriptor-array bodies;
// these tests lock their conversion into executable string templates.
struct BlockingAiGateway {
    entered: Arc<(Mutex<bool>, Condvar)>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl AiGatewayService for BlockingAiGateway {
    fn chat_completion(
        &self,
        _request: Value,
    ) -> std::result::Result<AiChatCompletionOutcome, AiGatewayRelayError> {
        let (entered_lock, entered_signal) = &*self.entered;
        *entered_lock.lock().expect("enter AI Gateway") = true;
        entered_signal.notify_all();
        if !wait_for_test_gate(&self.release, CONCURRENCY_GATE_TIMEOUT) {
            return Err(AiGatewayRelayError::InvalidRequest(
                "fixture release timed out".to_owned(),
            ));
        }
        Ok(AiChatCompletionOutcome {
            response: json!({
                "id": "cmpl-fixture",
                "model": "fixture-model",
                "choices": [{"message": {"role": "assistant", "content": "concurrent reply"}}]
            }),
            model: "fixture-model".to_owned(),
            content: "concurrent reply".to_owned(),
            request_id: Some("req-fixture".to_owned()),
        })
    }

    fn list_models(&self) -> std::result::Result<Value, AiGatewayRelayError> {
        Ok(json!({ "object": "list", "data": [] }))
    }

    fn update_config(
        &self,
        _update: AiGatewayConfigUpdate,
        _control_plane_root: &Path,
    ) -> std::result::Result<AiGatewayStatus, AiGatewayRelayError> {
        Ok(self.status())
    }

    fn status(&self) -> AiGatewayStatus {
        AiGatewayStatus {
            mode: "gateway",
            configured: true,
            origin_kind: Some("loopback"),
            base_url: Some("http://127.0.0.1:4200".to_owned()),
            model: Some("fixture-model".to_owned()),
            timeout_seconds: Some(30),
            has_token: false,
        }
    }
}

struct CountingBlockingAiGateway {
    entered: Arc<(Mutex<usize>, Condvar)>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl AiGatewayService for CountingBlockingAiGateway {
    fn chat_completion(
        &self,
        _request: Value,
    ) -> std::result::Result<AiChatCompletionOutcome, AiGatewayRelayError> {
        let (entered_lock, entered_signal) = &*self.entered;
        *entered_lock.lock().expect("count AI Gateway entry") += 1;
        entered_signal.notify_all();
        if !wait_for_test_gate(&self.release, CONCURRENCY_GATE_TIMEOUT) {
            return Err(AiGatewayRelayError::InvalidRequest(
                "fixture release timed out".to_owned(),
            ));
        }
        Ok(AiChatCompletionOutcome {
            response: json!({
                "id": "cmpl-fixture",
                "model": "fixture-model",
                "choices": [{"message": {"role": "assistant", "content": "concurrent reply"}}]
            }),
            model: "fixture-model".to_owned(),
            content: "concurrent reply".to_owned(),
            request_id: Some("req-fixture".to_owned()),
        })
    }

    fn list_models(&self) -> std::result::Result<Value, AiGatewayRelayError> {
        Ok(json!({ "object": "list", "data": [] }))
    }

    fn update_config(
        &self,
        _update: AiGatewayConfigUpdate,
        _control_plane_root: &Path,
    ) -> std::result::Result<AiGatewayStatus, AiGatewayRelayError> {
        Ok(self.status())
    }

    fn status(&self) -> AiGatewayStatus {
        AiGatewayStatus {
            mode: "gateway",
            configured: true,
            origin_kind: Some("loopback"),
            base_url: Some("http://127.0.0.1:4200".to_owned()),
            model: Some("fixture-model".to_owned()),
            timeout_seconds: Some(30),
            has_token: false,
        }
    }
}
