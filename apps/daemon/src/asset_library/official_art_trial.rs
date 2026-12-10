//! Loopback transport for the external official-Art trial; it is absent from production binaries.
use super::{frameworks, prepare_trial_install, InstallPackage, Result};
use loom_tool_registry::framework::FRAMEWORK_PACKAGE_MAX_BYTES;
use serde_json::Value;
use std::{path::Path, time::Duration};

pub(crate) struct OfficialArtTrial {
    pub(super) client: reqwest::blocking::Client,
    pub(super) origin: String,
    config: Value,
}

impl OfficialArtTrial {
    pub(crate) fn new(mut config: Value, download_root: &Path) -> Self {
        let origin = config["origin"].as_str().unwrap().to_owned();
        let url = reqwest::Url::parse(&origin).unwrap();
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.origin().ascii_serialization(), origin);
        assert_eq!(config["mode"], "local-trial-only");
        config["downloadRoot"] = serde_json::json!(download_root);
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();
        Self {
            client,
            origin,
            config,
        }
    }

    pub(crate) fn package(&self, selection: Value) -> Result<InstallPackage> {
        let mut config = self.config.clone();
        for field in ["publicationId", "kind", "sha256"] {
            config[field] = selection[field].clone();
        }
        prepare_trial_install(&config)
    }

    pub(crate) fn framework(&self, id: &str) -> Result<Vec<u8>> {
        let (id, _) = frameworks::official_framework(id).expect("known framework");
        self.release(
            &format!("/v1/catalog/loom-frameworks/windows-x64/{id}.zip"),
            FRAMEWORK_PACKAGE_MAX_BYTES,
            "asset_library_framework_unavailable",
        )
    }

    pub(super) fn release(
        &self,
        path: &str,
        max_bytes: u64,
        not_found: &'static str,
    ) -> Result<Vec<u8>> {
        frameworks::fetch_release_zip(
            self.client.get(format!("{}{path}", self.origin)),
            max_bytes,
            not_found,
        )
    }
}
