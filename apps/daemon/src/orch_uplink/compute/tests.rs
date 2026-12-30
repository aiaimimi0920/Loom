use super::*;
use std::fs;

#[test]
fn herdr_requires_explicit_unchanged_private_configuration() {
    let home = tempfile::tempdir().unwrap();
    let control = home.path().join("control");
    let projects = home.path().join("projects");
    for dir in [&control, &projects] {
        fs::create_dir(dir).unwrap();
        let path = dir.join("herdr.toml");
        fs::write(&path, "untrusted").unwrap();
        assert!(herdr::Config::approve(&control, &projects, path).is_err());
    }
    let path = home.path().join("config.toml");
    fs::write(&path, "trusted").unwrap();
    let config = herdr::Config::approve(&control, &projects, path.clone());
    if !cfg!(windows) {
        assert!(config.is_err());
        return;
    }
    let config = config.unwrap();
    let copy = config.snapshot(&control, &projects, &control).unwrap();
    fs::write(&path, "different").unwrap();
    assert_eq!(
        config
            .snapshot(&control, &projects, &control)
            .unwrap_err()
            .code,
        "orch_herdr_config_changed"
    );
    assert_eq!(fs::read_to_string(copy).unwrap(), "trusted");
}

fn owner() -> Owner {
    Owner {
        issuer: "https://issuer.test".into(),
        principal: "owner".into(),
        audience: "https://orch.test".into(),
        loom_id: format!("loom-{}", "1".repeat(64)),
        workspace: Some("a".repeat(64)),
        binding_version: 1,
        enrollment_generation: 2,
        can_execute: true,
        ..Default::default()
    }
}

#[test]
fn stale_authority_cannot_resume_a_local_executor() {
    let original = owner();
    assert!(matches(&original, &original));
    assert!(check_restore(Some(&original), &original).is_err());
    for other in [
        Owner {
            principal: "someone else".into(),
            ..owner()
        },
        Owner {
            audience: "https://other.test".into(),
            ..owner()
        },
        Owner {
            workspace: None,
            ..owner()
        },
        Owner {
            can_execute: false,
            ..owner()
        },
        Owner {
            halted_reason: Some("revoked".into()),
            ..owner()
        },
        Owner {
            binding_version: 2,
            ..owner()
        },
        Owner {
            enrollment_generation: 3,
            ..owner()
        },
    ] {
        assert!(!matches(&other, &original));
    }
    let node = process::local_node(&original);
    assert_ne!(
        node,
        process::local_node(&Owner {
            enrollment_generation: 3,
            ..owner()
        })
    );
    assert_ne!(
        node,
        process::local_node(&Owner {
            binding_version: 2,
            ..owner()
        })
    );
}

#[test]
fn no_caller_supplied_package_url_key_or_command() {
    for body in [
        json!({"platform":"linux-x86_64","url":"https://other.test"}),
        json!({"platform":"windows-x86_64","publicKey":"untrusted"}),
    ] {
        assert!(serde_json::from_value::<Prepare>(body).is_err());
    }
    assert!(serde_json::from_value::<Enable>(
        json!({"projectsRoot":"C:/projects","command":"other.exe"})
    )
    .is_err());
    for platform in [
        "../linux-x86_64",
        "linux-x86_64/other",
        "windows-amd64",
        "macos",
        "linux-aarch64.json",
    ] {
        assert!(package::check_platform(platform).is_err());
    }
    assert!(client::validate_audience("https://127.0.0.1").is_err());
    assert!(client::validate_audience("https://192.168.0.1").is_err());
    assert!(client::validate_audience("https://example.test/other").is_err());
}

#[test]
fn managed_projects_exclude_empty_parent_and_control_store() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("control");
    let projects = home.path().join("projects");
    fs::create_dir_all(root.join("settings")).unwrap();
    fs::create_dir(&projects).unwrap();
    for bad in [home.path(), &root, &projects, Path::new("relative")] {
        assert!(process::validate(&root, bad).is_err());
    }
    fs::create_dir(projects.join("project")).unwrap();
    assert_eq!(process::validate(&root, &projects).unwrap(), projects);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, projects.join("other")).unwrap();
        assert!(process::validate(&root, &projects).is_err());
    }
}
