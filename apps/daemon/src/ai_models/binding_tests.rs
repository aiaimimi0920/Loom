use std::net::{TcpListener, TcpStream};

use super::*;
use crate::ai_gateway::{build_ai_gateway, AiGatewayConfig, AiGatewayConfigUpdate};
use crate::ai_models::settings::CapabilityModelBinding;

#[test]
fn catalog_entries_all_resolve_to_pinned_valid_assets() {
    assert!(
        downloads::CATALOG.len() >= 12,
        "catalog must expose a rich multi-model selection"
    );
    let mut ids = std::collections::HashSet::new();
    let mut files_seen = std::collections::HashSet::new();
    for entry in downloads::CATALOG {
        assert!(ids.insert(entry.id), "duplicate catalog id {}", entry.id);
        assert!(
            files_seen.insert(entry.file),
            "duplicate catalog file {}",
            entry.file
        );
        let asset = download_catalog::Asset::from_request(json!({
            "kind": "recommended",
            "id": entry.id,
        }))
        .expect("valid recommended model");
        assert_eq!(asset.file, entry.file);
        assert_eq!(asset.size, Some(entry.bytes));
        assert!(entry.bytes > 100_000_000);
        assert_eq!(asset.sha256.as_deref(), Some(entry.sha256));
    }
}

