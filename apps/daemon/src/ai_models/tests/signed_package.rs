use std::fs;

use loom_capability_runtime::{CapabilityInvocation, CapabilityRuntimeHost, UserGestureTarget};
use loom_protocol::{CapabilityRuntimeStatus, ExtensionTarget};

use super::*;

const PLUGIN: &str = "neuro.official/text-translation";
const COMMAND: &str = "neuro.official/text-translation.translate";

fn copy_tree(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &path);
        } else {
            assert!(kind.is_file(), "fixture must contain only regular files");
            fs::copy(entry.path(), path).unwrap();
        }
    }
}

fn stage_package(source: &Path, destination: &Path) -> String {
    let read =
        |name| -> Value { serde_json::from_slice(&fs::read(source.join(name)).unwrap()).unwrap() };
    let write = |name, value: &Value| {
        fs::write(destination.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    };
    let registry = read("capabilities/registry.json");
    let mut plugin = registry["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["qualifiedId"] == PLUGIN)
        .unwrap()
        .clone();
    assert_eq!(plugin["status"], "active");
    assert_eq!(plugin["enabledIntent"], true);
    let digest = plugin["activeDigest"].as_str().unwrap().to_owned();
    let version = plugin["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|version| version["digest"] == digest)
        .unwrap()
        .clone();
    let relative = Path::new(version["relativePath"].as_str().unwrap());
    assert!(relative.starts_with(Path::new(PLUGIN).join("versions")));
    assert!(relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_))));
    let package = Path::new("capabilities").join(relative);
    copy_tree(&source.join(&package), &destination.join(&package));
    plugin["versions"] = json!([version]);
    plugin["previousDigest"] = Value::Null;
    write(
        "capabilities/registry.json",
        &json!({
            "schemaVersion": registry["schemaVersion"], "plugins": [plugin]
        }),
    );

    let grants = read("capabilities/grants.json");
    let grant = grants["grants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|grant| grant["qualifiedId"] == PLUGIN && grant["packageDigest"] == digest)
        .unwrap();
    write(
        "capabilities/grants.json",
        &json!({
            "schemaVersion": grants["schemaVersion"], "grants": [grant]
        }),
    );
    fs::copy(
        source.join("plugin-trust.json"),
        destination.join("plugin-trust.json"),
    )
    .unwrap();
    println!("signed package {} ({digest})", version["version"]);
    digest
}

fn translate(host: &CapabilityRuntimeHost, digest: &str, request: &str) -> Value {
    let target = ExtensionTarget {
        unit_id: "acceptance-unit".into(),
        revision: 1,
    };
    let gesture = host
        .issue_user_gesture(
            COMMAND,
            Some(UserGestureTarget {
                unit_id: target.unit_id.clone(),
                revision: target.revision,
            }),
        )
        .unwrap();
    let result = host.invoke(CapabilityInvocation {
        request_id: request.into(),
        command_id: COMMAND.into(),
        input: json!({"text":"Hello","targetLanguage":"zh-CN","providerMode":"auto","sourceRevision":1}),
        target: Some(target),
        resource_refs: Vec::new(),
        unit_attachments: Vec::new(),
        staged_resources: Vec::new(),
        user_gesture_token: Some(gesture),
        timeout: None,
    }).unwrap();
    assert_eq!(
        result.status,
        CapabilityRuntimeStatus::Succeeded,
        "{:?}",
        result.error
    );
    assert_eq!(result.plugin_id, PLUGIN);
    assert_eq!(result.package_digest, digest);
    let payload = result.payload.unwrap();
    assert_eq!(payload["output"]["translated"], true);
    assert_eq!(payload["output"]["originalText"], "Hello");
    payload
}

// Explicit opt-in; the supplied control plane and verified downloads are read-only.
#[test]
#[ignore = "requires signed package installation and verified Windows GGUF acceptance artifacts"]
fn original_signed_package_uses_local_and_gateway_without_reactivation() {
    let installed = PathBuf::from(std::env::var_os("LOOM_ACCEPTANCE_SIGNED_SOURCE").unwrap());
    let models = PathBuf::from(std::env::var_os("LOOM_ACCEPTANCE_MODEL_STAGE").unwrap());
    let temp = PathBuf::from(std::env::var_os("LOOM_ACCEPTANCE_TEMP").unwrap());
    let root = tempfile::tempdir_in(temp).unwrap();
    let digest = stage_package(&installed, root.path());
    let model = "qwen2.5-1.5b-instruct-q4_k_m.gguf";
    fs::create_dir(root.path().join("models")).unwrap();
    fs::copy(
        models.join("models").join(model),
        root.path().join("models").join(model),
    )
    .unwrap();
    copy_tree(&models.join("runtimes"), &root.path().join("runtimes"));

    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let local = json!({"source":"managed","model":model});
    center
        .update(json!({"mode":"local","local":local,"idleSeconds":300}))
        .unwrap();
    let host = crate::build_capability_runtime_with_ai(root.path(), gateway.clone()).unwrap();
    let generation = host.generation();
    assert_eq!(center.summary().unwrap()["runtime"]["state"], "stopped");
    let local_result = translate(&host, &digest, "signed-local");
    assert!(!local_result["output"]["text"]
        .as_str()
        .unwrap()
        .trim()
        .is_empty());
    assert_eq!(center.summary().unwrap()["runtime"]["state"], "running");

    let network = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: format!("http://{}", network.local_addr().unwrap()),
                default_model: Some("signed-package-fixture".into()),
                timeout_seconds: None,
                auth_token: Some(KEY.into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();
    center
        .update(json!({"mode":"gateway","local":local,"idleSeconds":300}))
        .unwrap();
    assert_eq!(center.summary().unwrap()["runtime"]["state"], "stopped");
    let server = std::thread::spawn(move || {
        serve_one(
            network,
            r#"{"translations":[[0,"你好"]]} "#,
            |headers, body| {
                assert!(headers.starts_with("POST /v1/chat/completions "));
                assert!(headers.contains(KEY));
                assert_eq!(body["model"], "signed-package-fixture");
                assert_eq!(body["response_format"]["type"], "json_schema");
                assert!(
                    body["response_format"]["json_schema"]["schema"]["properties"]["translations"]
                        .is_object()
                );
            },
        );
    });
    let remote_result = translate(&host, &digest, "signed-gateway");
    assert_eq!(remote_result["output"]["text"], "你好");
    server.join().unwrap();
    assert_eq!(host.generation(), generation);
    assert_eq!(center.summary().unwrap()["runtime"]["state"], "stopped");
}
