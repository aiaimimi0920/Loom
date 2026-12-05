use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;

use super::*;
use crate::ai_gateway::{build_ai_gateway, AiGatewayConfig, AiGatewayConfigUpdate};
use loom_capability_runtime::{ModelCompletionProvider, ModelCompletionRequest};

#[path = "binding_tests.rs"]
mod binding_tests;
#[path = "gateway_batch_tests.rs"]
mod gateway_batch_tests;
#[cfg(all(windows, target_arch = "x86_64"))]
mod signed_package;

const KEY: &str = "host-only-credential-fixture";

fn request() -> Value {
    json!({"model":"fixture","messages":[{"role":"user","content":"private fixture"}]})
}

fn broker(provider: &BrokerProvider, mode: Option<&str>) -> Result<String, String> {
    broker_for_plugin(provider, None, mode)
}

fn broker_for_plugin(
    provider: &BrokerProvider,
    plugin_id: Option<&str>,
    mode: Option<&str>,
) -> Result<String, String> {
    provider.complete(ModelCompletionRequest {
        plugin_id: plugin_id.map(str::to_owned),
        system: "test".into(),
        user: "private fixture".into(),
        response_schema: Some(json!({"type": "string"})),
        provider_mode: mode.map(str::to_owned),
    })
}

fn serve_one(listener: TcpListener, response: &str, inspect: impl Fn(&str, Value)) {
    let (mut client, _) = listener.accept().unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buffer = BufReader::new(&mut client);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert_ne!(buffer.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        headers.push_str(&line);
    }
    let size = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    let mut body = vec![0; size];
    buffer.read_exact(&mut body).unwrap();
    inspect(&headers, serde_json::from_slice(&body).unwrap());
    let body = json!({"choices":[{"message":{"content":response}}]}).to_string();
    write!(client, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
}

fn config(mode: &str, local: Value) -> Value {
    json!({"mode":mode, "local":local, "idleSeconds":1})
}

#[test]
fn hot_routing_is_shared_and_local_failure_never_uploads() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let provider = BrokerProvider(gateway.clone());
    let center = gateway.model_center().unwrap();
    let network = TcpListener::bind("127.0.0.1:0").unwrap();
    let network_origin = format!("http://{}", network.local_addr().unwrap());
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: network_origin.clone(),
                default_model: Some("selected".into()),
                timeout_seconds: None,
                auth_token: Some(KEY.into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();

    // Closed local endpoint (reserve a port first to avoid any assumed free port).
    let unavailable = TcpListener::bind("127.0.0.1:0").unwrap();
    let unavailable_local = json!({"source":"external","origin":format!("http://{}",unavailable.local_addr().unwrap()),"model":"offline"});
    drop(unavailable);
    center
        .update(config("local", unavailable_local.clone()))
        .unwrap();
    assert!(broker(&provider, Some("auto")).is_err());
    assert!(chat(gateway.as_ref(), request(), None).is_err());
    assert_eq!(
        center.models(gateway.as_ref()).unwrap()["data"][0]["id"],
        "offline"
    );
    network.set_nonblocking(true).unwrap();
    assert_eq!(
        network.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    network.set_nonblocking(false).unwrap();

    // An explicit override still works in local mode, and auto falls back exactly once.
    let override_listener = network.try_clone().unwrap();
    let first = std::thread::spawn(move || {
        serve_one(override_listener, "explicit", |headers, body| {
            assert!(headers.contains(KEY));
            assert_eq!(
                body["response_format"]["json_schema"]["schema"]["type"],
                "string"
            );
        })
    });
    assert_eq!(broker(&provider, Some("gateway")).unwrap(), "explicit");
    first.join().unwrap();
    center.update(config("auto", unavailable_local)).unwrap();
    let fallback_listener = network.try_clone().unwrap();
    let fallback = std::thread::spawn(move || serve_one(fallback_listener, "fallback", |_, _| {}));
    assert_eq!(broker(&provider, None).unwrap(), "fallback");
    fallback.join().unwrap();
    network.set_nonblocking(true).unwrap();
    assert_eq!(
        network.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    network.set_nonblocking(false).unwrap();

    let local = TcpListener::bind("127.0.0.1:0").unwrap();
    center.update(config("auto", json!({
        "source":"external","origin":format!("http://{}", local.local_addr().unwrap()),"model":"offline"
    }))).unwrap();
    let offline = std::thread::spawn(move || {
        serve_one(local, "offline", |headers, body| {
            assert!(!headers.contains(KEY));
            assert_eq!(body["model"], "offline");
        })
    });
    assert_eq!(chat(gateway.as_ref(), request(), None).unwrap().1, "local");
    offline.join().unwrap();
    center
        .update(config("auto", json!({"source":"managed","model":null})))
        .unwrap();
    let last = std::thread::spawn(move || serve_one(network, "direct", |_, _| {}));
    assert_eq!(broker(&provider, Some("auto")).unwrap(), "direct");
    last.join().unwrap();
    center
        .update(config("gateway", json!({"source":"managed","model":null})))
        .unwrap();

    let restored = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    assert!(restored.status().has_token);
    assert_eq!(
        restored.status().base_url.as_deref(),
        Some(network_origin.as_str())
    );
    assert_eq!(
        restored.model_center().unwrap().summary().unwrap()["mode"],
        "gateway"
    );
    let json = std::fs::read_to_string(Configuration::path(root.path())).unwrap();
    assert!(!json.contains(KEY));
}

#[test]
fn an_in_flight_auto_request_cannot_fallback_across_a_local_switch() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let network = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: format!("http://{}", network.local_addr().unwrap()),
                default_model: Some("selected".into()),
                timeout_seconds: None,
                auth_token: Some(KEY.into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();

    for (dual, switch_back) in [(false, false), (false, true), (true, false), (true, true)] {
        let local = TcpListener::bind("127.0.0.1:0").unwrap();
        let settings = json!({
            "source": "external", "origin": format!("http://{}", local.local_addr().unwrap()), "model": "offline"
        });
        let mut online = config("auto", settings.clone());
        if dual {
            online["primaryRoute"] = json!("local_gguf");
            online["fallbackRoute"] = json!("gateway1");
        }
        center.update(online.clone()).unwrap();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            serve_one(local, "", |_, _| {
                entered_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            })
        });
        let provider = BrokerProvider(gateway.clone());
        let in_flight = std::thread::spawn(move || broker(&provider, None));
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        center.update(config("local", settings.clone())).unwrap();
        if switch_back {
            center.update(online).unwrap();
        }
        release_tx.send(()).unwrap();
        server.join().unwrap();
        // Make an erroneous relay fail immediately, rather than waiting on an unread request.
        network.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !in_flight.is_finished() {
            assert_eq!(
                network.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            in_flight.join().unwrap().unwrap_err(),
            "local assistant content is empty"
        );
        assert_eq!(
            network.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn strict_local_gateway_routes_still_accept_loopback() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    for (route, result_route) in [("gateway1", "gateway"), ("gateway2", "gateway2")] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let update = json!({"enabled": true, "baseUrl": origin, "defaultModel": "fixture"});
        if route == "gateway1" {
            gateway
                .update_config(serde_json::from_value(update).unwrap(), root.path())
                .unwrap();
        } else {
            center.update_secondary_gateway(update).unwrap();
        }
        let mut settings = config("auto", json!({"source":"managed","model":null}));
        settings["primaryRoute"] = json!(route);
        center.update(settings).unwrap();
        let server = std::thread::spawn(move || serve_one(listener, "loopback", |_, _| {}));
        let (outcome, selected) = center
            .chat_for_plugin(gateway.as_ref(), request(), Some("local"), None)
            .unwrap();
        assert_eq!(selected, result_route);
        assert_eq!(outcome.content, "loopback");
        server.join().unwrap();
    }
}

#[test]
fn strict_local_checks_the_gateway_snapshot_before_preparing_a_request() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let update =
        json!({"enabled": true, "baseUrl": "https://gateway.invalid", "defaultModel": "fixture"});
    gateway
        .update_config(serde_json::from_value(update.clone()).unwrap(), root.path())
        .unwrap();
    center.update_secondary_gateway(update).unwrap();
    // The malformed payload cannot be sent even if the policy regresses.
    let budget = Duration::from_secs(1);
    for result in [
        gateway.chat_completion_loopback(Value::Null, budget),
        external::chat_secondary(center, Value::Null, Some(budget), true),
    ] {
        assert!(matches!(
            result,
            Err(AiGatewayRelayError::Local(ModelError::Unavailable(
                "route target is blocked in strict local mode"
            )))
        ));
    }
}

#[test]
fn failed_gateway2_model_discovery_keeps_the_active_endpoint_and_credential() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let active = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", active.local_addr().unwrap());
    center
        .update_secondary_gateway(json!({
            "baseUrl": origin, "defaultModel": "active-model", "authToken": KEY
        }))
        .unwrap();
    let unavailable = TcpListener::bind("127.0.0.1:0").unwrap();
    let unavailable_origin = format!("http://{}", unavailable.local_addr().unwrap());
    let reject = std::thread::spawn(move || {
        let (mut client, _) = unavailable.accept().unwrap();
        let _ = client.write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    });
    assert!(matches!(
        center.sync_secondary_models(json!({
            "baseUrl": unavailable_origin, "authToken": "replacement-fixture"
        })),
        Err(ModelError::Unavailable(_))
    ));
    reject.join().unwrap();

    let server = std::thread::spawn(move || {
        serve_one(active, "still configured", |headers, _| {
            assert!(headers.contains(KEY), "active credential was replaced");
        })
    });
    let (result, route) =
        test_endpoint_chat(gateway.as_ref(), request(), None, Some("gateway2"), None).unwrap();
    assert_eq!(route, "gateway2");
    assert_eq!(result.content, "still configured");
    server.join().unwrap();
}

#[test]
fn inventory_rejects_bad_names_wrong_magic_and_linked_models() {
    for bad in [
        "../other.gguf",
        "C:\\a.gguf",
        "file.gguf:ads",
        "NUL.gguf",
        "a..gguf",
        "x.GGUF.exe",
    ] {
        assert!(files::validate_name(bad).is_err(), "{bad}");
    }
    let root = tempfile::tempdir().unwrap();
    let dir = files::checked_dir(root.path(), &["models"], true).unwrap();
    std::fs::write(dir.join("ok.gguf"), b"GGUFfixture").unwrap();
    std::fs::write(dir.join("bad.gguf"), b"HTML").unwrap();
    let outside = root.path().join("elsewhere.gguf");
    std::fs::write(&outside, b"GGUFexternal").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("link.gguf")).unwrap();
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_file(&outside, dir.join("link.gguf")).is_err() {
            // Directory junctions don't require the Windows symlink privilege.
            let other = root.path().join("other");
            std::fs::create_dir(&other).unwrap();
            let status = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(dir.join("link.gguf"))
                .arg(other)
                .output()
                .unwrap();
            assert!(status.status.success());
        }
    }
    assert!(files::model_path(root.path(), "link.gguf").is_err());
    let list = serde_json::to_value(files::list(root.path()).unwrap()).unwrap();
    assert_eq!(list, json!([{"name":"ok.gguf","bytes":11}]));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn supervisor_is_lazy_coalesces_switches_reaps_and_closes_process() {
    let root = tempfile::tempdir().unwrap();
    let runtime_dir = files::checked_dir(root.path(), &["runtimes", "llama-server"], true).unwrap();
    let executable = runtime_dir.join(process::RUNTIME_EXE);
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-support/llama_server_fixture.rs");
    assert!(std::process::Command::new("rustc")
        .arg("--edition=2021")
        .arg(&fixture)
        .args(["-o"])
        .arg(&executable)
        .status()
        .unwrap()
        .success());
    let model_dir = files::checked_dir(root.path(), &["models"], true).unwrap();
    for name in ["one.gguf", "two.gguf"] {
        std::fs::write(model_dir.join(name), b"GGUFfixture").unwrap();
    }
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    center
        .update(config(
            "local",
            json!({"source":"managed","model":"one.gguf"}),
        ))
        .unwrap();
    assert_eq!(center.summary().unwrap()["runtime"]["state"], "stopped");
    let (origins, seen) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let origins = origins.clone();
            let executable = &executable;
            let path = model_dir.join("one.gguf");
            scope.spawn(move || {
                let lease = center
                    .runtime
                    .begin(executable, &path, "one.gguf", Duration::from_secs(10))
                    .unwrap();
                let (origin, _, _) = lease
                    .connect(Instant::now() + Duration::from_secs(10))
                    .unwrap();
                origins.send(origin).unwrap();
            });
        }
    });
    let first = seen.recv().unwrap();
    assert_eq!(first, seen.recv().unwrap());
    // Both threads that acquired the initial leases are gone. Reopening must
    // keep the same child, not silently cover a thread-bound teardown by restarting it.
    assert_eq!(
        first,
        start_fixture(center, &executable, &model_dir, "one.gguf")
    );
    assert_eq!(
        broker(&BrokerProvider(gateway.clone()), None).unwrap(),
        "structured fixture"
    );
    center
        .update(config(
            "local",
            json!({"source":"managed","model":"two.gguf"}),
        ))
        .unwrap();
    assert_closed(&first);
    let second = start_fixture(center, &executable, &model_dir, "two.gguf");
    center.runtime.reap(Duration::ZERO).unwrap();
    assert_closed(&second);
    let third = start_fixture(center, &executable, &model_dir, "two.gguf");
    center
        .update(config(
            "gateway",
            json!({"source":"managed","model":"two.gguf"}),
        ))
        .unwrap();
    assert_closed(&third);
    let fourth = start_fixture(center, &executable, &model_dir, "two.gguf");
    drop(gateway);
    assert_closed(&fourth);
}

fn start_fixture(center: &ModelCenter, runtime: &Path, models: &Path, name: &str) -> String {
    let lease = center
        .runtime
        .begin(runtime, &models.join(name), name, Duration::from_secs(10))
        .unwrap();
    lease
        .connect(Instant::now() + Duration::from_secs(10))
        .unwrap()
        .0
}

fn assert_closed(origin: &str) {
    let address = origin.trim_start_matches("http://").parse().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_ok() {
        assert!(
            Instant::now() < deadline,
            "previous llama-server is still listening"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
