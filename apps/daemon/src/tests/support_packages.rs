// Shared in-memory Framework, Art, and declarative Surface package ZIP builders for daemon tests.
fn framework_package_zip(id: &str, version: &str) -> Vec<u8> {
    let command = match id {
        "process" => "runtime/loom-framework-process.exe",
        "cloud_api" => "runtime/loom-framework-cloud-api.exe",
        "mcp" => "runtime/loom-framework-mcp.exe",
        "workflow" => "runtime/loom-framework-workflow.exe",
        other => panic!("unsupported test framework: {other}"),
    };
    let manifest = serde_json::json!({
        "id": id,
        "name": format!("{id} daemon test framework"),
        "description": "daemon framework package test",
        "version": version,
        "publisher": { "id": "publisher.test", "name": "Publisher Test" },
        "protocolVersion": "loom.framework.v1",
        "platforms": ["windows-x64"],
        "entry": {
            "kind": "process",
            "command": command,
            "args": ["--stdio"],
            "processModel": "per_execution"
        },
        "permissions": ["process.spawn"],
        "artExecution": {
            "requestSchema": "loom.art.execute.v1",
            "responseSchema": "loom.art.result.v1"
        }
    });
    let mut bytes = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut bytes));
        let options: zip::write::SimpleFileOptions = zip::write::FileOptions::default();
        writer
            .start_file("framework.manifest.json", options)
            .expect("manifest entry");
        writer
            .write_all(serde_json::to_string(&manifest).unwrap().as_bytes())
            .expect("manifest bytes");
        writer.start_file(command, options).expect("runtime entry");
        writer
            .write_all(b"MZ-test-framework")
            .expect("runtime bytes");
        writer.finish().expect("finish package");
    }
    bytes
}

/// Signs `framework_package_zip` with `key` so tests enforcing strict trust policy pass readiness probes.
fn signed_framework_package_zip(
    id: &str,
    version: &str,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    signed_framework_package_zip_for(id, version, "publisher.test", key)
}

fn signed_framework_package_zip_for(
    id: &str,
    version: &str,
    publisher: &str,
    key: &loom_plugin_security::SigningKeyDocument,
) -> Vec<u8> {
    let command = match id {
        "process" => "runtime/loom-framework-process.exe",
        "cloud_api" => "runtime/loom-framework-cloud-api.exe",
        "mcp" => "runtime/loom-framework-mcp.exe",
        "workflow" => "runtime/loom-framework-workflow.exe",
        other => panic!("unsupported test framework: {other}"),
    };
    let package = unique_temp_dir("signed-framework-package");
    fs::create_dir_all(package.join("runtime")).expect("package directory");
    let manifest = serde_json::json!({
        "id": id,
        "name": format!("{id} daemon test framework"),
        "description": "daemon framework package test",
        "version": version,
        "publisher": {
            "id": publisher,
            "name": "Publisher Test",
            "keyId": key.key_id.clone()
        },
        "signature": {
            "algorithm": "ed25519",
            "keyId": key.key_id.clone(),
            "file": "signature.json"
        },
        "protocolVersion": "loom.framework.v1",
        "platforms": ["windows-x64"],
        "entry": {
            "kind": "process",
            "command": command,
            "args": ["--stdio"],
            "processModel": "per_execution"
        },
        "permissions": ["process.spawn"],
        "artExecution": {
            "requestSchema": "loom.art.execute.v1",
            "responseSchema": "loom.art.result.v1"
        }
    });
    fs::write(
        package.join("framework.manifest.json"),
        serde_json::to_vec_pretty(&manifest).expect("manifest bytes"),
    )
    .expect("write manifest");
    fs::write(package.join(command), b"MZ-test-framework").expect("write runtime entry");
    loom_plugin_security::sign_package(&package, "signature.json", key)
        .expect("sign framework package");

    let mut bytes = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut bytes));
        let options: zip::write::SimpleFileOptions = zip::write::FileOptions::default();
        for relative in ["framework.manifest.json", command, "signature.json"] {
            writer.start_file(relative, options).expect("package entry");
            writer
                .write_all(&fs::read(package.join(relative)).expect("package file"))
                .expect("package bytes");
        }
        writer.finish().expect("finish package");
    }
    fs::remove_dir_all(&package).ok();
    bytes
}

