//! Opt-in, one-hop LAN announcements. An announcement is a hint, never an authentication proof.
use crate::SharedDeviceRegistryStore;
use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{mpsc, Arc, TryLockError},
    thread,
    time::Duration,
};

const DISCOVERY_ADDRESS: &str = "255.255.255.255:49779";

pub(crate) struct Announcer {
    // The manager holds only weak subscriptions. Dropping this owner interrupts
    // both timed and indefinite receives without taking the registry lock.
    wake: Option<Arc<mpsc::SyncSender<()>>>,
    worker: Option<thread::JoinHandle<()>>,
    #[cfg(test)]
    pub(crate) dormant: mpsc::Receiver<()>,
}

#[derive(Default)]
struct BroadcastSocket(Option<(Ipv4Addr, UdpSocket)>);

impl BroadcastSocket {
    fn send(
        &mut self,
        host: Ipv4Addr,
        destination: SocketAddr,
        packet: &[u8],
    ) -> std::io::Result<()> {
        let socket = if let Some((_, socket)) = self.0.take().filter(|(ip, _)| *ip == host) {
            socket
        } else {
            // Never let a failed rebind fall back to a VPN or the previous interface.
            let socket = UdpSocket::bind((host, 0))?;
            socket.set_broadcast(true)?;
            socket.set_ttl(1)?;
            socket.set_write_timeout(Some(Duration::from_millis(100)))?;
            socket
        };
        socket.send_to(packet, destination)?;
        self.0 = Some((host, socket));
        Ok(())
    }
}

impl Announcer {
    pub fn start(registry: SharedDeviceRegistryStore) -> std::io::Result<Self> {
        Self::start_to(
            registry,
            DISCOVERY_ADDRESS.parse().expect("static discovery address"),
            Duration::from_secs(2),
        )
    }

    fn start_to(
        registry: SharedDeviceRegistryStore,
        destination: SocketAddr,
        interval: Duration,
    ) -> std::io::Result<Self> {
        let (wake, wait) = mpsc::sync_channel(1);
        let wake = Arc::new(wake);
        let mut subscription = Some(Arc::downgrade(&wake));
        #[cfg(test)]
        let (idle, dormant) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("loom-discovery".into())
            .spawn(move || {
                let mut socket = BroadcastSocket::default();
                loop {
                    let mut delay = interval;
                    let announcement = match registry.try_lock() {
                        Ok(mut store) => {
                            // Subscribe and observe in the same critical section so
                            // activation cannot race the transition to dormant.
                            if let Some(signal) = subscription.take() {
                                store.lan.watch_discovery(signal);
                            }
                            // An update may have raced the previous timeout. Its
                            // wake is already covered by this locked observation.
                            if matches!(wait.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                                break;
                            }
                            let Some(host) = store.lan.listening_host() else {
                                drop(store);
                                socket.0 = None;
                                #[cfg(test)]
                                let _ = idle.try_send(());
                                if wait.recv().is_err() {
                                    break;
                                }
                                continue;
                            };
                            store
                                .lan
                                .announcement(&store.connection_info())
                                .map(|info| (host, info))
                        }
                        Err(TryLockError::WouldBlock) => {
                            // A settings update can still hold the lock when it wakes us.
                            delay = interval.min(Duration::from_millis(250));
                            None
                        }
                        Err(TryLockError::Poisoned(_)) => {
                            eprintln!("loom discovery stopped: device registry lock poisoned");
                            break;
                        }
                    };
                    if let Some((host, info)) = announcement {
                        if let Ok(packet) = serde_json::to_vec(&info) {
                            if packet.len() <= 8192 {
                                // Best-effort hint. Failure retires the socket and
                                // the next active tick retries on the current host.
                                let _ = socket.send(host, destination, &packet);
                            }
                        }
                    }
                    if matches!(
                        wait.recv_timeout(delay),
                        Err(mpsc::RecvTimeoutError::Disconnected)
                    ) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            wake: Some(wake),
            worker: Some(worker),
            #[cfg(test)]
            dormant,
        })
    }
}

#[cfg(test)]
pub(crate) fn start_test_announcer(
    registry: SharedDeviceRegistryStore,
    destination: SocketAddr,
) -> std::io::Result<Announcer> {
    Announcer::start_to(registry, destination, Duration::from_millis(30))
}

impl Drop for Announcer {
    fn drop(&mut self) {
        drop(self.wake.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
