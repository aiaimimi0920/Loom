const OFFICIAL_PROCESS_FIXTURE: &str = "neuro.official/process";
const FRAMEWORK_PARENT_FIXTURE: &str = "publisher.test/framework-parent";

struct FrameworkDependencyFixture {
    root: tempfile::TempDir,
    runtime: DaemonRuntime,
    parent: Vec<u8>,
    key: loom_plugin_security::SigningKeyDocument,
    official_key: loom_plugin_security::SigningKeyDocument,
}

impl FrameworkDependencyFixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let runtime = test_daemon_runtime(root.path(), None);
        let key = loom_plugin_security::generate_signing_key("art-with-missing-framework");
        let official_key = loom_plugin_security::generate_signing_key("framework-publisher");
        for (publisher_id, key) in [("neuro.official", &official_key), ("publisher.test", &key)] {
            runtime
                .framework_registry
                .trust_publisher(PublisherTrustRecord {
                    publisher_id: publisher_id.into(),
                    key_id: key.key_id.clone(),
                    public_key: key.public_key.clone(),
                    revoked: false,
                })
                .unwrap();
        }
        let parent = cloud_graph_art_with_dependencies(
            root.path(),
            "framework-parent",
            json!({"frameworkVersion":"^1"}),
            &key,
        );
        Self {
            root,
            runtime,
            parent,
            key,
            official_key,
        }
    }

    fn install(
        &self,
        download: impl FnMut(&str) -> crate::naccount::Result<Vec<u8>>,
    ) -> (u16, String) {
        let plan = loom_tool_registry::install::plan_trusted_art_dependencies(
            &self.parent,
            self.root.path(),
        )
        .unwrap();
        cloud_test_art_installer(self.root.path(), &self.runtime)
            .install_from_sources(
                &self.parent,
                plan,
                |_, _, _| panic!("unexpected catalog lookup"),
                download,
            )
            .unwrap()
    }

    fn parent(&self) -> Option<ToolDefinition> {
        self.runtime
            .tool_registry
            .get_tool(FRAMEWORK_PARENT_FIXTURE)
            .unwrap()
    }

    fn package(&self, id: &str, version: &str, publisher: &str) -> Vec<u8> {
        let key = if publisher == "neuro.official" {
            &self.official_key
        } else {
            &self.key
        };
        signed_framework_package_zip_for(id, version, publisher, key)
    }
}

#[test]
fn asset_library_framework_dependency_installs_first_and_locks_exact_framework() {
    let f = FrameworkDependencyFixture::new();
    let (status, body) = f.install(|id| {
        assert_eq!(id, "process");
        assert!(f.parent().is_none());
        assert!(!f
            .runtime
            .framework_registry
            .is_installed(OFFICIAL_PROCESS_FIXTURE));
        Ok(f.package("process", "1.2.0", "neuro.official"))
    });
    assert_eq!(status, 200, "{body}");
    let installed = f.parent().unwrap();
    let lock_path = installed.metadata.as_ref().unwrap()["artPackage"]["lockfile"]
        .as_str()
        .unwrap();
    let lock: Value = serde_json::from_slice(&fs::read(lock_path).unwrap()).unwrap();
    let resolved = &lock["resolved"][0];
    assert_eq!(resolved["id"], OFFICIAL_PROCESS_FIXTURE);
    assert_eq!(resolved["version"], "1.2.0");
    assert_eq!(resolved["sha256"].as_str().unwrap().len(), 64);
    let (status, body) = f.install(|_| panic!("trusted compatible framework must be reused"));
    assert_eq!(status, 200, "{body}");
}

#[test]
fn asset_library_framework_dependency_rejects_wrong_identity_version_or_signer() {
    let f = FrameworkDependencyFixture::new();
    let unknown = loom_plugin_security::generate_signing_key("unknown-framework-key");
    let bundles = [
        f.package("process", "1.0.0", "publisher.test"),
        f.package("mcp", "1.0.0", "neuro.official"),
        f.package("process", "2.0.0", "neuro.official"),
        signed_framework_package_zip_for("process", "1.0.0", "neuro.official", &unknown),
        framework_package_zip("process", "1.0.0"),
    ];
    let revoked = f.package("process", "1.0.0", "neuro.official");
    let reject = |download: Vec<u8>| {
        let (status, body) = f.install(|_| Ok(download.clone()));
        assert_eq!(status, 409, "{body}");
        assert!(body.contains("asset_library_framework_package_rejected"));
        assert!(!f.runtime.framework_registry.is_installed("process"));
        assert!(f.parent().is_none());
    };
    for bundle in bundles {
        reject(bundle);
    }
    f.runtime
        .framework_registry
        .revoke_publisher("neuro.official", &f.official_key.key_id)
        .unwrap();
    reject(revoked);
}

#[test]
fn asset_library_framework_dependency_does_not_override_a_concurrent_install_or_disabled_state() {
    let f = FrameworkDependencyFixture::new();
    let registry = &f.runtime.framework_registry;
    let (status, body) = f.install(|_| {
        registry
            .install_framework_package_from_zip(&f.package("process", "1.1.0", "publisher.test"))
            .unwrap();
        Ok(f.package("process", "1.0.0", "neuro.official"))
    });
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("asset_library_framework_package_rejected"));
    assert!(registry.is_enabled("publisher.test/process"));
    assert!(!registry.is_installed(OFFICIAL_PROCESS_FIXTURE));
    registry.disable("publisher.test/process").unwrap();
    let (status, body) = f.install(|_| panic!("disabled framework must not be overwritten"));
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("asset_library_framework_dependency_conflict"));
    assert!(!registry.is_enabled("publisher.test/process"));
    assert!(f.parent().is_none());
}