fn art_package_zip(id: &str, version: &str, payload: &[u8]) -> Vec<u8> {
    let manifest = serde_json::json!({
        "id": id,
        "name": "Daemon package Art",
        "description": "daemon package integrity fixture",
        "enabled": true,
        "execution": { "type": "framework_art", "framework": "process" },
        "metadata": {
            "dependencies": { "framework": "process" },
            "art": { "qualifiedId": format!("publisher.test/{id}") },
            "packageSecurity": {
                "version": version,
                "publisher": { "id": "publisher.test", "name": "Publisher Test" }
            }
        }
    });
    let mut bytes = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut bytes));
        let options: zip::write::SimpleFileOptions = zip::write::FileOptions::default();
        writer.start_file("manifest.json", options).unwrap();
        writer
            .write_all(serde_json::to_string(&manifest).unwrap().as_bytes())
            .unwrap();
        writer.start_file("bin/tool.exe", options).unwrap();
        writer.write_all(payload).unwrap();
        writer.start_file("art.runtime.json", options).unwrap();
        writer
            .write_all(
                br#"{"protocolVersion":"loom.art.runtime.v1","entry":{"command":"bin/tool.exe","args":[]}}"#,
            )
            .unwrap();
        writer.finish().unwrap();
    }
    bytes
}

fn surface_art_package_zip(id: &str, version: &str, scene: &Value, instance_mode: &str) -> Vec<u8> {
    let manifest = serde_json::json!({
        "id": id,
        "name": "Surface package Art",
        "description": "declarative Surface fixture",
        "enabled": true,
        "execution": { "type": "framework_art", "framework": "process" },
        "metadata": {
            "dependencies": { "framework": "process" },
            "art": { "qualifiedId": format!("publisher.test/{id}") },
            "packageSecurity": {
                "version": version,
                "publisher": { "id": "publisher.test", "name": "Publisher Test" }
            },
            "capabilities": {
                "surface": {
                    "protocolVersion": "loom.surface.v1",
                    "apiVersion": "1.0",
                    "instanceMode": instance_mode,
                    "variants": [{
                        "runtime": "declarative",
                        "entry": "surface/main.json"
                    }],
                    "views": [{
                        "id": "full",
                        "label": "Full",
                        "fullSize": { "width": 640, "height": 480 }
                    }],
                    "defaultViewId": "full",
                    "requiredNodes": ["column", "text", "button"],
                    "actions": [{
                        "id": "refresh_price",
                        "risk": "low",
                        "offlinePolicy": "reject",
                        "concurrency": "replace_latest",
                        "idempotent": true,
                        "confirmation": false,
                        "cancelable": true,
                        "timeoutMs": 5000,
                        "progress": true
                    }]
                }
            }
        }
    });
    let mut bytes = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut bytes));
        let options: zip::write::SimpleFileOptions = zip::write::FileOptions::default();
        writer.start_file("manifest.json", options).unwrap();
        writer
            .write_all(serde_json::to_string(&manifest).unwrap().as_bytes())
            .unwrap();
        writer.start_file("bin/tool.exe", options).unwrap();
        writer.write_all(b"surface-fixture").unwrap();
        writer.start_file("art.runtime.json", options).unwrap();
        writer
            .write_all(
                br#"{"protocolVersion":"loom.art.runtime.v1","entry":{"command":"bin/tool.exe","args":[]}}"#,
            )
            .unwrap();
        writer.start_file("surface/main.json", options).unwrap();
        writer
            .write_all(serde_json::to_string(scene).unwrap().as_bytes())
            .unwrap();
        writer.finish().unwrap();
    }
    bytes
}
