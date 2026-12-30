use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

pub(in crate::orch_uplink) enum WsIoStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for WsIoStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsIoStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

pub(in crate::orch_uplink) fn open_ws_socket(
    ws_url: &str,
) -> std::result::Result<tungstenite::WebSocket<WsIoStream>, String> {
    let parsed = reqwest::Url::parse(ws_url).map_err(|e| e.to_string())?;
    let host = parsed.host_str().ok_or("missing ws host")?.to_owned();
    let tls = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        other => return Err(format!("unsupported ws scheme: {other}")),
    };
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if tls { 443 } else { 80 });
    let addr = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("unable to resolve ws host")?;
    let tcp =
        TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    let io = if tls {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cfg = Arc::new(
            rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        let server_name = rustls::pki_types::ServerName::try_from(host)
            .map_err(|e| format!("invalid tls server name: {e}"))?;
        let conn = rustls::ClientConnection::new(cfg, server_name).map_err(|e| e.to_string())?;
        WsIoStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
    } else {
        WsIoStream::Plain(tcp)
    };
    let (ws, _) = tungstenite::client(ws_url, io).map_err(|e| e.to_string())?;
    let tcp = match ws.get_ref() {
        WsIoStream::Plain(tcp) => tcp,
        WsIoStream::Tls(tls) => tls.get_ref(),
    };
    tcp.set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    Ok(ws)
}
