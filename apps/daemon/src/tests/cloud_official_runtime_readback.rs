mod official_runtime_readback {
    use crate::asset_library::{self, candidates, OfficialArtTrial};
    use crate::naccount::Result as StoreResult;
    use anyhow::{ensure, Context, Result};
    use loom_plugin_security::official_publisher_pin;
    use loom_protocol::{PackageTrustStatus, PublisherTrustRecord};
    use loom_tool_registry::{
        framework::FrameworkRegistry, install::verify_installed_trusted_mcp_dependency,
    };
    use semver::{Version, VersionReq};
    use serde::Deserialize;
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeMap, fs::File, io::Read, path::PathBuf};

    const FRAMEWORKS: [&str; 4] = ["process", "mcp", "cloud_api", "workflow"];
    const STOCK_ID: &str = "stock-api";
    const STOCK_QUALIFIED: &str = "neuro.official/stock-api";
    const STOCK_VERSION: Version = Version::new(2, 9, 0);

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct ReleasePin {
        key_id: String,
        public_key: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Readback {
        pin: ReleasePin,
        artifacts: BTreeMap<String, Artifact>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Artifact {
        version: String,
        sha256: String,
    }

    impl Readback {
        fn validate(&self) -> Result<()> {
            ensure!(
                self.artifacts.len() == FRAMEWORKS.len() + 1,
                "expected exactly four frameworks and stock-api"
            );
            for id in FRAMEWORKS.into_iter().chain([STOCK_ID]) {
                let expected = self
                    .artifacts
                    .get(id)
                    .with_context(|| format!("missing {id}"))?;
                let version = Version::parse(&expected.version)
                    .with_context(|| format!("invalid {id} version"))?;
                ensure!(
                    id != STOCK_ID || version == STOCK_VERSION,
                    "stock-api must be 2.9.0"
                );
                ensure!(
                    expected.sha256.len() == 64
                        && expected
                            .sha256
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                    "invalid {id} SHA-256"
                );
            }
            Ok(())
        }

        fn verify_pin(&self, pin: &PublisherTrustRecord) -> Result<()> {
            ensure!(
                pin.publisher_id == "neuro.official"
                    && !pin.revoked
                    && pin.key_id == self.pin.key_id
                    && pin.public_key == self.pin.public_key,
                "the signed-off public pin differs from the built Loom pin"
            );
            Ok(())
        }
    }

    fn checked_bytes(
        id: &str,
        expected: &Artifact,
        reply: StoreResult<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let bytes = reply.map_err(|error| {
            anyhow::anyhow!("{id} download: HTTP {} {}", error.status, error.code)
        })?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == expected.sha256,
            "{id} download SHA-256 differs from the reviewed package"
        );
        Ok(bytes)
    }

    fn verify(
        expected: &Readback,
        registry: &FrameworkRegistry,
        root: &std::path::Path,
        load_framework: impl Fn(&str) -> StoreResult<Vec<u8>>,
        load_stock: impl Fn() -> StoreResult<Vec<u8>>,
        surface: &str,
    ) -> Result<()> {
        expected.validate()?;
        for id in FRAMEWORKS {
            let artifact = &expected.artifacts[id];
            let zip = checked_bytes(id, artifact, load_framework(id))?;
            let version = VersionReq::parse(&format!("={}", artifact.version))?;
            let qualified = format!("neuro.official/{id}");
            let status = registry.install_trusted_dependency(&zip, id, &qualified, &version)?;
            ensure!(
                status.qualified_id == qualified
                    && status.version.as_deref() == Some(artifact.version.as_str())
                    && status.ready
                    && status.trust_status == PackageTrustStatus::Trusted,
                "{id}: exact trusted framework not ready"
            );
            println!(
                "OFFICIAL_RUNTIME_READBACK {surface} {qualified} {} {}",
                artifact.version, artifact.sha256
            );
        }
        let artifact = &expected.artifacts[STOCK_ID];
        let zip = checked_bytes(STOCK_ID, artifact, load_stock())?;
        let server = loom_mcp::package::install_trusted_server_dependency(
            root,
            &zip,
            STOCK_QUALIFIED,
            &STOCK_VERSION,
            |_| Ok(()),
        )?;
        ensure!(
            server.credential_bindings.is_empty(),
            "unexpected stock MCP credential binding"
        );
        verify_installed_trusted_mcp_dependency(root, &server)?;
        println!(
            "OFFICIAL_RUNTIME_READBACK {surface} {STOCK_QUALIFIED} {} {}",
            artifact.version, artifact.sha256
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires reviewed release digests, the official public pin, and live AssetLibrary"]
    fn production_official_runtime_readback() -> Result<()> {
        ensure!(
            cfg!(target_arch = "x86_64"),
            "use the Windows x64 release workspace"
        );
        let receipt = PathBuf::from(
            std::env::var_os("LOOM_OFFICIAL_RUNTIME_READBACK")
                .context("provide a reviewed public receipt")?,
        );
        ensure!(receipt.is_absolute(), "use an absolute receipt path");
        let mut bytes = Vec::new();
        File::open(receipt)?.take(8193).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 8192, "public receipt exceeds 8 KiB");
        let expected: Readback = serde_json::from_slice(&bytes)?;
        expected.validate()?;
        let pin = official_publisher_pin()?.context("official publisher pin is not enrolled")?;
        ensure!(
            !pin.key_id.starts_with("trial-only-"),
            "trial key is not a production pin"
        );
        expected.verify_pin(&pin)?;
        let root = tempfile::tempdir()?;
        let registry = FrameworkRegistry::new(root.path());
        ensure!(
            registry.trust_store()?.publishers == [pin],
            "fresh profile did not inherit the build pin"
        );
        verify(
            &expected,
            &registry,
            root.path(),
            asset_library::frameworks::load,
            || {
                candidates::load_dependency(
                    root.path(),
                    candidates::DependencyKind::Mcp,
                    STOCK_QUALIFIED,
                    &VersionReq::parse("=2.9.0").unwrap(),
                )
                .map(|result| result.bytes)
            },
            "production",
        )
    }

    pub(super) fn verify_local(trial: &OfficialArtTrial, config: &Value) -> Result<()> {
        let mut expected: Readback = serde_json::from_value(config["runtimeReadback"].clone())?;
        let pin: PublisherTrustRecord = serde_json::from_value(config["testPublicKey"].clone())?;
        ensure!(
            pin.key_id.starts_with("trial-only-"),
            "use an isolated trial key"
        );
        expected.verify_pin(&pin)?;
        let root = tempfile::tempdir()?;
        let registry = FrameworkRegistry::new(root.path());
        registry.trust_publisher(pin)?;
        let load_stock = || {
            candidates::load_trial_dependency(
                trial,
                candidates::DependencyKind::Mcp,
                STOCK_QUALIFIED,
                &VersionReq::parse("=2.9.0").unwrap(),
            )
            .map(|result| result.bytes)
        };
        let bad = Artifact {
            sha256: "0".repeat(64),
            version: STOCK_VERSION.to_string(),
        };
        assert!(checked_bytes(STOCK_ID, &bad, load_stock())
            .unwrap_err()
            .to_string()
            .contains("SHA-256 differs"));
        let reviewed = expected
            .artifacts
            .remove("workflow")
            .context("missing local workflow ZIP")?;
        assert!(expected.validate().is_err());
        expected.artifacts.insert("workflow".into(), reviewed);
        verify(
            &expected,
            &registry,
            root.path(),
            |id| trial.framework(id),
            load_stock,
            "local-trial",
        )
    }
}
