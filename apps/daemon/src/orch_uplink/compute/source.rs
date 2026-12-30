//! Package transport is separate from account, enrollment and pairing clients.
use super::{client, err, UplinkResult};
use reqwest::blocking::Client;
use std::env;

pub(super) struct Source {
    pub base: String,
    #[cfg(debug_assertions)]
    test_root: Option<reqwest::Certificate>,
}

impl Source {
    pub fn configured() -> UplinkResult<Self> {
        let origin = env::var("LOOM_ORCH_PACKAGE_ORIGIN")
            .map_err(|_| err(503, "orch_package_origin_missing"))?;
        #[cfg(debug_assertions)]
        if let Some(root) = env::var_os("LOOM_TEST_ORCH_PACKAGE_CA_DER_BASE64") {
            return Self::test_origin(
                &origin,
                root.to_str().unwrap_or_default(),
                super::naccount::is_loopback_issuer_active(),
            );
        }
        Self::public(&origin)
    }

    fn public(origin: &str) -> UplinkResult<Self> {
        let base = client::validate_audience(origin)?;
        if !base.starts_with("https://") || (origin != base && origin != format!("{base}/")) {
            return Err(err(400, "orch_package_origin_invalid"));
        }
        Ok(Self {
            base,
            #[cfg(debug_assertions)]
            test_root: None,
        })
    }

    // Only debug builds using an isolated issuer may trust the smoke test's
    // ephemeral CA, and only on a literal loopback socket with an explicit port.
    #[cfg(debug_assertions)]
    fn test_origin(origin: &str, encoded: &str, isolated: bool) -> UplinkResult<Self> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let bad = || err(400, "orch_package_test_origin_invalid");
        let port = origin
            .strip_prefix("https://127.0.0.1:")
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or_else(bad)?;
        if !isolated
            || origin != format!("https://127.0.0.1:{port}")
            || encoded.is_empty()
            || encoded.len() > 8192
        {
            return Err(bad());
        }
        let der = STANDARD.decode(encoded).map_err(|_| bad())?;
        if STANDARD.encode(&der) != encoded {
            return Err(bad());
        }
        Ok(Self {
            base: origin.to_owned(),
            test_root: Some(reqwest::Certificate::from_der(&der).map_err(|_| bad())?),
        })
    }

    pub fn client(&self) -> UplinkResult<Client> {
        #[cfg(debug_assertions)]
        if let Some(root) = &self.test_root {
            return Client::builder()
                .no_proxy()
                .tls_built_in_root_certs(false)
                .add_root_certificate(root.clone())
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .map_err(|_| err(400, "orch_package_test_origin_invalid"));
        }
        Ok(client::orch_http_client(&self.base)?.into_http())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_origins_are_release_sources() {
        for origin in [
            "https://packages.example.org",
            "https://packages.example.org/",
        ] {
            assert_eq!(
                Source::public(origin).unwrap().base,
                "https://packages.example.org"
            );
        }
        for origin in [
            "http://127.0.0.1:1234",
            "https://127.0.0.1:1234",
            "https://10.0.0.1",
            "http://packages.example.org",
            "https://foo@packages.example.org",
            "https://packages.example.org/foo/..",
            "https://packages.example.org?x",
        ] {
            assert!(Source::public(origin).is_err());
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    fn test_root_is_not_an_outbound_policy_override() {
        let local = "https://127.0.0.1:1234";
        for origin in [
            "https://127.0.0.1:0",
            "https://127.0.0.1:1234/",
            "https://127.0.0.1:1234@external",
            "https://localhost:1234",
            "https://example.org",
            "http://127.0.0.1:1234",
        ] {
            assert!(Source::test_origin(origin, "YWJj", true).is_err());
        }
        assert!(Source::test_origin(local, "YWJj", false).is_err());
        assert!(Source::test_origin(local, "", true).is_err());
        assert!(Source::test_origin(local, "YWJj", true)
            .and_then(|s| s.client())
            .is_err());
    }
}
