//! Check compiled identities, not filenames: the entry point itself must reject rebinding.
use serde_json::Value;
use std::process::Command;

fn health(exe: &str, args: &[&str]) -> Value {
    let output = Command::new(exe)
        .args(args)
        .arg("--loom-health-check")
        .arg("self_test")
        .output()
        .expect("start runtime host");
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).expect("structured framework response")
}

#[test]
fn each_packaged_host_has_a_fixed_identity_even_without_manifest_args() {
    for (id, exe) in [
        ("process", env!("CARGO_BIN_EXE_loom-framework-process")),
        ("cloud_api", env!("CARGO_BIN_EXE_loom-framework-cloud-api")),
        ("workflow", env!("CARGO_BIN_EXE_loom-framework-workflow")),
        ("mcp", env!("CARGO_BIN_EXE_loom-framework-mcp")),
    ] {
        for args in [vec![], vec!["--stdio", "--framework-id", id]] {
            let reply = health(exe, &args);
            assert_eq!(reply["status"], "success", "{reply}");
            assert_eq!(reply["output"]["frameworkId"], id);
        }
        let other = if id == "mcp" { "workflow" } else { "mcp" };
        let reply = health(exe, &["--framework-id", other]);
        assert_eq!(reply["status"], "error", "{reply}");
        assert_eq!(reply["error"]["code"], "framework_runtime_host_error");
    }
}

#[test]
fn standalone_host_remains_selectable() {
    let host = env!("CARGO_BIN_EXE_loom-framework-runtime-host");
    for (args, expected) in [
        (&[][..], Value::Null),
        (&["--framework-id", "process"][..], Value::from("process")),
    ] {
        let reply = health(host, args);
        assert_eq!(reply["status"], "success", "{reply}");
        assert_eq!(reply["output"]["healthy"], true, "{reply}");
        assert_eq!(reply["output"]["command"], "self_test", "{reply}");
        assert_eq!(
            reply["output"].get("frameworkId"),
            Some(&expected),
            "{reply}"
        );
    }
}
