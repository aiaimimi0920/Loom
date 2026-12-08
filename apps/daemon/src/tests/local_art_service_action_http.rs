// Real HTTP authorization and managed subprocess, with signed test-only framework, MCP and Art packages.
const ART_READ: &str = "art-action:read";
const ART_REQUIRES_CONFIRMATION: &str = "art-action:confirm";

fn action_fixture() -> Fixture {
    let root = unique_temp_dir(&format!("local-art-action-{}", Uuid::new_v4()));
    let daemon = LoomDaemon::bind(
        DaemonConfig::localhost(0)
            .with_control_plane_root(&root)
            .with_bounded_request_executor(4, 16),
    )
    .unwrap();
    let key = loom_plugin_security::generate_signing_key("art-action-test");
    daemon
        .runtime
        .framework_registry
        .trust_publisher(PublisherTrustRecord {
            publisher_id: "publisher.test".into(),
            key_id: key.key_id.clone(),
            public_key: key.public_key.clone(),
            revoked: false,
        })
        .unwrap();
    let publisher = json!({"id":"publisher.test","name":"Test","keyId":key.key_id});
    let signature = json!({"algorithm":"ed25519","keyId":key.key_id,"file":"signature.json"});
    let framework = root.join("source-framework");
    let executable = "runtime/loom-framework-mcp.exe";
    fs::create_dir_all(framework.join("runtime")).unwrap();
    compile_cached_rust_fixture(ACTION_FIXTURE_PROCESS, &framework.join(executable));
    let archive = |dir: &Path, manifest_name: &str, manifest: Value, files: &[&str]| {
        fs::write(
            dir.join(manifest_name),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        loom_plugin_security::sign_package(dir, "signature.json", &key).unwrap();
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for path in [manifest_name, "signature.json"]
            .into_iter()
            .chain(files.iter().copied())
        {
            writer
                .start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer
                .write_all(&fs::read(dir.join(path)).unwrap())
                .unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    let framework = archive(
        &framework,
        "framework.manifest.json",
        json!({
            "id":"mcp","name":"MCP fixture","description":"Event contract","version":"1.0.0",
            "publisher":publisher,"signature":signature,"protocolVersion":"loom.framework.v1",
            "platforms":["windows-x64"],"entry":{"kind":"process","command":executable,"args":["--stdio"],"processModel":"per_execution"},
            "permissions":["process.spawn"],
            "artExecution":{"requestSchema":"loom.art.execute.v1","responseSchema":"loom.art.result.v1"}
        }),
        &[executable],
    );
    daemon
        .runtime
        .framework_registry
        .install_framework_package_from_zip(&framework)
        .unwrap();

    let mcp = root.join("source-mcp");
    fs::create_dir_all(mcp.join("runtime")).unwrap();
    fs::write(
        mcp.join("runtime/stub.ps1"),
        b"throw 'must not run: framework fixture owns the response'",
    )
    .unwrap();
    let mcp = archive(
        &mcp,
        "mcp.server.json",
        json!({
            "schemaVersion":1,"id":"action-fixture","name":"Action fixture","version":"1.0.0",
            "publisher":publisher,"transport":"stdio","entry":{"command":"runtime/stub.ps1","args":[]},
            "tools":["read"],"credentials":[],"packageSecurity":{"signature":signature}
        }),
        &["runtime/stub.ps1"],
    );
    let (status, body) = install_mcp_server_bytes(
        &mcp,
        &daemon.runtime.mcp_servers,
        &root,
        &root.join("mcp/servers.json"),
        Some((
            "publisher.test/action-fixture",
            &semver::Version::new(1, 0, 0),
        )),
    )
    .unwrap();
    assert_eq!(status, 200, "{body}");

    let art = root.join("source-art");
    fs::create_dir_all(&art).unwrap();
    fs::write(art.join("local.js"), SOURCE).unwrap();
    let art = archive(
        &art,
        "manifest.json",
        json!({
            "id":"local-counter","name":"Local action fixture","description":"Action transport",
            "enabled":true,"execution":{"type":"framework_art","framework":"mcp"},
            "outputs":[{"name":"quote","type":"object"}],
            "metadata":{
                "art":{"qualifiedId":"publisher.test/local-counter"},
                "dependencies":{"framework":"mcp","mcpServers":[{"id":"publisher.test/action-fixture","version":"=1.0.0"}]},
                "mcp":{"packageId":"publisher.test/action-fixture","serverId":"action-fixture","version":"=1.0.0","toolName":"read"},
                "packageSecurity":{"version":"1.0.0","publisher":publisher,"signature":signature},
                "otterExecution":{"sdkVersion":"otter.art.v1","entry":"local.js","sourceDigest":sha256_bytes(SOURCE),
                    "permissions":["local_state","preview","loom_service"],"services":[ART_READ,ART_REQUIRES_CONFIRMATION]},
                "capabilities":{"surface":{"protocolVersion":"loom.surface.v1","apiVersion":"1.0",
                    "variants":[{"runtime":"javascript","entry":"local.js"}],
                    "actions":[
                        {"id":"read","risk":"low","offlinePolicy":"reject","concurrency":"serial","idempotent":true,"cancelable":true,"timeoutMs":3000},
                        {"id":"confirm","risk":"low","offlinePolicy":"reject","concurrency":"serial","idempotent":true,"cancelable":true,"confirmation":true}
                    ]}}
            }
        }),
        &["local.js"],
    );
    loom_tool_registry::install::install_art_from_zip(
        &art,
        &root,
        &daemon.runtime.framework_registry,
        &daemon.runtime.tool_registry,
    )
    .unwrap();
    Fixture::from_installed(daemon, root, &[ART_READ, ART_REQUIRES_CONFIRMATION])
}

#[test]
fn local_art_service_action_http_runs_only_approved_json_and_cancels_managed_execution() {
    let f = action_fixture();
    assert_eq!(f.prepare(f.request.clone()).0, 403);
    assert_eq!(f.approve(0, true).0, 200);
    let input = json!({"payload":{"symbol":"TEST"},"state":{}});
    let submit = f.scoped_service_submit("call:read", ART_READ, input.clone(), 5_000);
    let (status, reply) = f.service("submit", submit.clone());
    assert_eq!(status, 200, "{reply}");
    let reply = f.service_final(&submit);
    assert_eq!(reply["status"], "succeeded", "{reply}");
    assert_eq!(
        reply["output"],
        json!({"statePatches":[{"price":42}],"outputs":{"quote":{"price":42}}})
    );
    assert_eq!(f.service("submit", submit.clone()).1, reply);
    let mut conflicting = submit.clone();
    conflicting["input"]["payload"]["symbol"] = json!("OTHER");
    assert_eq!(f.service("submit", conflicting).0, 409);

    let mut forged = submit.clone();
    forged["owner"]["binding"]["artId"] = json!("publisher.test/other");
    assert_eq!(f.service("submit", forged).0, 403);
    let mut images = submit.clone();
    images["owner"]["callId"] = json!("call:images");
    assert_eq!(
        f.service(
            "submit-images",
            json!({
                "protocolVersion":"loom.art.local.service.images.v1","call":images,
                "images":[{"png": BASE64.encode(image_bytes())}]
            })
        )
        .0,
        400
    );
    let forbidden =
        f.scoped_service_submit("call:confirm", ART_REQUIRES_CONFIRMATION, input, 5_000);
    let (status, response) = f.service("submit", forbidden);
    assert_eq!(status, 403, "{response}");
    assert_eq!(response["error"]["code"], "local_art_action_not_authorized");

    let slow = f.scoped_service_submit(
        "call:slow",
        ART_READ,
        json!({"payload":{"wait":true,"symbol":"TEST"},"state":{}}),
        5_000,
    );
    assert_eq!(f.service("submit", slow.clone()).0, 200);
    let reply = f.service_final(&slow);
    assert_eq!(reply["error"], "local_art_service_timeout", "{reply}");
    let retry = f.scoped_service_submit(
        "call:retry",
        ART_READ,
        json!({"payload":{"symbol":"TEST"},"state":{}}),
        5_000,
    );
    assert_eq!(f.service("submit", retry.clone()).0, 200);
    assert_eq!(f.service_final(&retry)["status"], "succeeded");
    let path = f.root.join("plugin-trust.json");
    let mut trust = loom_plugin_security::TrustStore::load(&path).unwrap();
    assert!(trust.revoke("publisher.test", "art-action-test"));
    trust.write_atomic(&path).unwrap();
    assert_eq!(f.service("submit", retry.clone()).0, 409);
    assert_eq!(f.approve(1, false).0, 200);
    assert_eq!(f.service("poll", Fixture::service_control(&retry)).0, 403);
    // The Windows fixture executable remains open in the real persistent
    // framework pool after a successful request. Retire it before Fixture::drop.
    let retired =
        loom_tool_registry::framework_process::invalidate_persistent_mcp_framework_hosts();
    assert!(retired.drained);
    assert!(retired.closed_idle_hosts >= 1);
}

#[test]
fn local_art_service_action_acknowledgement_reclaims_results_without_replaying() {
    let f = action_fixture();
    assert_eq!(f.approve(0, true).0, 200);
    let sample = f.scoped_service_submit(
        "call:sample",
        ART_READ,
        json!({"payload":{"symbol":"TEST"},"state":{}}),
        5_000,
    );
    let make_ack = |call: &Value, sequence: &Value| json!({"control":Fixture::service_control(call),"sequence":sequence});
    let mut slow = sample.clone();
    slow["input"]["payload"]["wait"] = json!(true);
    let (status, start) = f.service("submit", slow.clone());
    assert_eq!(status, 200, "{start}");
    let (status, rejected) = f.service("acknowledge", make_ack(&slow, &start["sequence"]));
    assert_eq!(
        (status, rejected["error"]["code"].as_str()),
        (409, Some("local_art_acknowledgement_not_terminal"))
    );
    let timed_out = f.service_final(&slow);
    assert_eq!(timed_out["error"], "local_art_service_timeout");
    let failed_ack = make_ack(&slow, &timed_out["sequence"]);
    assert_eq!(f.service("acknowledge", failed_ack.clone()).0, 200);

    // Same device and signed grant for all calls, exceeding the normal 32 full-task cap.
    for i in 0..40 {
        let mut call = sample.clone();
        call["owner"]["callId"] = json!(format!("call:quote-{i}"));
        let (status, reply) = f.service("submit", call.clone());
        assert_eq!(status, 200, "{i}: {reply}");
        let terminal = f.service_final(&call);
        assert_eq!(terminal["status"], "succeeded", "{i}: {terminal}");
        assert_eq!(terminal["output"]["outputs"]["quote"]["price"], 42);
        let ack = make_ack(&call, &terminal["sequence"]);
        if i == 0 {
            assert_eq!(f.service("acknowledge", make_ack(&call, &json!(0))).0, 400);
            assert_eq!(f.service("acknowledge", make_ack(&call, &json!(1))).0, 409);
            assert_eq!(
                f.service("poll", Fixture::service_control(&call)).1,
                terminal
            );
            let (status, replacement) = issue_session(f.port, &f.device, &f.key);
            assert_eq!(status, 201, "{replacement}");
            assert_eq!(
                device(
                    f.port,
                    replacement["token"].as_str().unwrap(),
                    "POST",
                    loom_protocol::local_art::service::ACKNOWLEDGE_PATH,
                    Some(ack.clone())
                )
                .0,
                403,
            );
        }
        assert_eq!(
            f.service("acknowledge", ack.clone()),
            (200, json!({"acknowledged":true}))
        );
        assert_eq!(f.service("acknowledge", ack).0, 200);
        let (status, replay) = f.service("submit", call.clone());
        assert_eq!(
            (status, replay["error"]["code"].as_str()),
            (409, Some("local_art_call_acknowledged"))
        );
        assert_eq!(f.service("poll", Fixture::service_control(&call)).0, 409);
    }

    assert_eq!(f.approve(1, false).0, 200);
    assert_eq!(f.service("acknowledge", failed_ack).0, 403);
    let retired =
        loom_tool_registry::framework_process::invalidate_persistent_mcp_framework_hosts();
    assert!(retired.drained);
    assert!(retired.closed_idle_hosts >= 1);
}

const ACTION_FIXTURE_PROCESS: &str = r###"
use std::io::{self, BufRead, Write};
fn main() {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        assert!(line.contains("\"actionId\":\"read\"") && line.contains("\"symbol\":\"TEST\""), "unexpected action request");
        if line.contains("\"wait\":true") {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        writeln!(out,"{}", r#"{"protocolVersion":"loom.framework.v1","status":"success","output":{"surfaceAction":{"patches":[{"statePatch":{"price":42}}],"result":{"outputs":{"quote":{"kind":"value","value":{"price":42}}}}}}}"#).unwrap();
        out.flush().unwrap();
    }
}
"###;