#[test]
fn capability_model_binding_routes_per_plugin_and_deletes_active_model_cleanly() {
    let root = tempfile::tempdir().unwrap();
    let model_dir = files::checked_dir(root.path(), &["models"], true).unwrap();
    for name in ["alpha.gguf", "beta.gguf"] {
        std::fs::write(model_dir.join(name), b"GGUFfixture").unwrap();
    }
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let provider = BrokerProvider(gateway.clone());

    let network = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: format!("http://{}", network.local_addr().unwrap()),
                default_model: Some("gateway-default".into()),
                timeout_seconds: None,
                auth_token: Some(super::KEY.into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();

    center
        .update(json!({
            "mode": "gateway",
            "local": { "source": "managed", "model": "alpha.gguf" },
            "idleSeconds": 300,
            "gatewayModels": ["gateway-default", "gateway-translate-pro"],
            "externalModels": ["qwen2.5:3b"]
        }))
        .unwrap();

    // Bind translation plugin to a specific Gateway model, and summary plugin to an External local model.
    center
        .set_capability_model(
            "neuro.official/text-translation",
            Some(CapabilityModelBinding::Gateway {
                model: Some("gateway-translate-pro".into()),
            }),
        )
        .unwrap();
    let ext_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let ext_origin = format!("http://{}", ext_listener.local_addr().unwrap());
    center
        .set_capability_model(
            "neuro.official/summarizer",
            Some(CapabilityModelBinding::External {
                origin: Some(ext_origin),
                model: "qwen2.5:3b".into(),
            }),
        )
        .unwrap();
    center
        .set_capability_model(
            "neuro.official/ocr-post",
            Some(CapabilityModelBinding::Managed {
                model: "alpha.gguf".into(),
            }),
        )
        .unwrap();

    // Legacy partial update without capabilityModels preserves bindings.
    let updated = center
        .update(json!({
            "mode": "gateway",
            "local": { "source": "managed", "model": "alpha.gguf" },
            "idleSeconds": 180
        }))
        .unwrap();
    assert_eq!(
        updated["settings"]["capabilityModels"]["neuro.official/text-translation"]["model"],
        "gateway-translate-pro"
    );
    assert_eq!(
        updated["settings"]["gatewayModels"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Invoke translation plugin -> hits Gateway with bound model `gateway-translate-pro`.
    let gw_copy = network.try_clone().unwrap();
    let gw_thread = std::thread::spawn(move || {
        super::serve_one(gw_copy, "translated-pro", |_, body| {
            assert_eq!(body["model"], "gateway-translate-pro");
        });
    });
    assert_eq!(
        super::broker_for_plugin(&provider, Some("neuro.official/text-translation"), None).unwrap(),
        "translated-pro"
    );
    gw_thread.join().unwrap();

    // Invoke summarizer plugin -> hits External loopback even though global mode is `gateway`.
    let ext_thread = std::thread::spawn(move || {
        super::serve_one(ext_listener, "local-summary", |headers, body| {
            assert!(!headers.contains(super::KEY));
            assert_eq!(body["model"], "qwen2.5:3b");
        });
    });
    assert_eq!(
        super::broker_for_plugin(&provider, Some("neuro.official/summarizer"), None).unwrap(),
        "local-summary"
    );
    ext_thread.join().unwrap();

    // Strict `local` mode request on a Gateway-bound capability never uploads to Gateway.
    network.set_nonblocking(true).unwrap();
    assert!(super::broker_for_plugin(
        &provider,
        Some("neuro.official/text-translation"),
        Some("local")
    )
    .is_err());
    assert_eq!(
        network.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    // Deleting the currently selected active model succeeds cleanly and clears stale managed bindings.
    center.delete("alpha.gguf").unwrap();
    let after_delete = center.management().unwrap();
    assert!(after_delete["settings"]["local"]["model"].is_null());
    assert!(after_delete["settings"]["capabilityModels"]
        .get("neuro.official/ocr-post")
        .is_none());
    assert_eq!(after_delete["models"].as_array().unwrap().len(), 1);
}

#[test]
fn failed_model_delete_keeps_the_file_and_active_bindings() {
    let root = tempfile::tempdir().unwrap();
    let center = ModelCenter::new(root.path()).unwrap();
    let dir = files::checked_dir(root.path(), &["models"], true).unwrap();
    let name = "active.gguf";
    let model = dir.join(name);
    std::fs::write(&model, b"GGUFfixture").unwrap();
    let plugin = "neuro.official/ocr-post";
    center
        .update(json!({
            "mode": "local",
            "local": { "source": "managed", "model": name },
            "idleSeconds": 300
        }))
        .unwrap();
    center
        .set_capability_model(
            plugin,
            Some(CapabilityModelBinding::Managed { model: name.into() }),
        )
        .unwrap();
    let before = center.management().unwrap()["settings"].clone();
    let state_path = Configuration::path(root.path());
    let backup = state_path.with_extension("backup");
    std::fs::rename(&state_path, &backup).unwrap();
    std::fs::create_dir(&state_path).unwrap();

    assert!(matches!(
        center.delete(name),
        Err(ModelError::Persistence(_))
    ));
    assert_eq!(center.management().unwrap()["settings"], before);
    assert!(model.is_file());
    std::fs::remove_dir(&state_path).unwrap();
    std::fs::rename(&backup, &state_path).unwrap();

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Keep read/write sharing, but deny deletion like an external consumer.
        let open = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&model)
            .unwrap();
        assert!(matches!(center.delete(name), Err(ModelError::Io(_))));
        assert_eq!(center.management().unwrap()["settings"], before);
        assert_eq!(
            ModelCenter::new(root.path()).unwrap().management().unwrap()["settings"],
            before
        );
        drop(open);
    }

    center.delete(name).unwrap();
    assert!(!model.exists());
    let settings = ModelCenter::new(root.path()).unwrap().management().unwrap()["settings"].clone();
    assert!(settings["local"]["model"].is_null());
    assert!(settings["capabilityModels"].get(plugin).is_none());
}

#[test]
fn dual_gateway_channels_fail_over_in_order_and_error_when_both_fail() {
    assert_eq!(
        external::normalize_gateway_origin("4200").unwrap(),
        "http://127.0.0.1:4200"
    );
    assert_eq!(
        external::normalize_gateway_origin("localhost:11434").unwrap(),
        "http://127.0.0.1:11434"
    );
    assert_eq!(
        external::normalize_gateway_origin("https://gateway.invalid/v1").unwrap(),
        "https://gateway.invalid"
    );

    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let provider = BrokerProvider(gateway.clone());

    let primary_srv = TcpListener::bind("127.0.0.1:0").unwrap();
    let primary_port = primary_srv.local_addr().unwrap().port();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: primary_port.to_string(),
                default_model: Some("local-qwen-4200".into()),
                timeout_seconds: None,
                auth_token: None,
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();
    assert_eq!(
        gateway.status().base_url.as_deref(),
        Some(format!("http://127.0.0.1:{primary_port}").as_str())
    );

    let backup_srv = TcpListener::bind("127.0.0.1:0").unwrap();
    let backup_port = backup_srv.local_addr().unwrap().port();
    let inv = center
        .update_secondary_gateway(json!({
            "enabled": true,
            "baseUrl": format!("127.0.0.1:{backup_port}"),
            "defaultModel": "cloud-backup-pro",
            "authToken": "backup-secret-token"
        }))
        .unwrap();
    assert_eq!(inv["secondaryGateway"]["configured"], true);
    assert_eq!(inv["secondaryGateway"]["has_token"], true);

    center
        .update(json!({
            "mode": "gateway",
            "local": { "source": "managed", "model": null },
            "idleSeconds": 300,
            "primaryRoute": "gateway1",
            "fallbackRoute": "gateway2"
        }))
        .unwrap();

    // 1. Primary healthy -> hits Channel 1, never touches Channel 2.
    let p_thread = std::thread::spawn(move || {
        super::serve_one(primary_srv, "from-primary", |_, body| {
            assert_eq!(body["model"], "local-qwen-4200");
        });
    });
    assert_eq!(broker(&provider, None).unwrap(), "from-primary");
    p_thread.join().unwrap();

    // 2. Primary closed -> falls back once to Channel 2 using Channel 2's model & key.
    let b_thread = std::thread::spawn(move || {
        super::serve_one(backup_srv, "from-backup", |headers, body| {
            assert!(headers.contains("Bearer backup-secret-token"));
            assert_eq!(body["model"], "cloud-backup-pro");
        });
    });
    assert_eq!(broker(&provider, None).unwrap(), "from-backup");
    b_thread.join().unwrap();

    // 3. Both Channel 1 and Channel 2 closed -> returns error directly.
    assert!(broker(&provider, None).is_err());
}

#[test]
fn gateway_retries_without_json_schema_and_normalizes_reasoning_fenced_translation() {
    use std::io::{BufRead, BufReader, Read, Write};

    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let provider = BrokerProvider(gateway.clone());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: port.to_string(),
                default_model: Some("deepseek-v4.1-flash".into()),
                timeout_seconds: None,
                auth_token: Some("gateway-test-token".into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();
    center
        .update(json!({
            "mode": "gateway",
            "local": { "source": "managed", "model": null },
            "idleSeconds": 300,
            "primaryRoute": "gateway1",
            "fallbackRoute": null
        }))
        .unwrap();

    let server = std::thread::spawn(move || {
        let read_req = |srv: &TcpListener| -> (TcpStream, Value) {
            let (mut stream, _) = srv.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut headers = String::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                headers.push_str(&line);
            }
            let len = headers
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut buf = vec![0; len];
            reader.read_exact(&mut buf).unwrap();
            drop(reader);
            (stream, serde_json::from_slice(&buf).unwrap())
        };

        // Request 1: standard `json_schema` -> rejected with HTTP 400 by upstream provider.
        let (mut first_stream, first_body) = read_req(&listener);
        assert_eq!(first_body["model"], "deepseek-v4.1-flash");
        assert_eq!(first_body["response_format"]["type"], "json_schema");
        let err_json = r#"{"error":{"message":"response_format json_schema is not supported"}}"#;
        write!(
            first_stream,
            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_json.len(),
            err_json
        )
        .unwrap();

        // Request 2: automatic retry strips `response_format` and caches `(origin, model)`.
        let (mut second_stream, second_body) = read_req(&listener);
        assert!(second_body.get("response_format").is_none());
        let ok_body = json!({
            "model": "deepseek-v4.1-flash",
            "choices": [{
                "message": {
                    "content": "<think>Reasoning</think>\n```json\n{\"summary\":\"你好，世界\"}\n```"
                }
            }]
        })
        .to_string();
        write!(
            second_stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ok_body.len(),
            ok_body
        )
        .unwrap();

        // Request 3 (second completion call): cached protocol skips `response_format` upfront (zero 400s!).
        let (mut third_stream, third_body) = read_req(&listener);
        assert!(third_body.get("response_format").is_none());
        let second_ok = json!({
            "model": "deepseek-v4.1-flash",
            "choices": [{ "message": { "content": "{\"summary\":\"第二次直接成功\"}" } }]
        })
        .to_string();
        write!(
            third_stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            second_ok.len(),
            second_ok
        )
        .unwrap();
    });

    let schema = json!({
        "type": "object",
        "required": ["summary"],
        "properties": { "summary": { "type": "string" } }
    });
    let first_out = provider
        .complete(loom_capability_runtime::ModelCompletionRequest {
            plugin_id: Some("neuro.official/summarizer".into()),
            system: "Summarize.".into(),
            user: "Hello, world".into(),
            response_schema: Some(schema.clone()),
            provider_mode: Some("auto".into()),
        })
        .unwrap();
    assert_eq!(first_out, r#"{"summary":"你好，世界"}"#);

    let second_out = provider
        .complete(loom_capability_runtime::ModelCompletionRequest {
            plugin_id: Some("neuro.official/summarizer".into()),
            system: "Summarize.".into(),
            user: "Second call".into(),
            response_schema: Some(schema),
            provider_mode: Some("auto".into()),
        })
        .unwrap();
    server.join().unwrap();
    assert_eq!(second_out, r#"{"summary":"第二次直接成功"}"#);
}
