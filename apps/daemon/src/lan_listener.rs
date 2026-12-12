//! Owned, opt-in LAN listener. State and key persist privately; every worker has
//! absolute I/O deadlines and shutdown closes active sockets before joining.
use crate::listener_events::{ListenerEvents, ListenerOwner, NotifyOnFinish};
use anyhow::{ensure, Context, Result};
use loom_local_channel::lan_tls::{self, LanIdentityDocument};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Arc, OnceLock, Weak,
    },
    thread::{self, JoinHandle},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    enabled: bool,
    host: Ipv4Addr,
    port: u16,
    identity: Option<LanIdentityDocument>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Update {
    enabled: bool,
    host: Ipv4Addr,
    port: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    enabled: bool,
    listening: bool,
    host: Ipv4Addr,
    port: u16,
    endpoint: Option<String>,
    error: Option<String>,
}

const MAX_LAN_WORKERS: usize = 32;

pub(crate) struct Server {
    owner: ListenerOwner,
    worker: Option<JoinHandle<()>>,
}
impl Server {
    fn running(&self) -> bool {
        !self.owner.stop.load(Ordering::Acquire)
            && self
                .worker
                .as_ref()
                .is_some_and(|worker| !worker.is_finished())
    }
    fn start(
        document: &Document,
        backend: SocketAddr,
        ingress: String,
        runtime: Arc<OnceLock<Weak<crate::DaemonRuntime>>>,
    ) -> Result<Self> {
        ensure!(
            backend.ip().is_loopback(),
            "LAN requires a loopback management listener"
        );
        let listener = TcpListener::bind((document.host, document.port))
            .context("Failed to bind LAN address; check IP and whether the port is in use")?;
        let mut listener = ListenerEvents::new(listener)?;
        let identity = document
            .identity
            .clone()
            .ok_or_else(|| anyhow::anyhow!("LAN identity unavailable"))?;
        identity.server()?;
        let host = listener.local_addr()?.to_string();
        let owner = ListenerOwner::new(&listener);
        let flag = Arc::clone(&owner.stop);
        let worker = thread::Builder::new()
            .name("loom-lan".into())
            .spawn(move || {
                let mut workers: Vec<(JoinHandle<()>, TcpStream, Arc<AtomicBool>)> = Vec::new();
                while !flag.load(Ordering::Acquire) {
                    let mut index = 0;
                    while index < workers.len() {
                        if workers[index].2.load(Ordering::Acquire) {
                            let _ = workers.swap_remove(index).0.join();
                        } else {
                            index += 1;
                        }
                    }
                    match listener.accept() {
                        Ok((tcp, peer)) if peer.ip().is_ipv4() => {
                            let std::net::IpAddr::V4(ip) = peer.ip() else {
                                continue;
                            };
                            if !is_lan_ipv4(ip) && !ip.is_loopback() {
                                continue;
                            }
                            if workers.len() >= MAX_LAN_WORKERS {
                                let _ = tcp.shutdown(Shutdown::Both);
                                continue;
                            }
                            if let Err(error) = tcp.set_nonblocking(false) {
                                eprintln!("loom LAN worker socket setup failed: {error}");
                                continue;
                            }
                            let Ok(interrupt) = tcp.try_clone() else {
                                continue;
                            };
                            let identity = identity.clone();
                            let ingress = ingress.clone();
                            let host = host.clone();
                            let runtime = Arc::clone(&runtime);
                            let stopped = Arc::clone(&flag);
                            let (done, completion) = NotifyOnFinish::pair(&listener.wake);
                            if let Ok(worker) = thread::Builder::new()
                                .name("loom-lan-request".into())
                                .spawn(move || {
                                    let _completion = completion;
                                    if let Ok(stream) = lan_tls::accept(&identity, tcp) {
                                        crate::lan_http::serve(
                                            stream, &host, backend, &ingress, &runtime, stopped,
                                        );
                                    }
                                })
                            {
                                workers.push((worker, interrupt, done));
                            }
                        }
                        Ok(_) => (),
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            if let Err(error) = listener.wait(None) {
                                eprintln!("loom LAN listener wait failed: {error}");
                                break;
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                flag.store(true, Ordering::Release);
                for (_, socket, _) in &workers {
                    let _ = socket.shutdown(Shutdown::Both);
                }
                for (worker, _, _) in workers {
                    let _ = worker.join();
                }
            })?;
        Ok(Self {
            owner,
            worker: Some(worker),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.owner.request();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) struct Manager {
    runtime: Arc<OnceLock<Weak<crate::DaemonRuntime>>>,
    ingress: String,
    path: PathBuf,
    backend: SocketAddr,
    document: Document,
    server: Option<Server>,
    error: Option<String>,
    discovery: Vec<Weak<SyncSender<()>>>,
}
impl Manager {
    pub fn open(path: &Path, backend: SocketAddr) -> Result<Self> {
        let document = match std::fs::File::open(path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(32769).read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= 32768, "LAN configuration too large");
                serde_json::from_slice(&bytes).context("Failed to parse LAN configuration")?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Document {
                enabled: false,
                host: suggested_host(),
                port: 8766,
                identity: None,
            },
            Err(error) => return Err(error.into()),
        };
        validate(&document)?;
        let mut manager = Self {
            runtime: Arc::new(OnceLock::new()),
            ingress: uuid::Uuid::new_v4().to_string(),
            path: path.into(),
            backend,
            document,
            server: None,
            error: None,
            discovery: Vec::new(),
        };
        if manager.document.enabled {
            match Server::start(
                &manager.document,
                backend,
                manager.ingress.clone(),
                Arc::clone(&manager.runtime),
            ) {
                Ok(server) => manager.server = Some(server),
                Err(error) => manager.error = Some(error.to_string()),
            }
        }
        Ok(manager)
    }

    // Registry owns Manager. A strong runtime here would create a permanent ownership cycle.
    pub fn bind_runtime(&self, runtime: Weak<crate::DaemonRuntime>) -> Result<()> {
        let _ = self.runtime.set(runtime);
        Ok(())
    }

    pub fn watch_discovery(&mut self, wake: Weak<SyncSender<()>>) {
        self.discovery.retain(|signal| signal.strong_count() != 0);
        self.discovery.push(wake);
    }

    fn notify_discovery(&self) {
        // Never wait under the registry lock. One pending wake is sufficient:
        // the announcer always rereads the committed listener, not an event payload.
        for signal in self.discovery.iter().filter_map(Weak::upgrade) {
            let _ = signal.try_send(());
        }
    }

    pub fn listening_host(&self) -> Option<Ipv4Addr> {
        self.server
            .as_ref()
            .filter(|server| server.running())
            .map(|_| self.document.host)
    }

    pub fn endpoint(&self) -> Option<String> {
        self.listening_host()
            .map(|host| format!("https://{host}:{}", self.document.port))
    }

    pub fn apply_public_endpoint(&self, info: &mut crate::connection_policy::PublicInfo) {
        info.endpoint = self.endpoint();
        info.discoverable = info.endpoint.is_some();
    }

    pub fn accepts_ingress(&self, value: Option<&str>) -> bool {
        self.endpoint().is_some() && value == Some(self.ingress.as_str())
    }

    pub fn announcement(
        &self,
        info: &crate::connection_policy::PublicInfo,
    ) -> Option<serde_json::Value> {
        let endpoint = self.endpoint()?;
        let mut packet = serde_json::to_value(info).ok()?;
        packet["certificate"] = self.document.identity.as_ref()?.certificate.clone().into();
        packet["endpoint"] = endpoint.into();
        Some(packet)
    }

    pub fn view(&self) -> View {
        let endpoint = self.endpoint();
        View {
            enabled: self.document.enabled,
            listening: endpoint.is_some(),
            host: self.document.host,
            port: self.document.port,
            endpoint,
            error: self.error.clone(),
        }
    }

    pub fn public_trust(&self) -> serde_json::Value {
        match (self.endpoint(), self.document.identity.as_ref()) {
            (Some(origin), Some(identity)) => serde_json::json!({
                "origin": origin, "certificate": identity.certificate,
            }),
            _ => serde_json::Value::Null,
        }
    }

    pub fn update(&mut self, input: Update) -> Result<Option<Server>> {
        let mut next = Document {
            enabled: input.enabled,
            host: input.host,
            port: input.port,
            identity: self.document.identity.clone(),
        };
        validate(&next)?;
        if next.host != self.document.host {
            next.identity = None;
        }
        if next.enabled && next.identity.is_none() {
            next.identity = Some(
                LanIdentityDocument::generate(next.host)
                    .context("Failed to generate LAN certificate")?,
            );
        }
        let unchanged = next.host == self.document.host
            && next.port == self.document.port
            && self.endpoint().is_some();
        let ingress = if unchanged {
            self.ingress.clone()
        } else {
            uuid::Uuid::new_v4().to_string()
        };
        let server = if next.enabled && !unchanged {
            Some(
                Server::start(
                    &next,
                    self.backend,
                    ingress.clone(),
                    Arc::clone(&self.runtime),
                )
                .context("Failed to start LAN listener; check whether the IP belongs to this machine and whether the port is in use")?,
            )
        } else {
            None
        };
        // Persist before replacing the live listener. Failure drops the new listener.
        crate::write_json_atomically(&self.path, &next)
            .context("Failed to save LAN settings; check data directory write permissions")?;
        // Return retired workers to the caller: never join them while holding registry.
        let changed = server.is_some() || (!next.enabled && self.server.is_some());
        let retired = if !next.enabled {
            self.server.take()
        } else if let Some(server) = server {
            self.server.replace(server)
        } else {
            None
        };
        if let Some(server) = &retired {
            server.owner.request();
        }
        self.ingress = ingress;
        self.document = next;
        self.error = None;
        if changed {
            self.notify_discovery();
        }
        Ok(retired)
    }

    pub fn stop(&mut self) -> Option<Server> {
        let server = self.server.take();
        if let Some(server) = &server {
            server.owner.request();
            self.notify_discovery();
        }
        server
    }
}

fn is_lan_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_private() || (ip.octets()[0] == 100 && (ip.octets()[1] & 0b1100_0000) == 64)
}

fn validate(document: &Document) -> Result<()> {
    ensure!(
        is_lan_ipv4(document.host) || document.host.is_loopback(),
        "Select a local LAN IPv4 address"
    );
    ensure!(
        !document.enabled || is_lan_ipv4(document.host) || cfg!(test),
        "Enter a local LAN IP address rather than 127.0.0.1"
    );
    ensure!(document.port >= 1024, "LAN port must be 1024-65535");
    Ok(())
}
fn suggested_host() -> Ipv4Addr {
    // UDP connect selects a route without sending a packet or contacting this address.
    UdpSocket::bind("0.0.0.0:0")
        .ok()
        .and_then(|socket| {
            socket.connect("192.0.2.1:9").ok()?;
            match socket.local_addr().ok()?.ip() {
                std::net::IpAddr::V4(ip) if is_lan_ipv4(ip) => Some(ip),
                _ => None,
            }
        })
        .unwrap_or(Ipv4Addr::LOCALHOST)
}
