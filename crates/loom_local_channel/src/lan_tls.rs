//! Separate opt-in LAN HTTPS identity; never reuse the private local bridge token.
use crate::DeadlineStream;
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    ClientConfig, ClientConnection, DigitallySignedStruct, RootCertStore, ServerConfig,
    ServerConnection, SignatureScheme, StreamOwned,
};
use serde::{Deserialize, Serialize};
use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

pub type LanStream = StreamOwned<ServerConnection, DeadlineStream>;

// Intentionally no Debug: the persisted document contains a private key.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanIdentityDocument {
    pub certificate: String,
    private_key: String,
}

impl LanIdentityDocument {
    pub fn generate(host: Ipv4Addr) -> Result<Self> {
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec![host.to_string()])?;
        Ok(Self {
            certificate: STANDARD.encode(cert.der()),
            private_key: STANDARD.encode(signing_key.serialize_der()),
        })
    }

    pub fn server(&self) -> Result<Arc<ServerConfig>> {
        ensure!(
            self.certificate.len() <= 8192 && self.private_key.len() <= 8192,
            "LAN identity exceeds limit"
        );
        let cert = STANDARD
            .decode(&self.certificate)
            .map_err(|_| anyhow::anyhow!("Invalid LAN certificate"))?;
        let key = STANDARD
            .decode(&self.private_key)
            .map_err(|_| anyhow::anyhow!("Invalid LAN key"))?;
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_protocol_versions(&[&rustls::version::TLS13])?
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(cert)],
                    PrivatePkcs8KeyDer::from(key).into(),
                )
                .map_err(|_| anyhow::anyhow!("Invalid LAN TLS identity"))?;
        Ok(Arc::new(config))
    }
}

pub fn accept(identity: &LanIdentityDocument, tcp: TcpStream) -> Result<LanStream> {
    let mut stream = DeadlineStream::new(tcp, Instant::now() + Duration::from_secs(5))?;
    let mut tls = ServerConnection::new(identity.server()?)?;
    while tls.is_handshaking() {
        tls.complete_io(&mut stream)?;
    }
    // The same absolute deadline also covers the complete incoming HTTP request.
    Ok(StreamOwned::new(tls, stream))
}

#[derive(Debug)]
struct LanLeafDiscoveryVerifier;

impl ServerCertVerifier for LanLeafDiscoveryVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if !intermediates.is_empty()
            || end_entity.as_ref().is_empty()
            || end_entity.as_ref().len() > 6144
        {
            return Err(rustls::Error::General(
                "Invalid LAN peer leaf certificate".into(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General(
            "TLS 1.2 is disabled for LAN peers".into(),
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Captures a self-signed LAN peer leaf certificate over a bounded TLS 1.3 handshake
/// for administrator-initiated pairing; subsequent traffic still uses pinned roots.
pub fn probe_lan_peer_certificate(address: SocketAddr, server_name: &str) -> Result<String> {
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(LanLeafDiscoveryVerifier))
            .with_no_client_auth();
    let timeout = Duration::from_secs(3);
    let deadline = Instant::now() + timeout;
    let tcp = TcpStream::connect_timeout(&address, timeout).context("Connect LAN peer TLS")?;
    let mut stream = DeadlineStream::new(tcp, deadline)?;
    let name = ServerName::try_from(server_name.to_owned())
        .map_err(|_| anyhow::anyhow!("Invalid LAN peer server name"))?;
    let mut tls = ClientConnection::new(Arc::new(config), name)?;
    while tls.is_handshaking() {
        tls.complete_io(&mut stream)?;
    }
    let leaf = tls
        .peer_certificates()
        .and_then(|chain| chain.first())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing LAN peer leaf certificate"))?;
    ensure!(
        leaf.as_ref().len() <= 6144,
        "LAN peer certificate exceeds size limit"
    );
    let mut roots = RootCertStore::empty();
    roots
        .add(leaf.clone())
        .context("Validate LAN peer X.509 certificate")?;
    Ok(STANDARD.encode(leaf.as_ref()))
}
