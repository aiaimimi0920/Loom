//! One authorized Otter executor, one Hub socket. Never reconnect or replay a frame
//! here: a new tunnel requires another signed poll and a fresh Authenticate.
mod frames;
mod output;
mod pairing;
#[cfg(test)]
mod tests;
mod transfer;

use super::super::{
    client,
    direct_connect::{
        now_ms,
        socket::{open_ws_socket, WsIoStream},
    },
    err,
    identity::InstallationIdentity,
    state::PrincipalUplinkState as Owner,
    UplinkError, UplinkResult,
};
use frames::Scope;
use pairing::Pairing;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::ErrorKind,
    net::{Shutdown, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tungstenite::Message;

const LIMIT: usize = 1024 * 1024;
const QUEUE: usize = 8;

// Mirror orch-engine/builds/loom.rs. The local installer always uses :true.
pub(super) fn node_id(owner: &Owner, host: &str) -> String {
    let hash = |s: String| format!("{:x}", Sha256::digest(s));
    let id = hash(format!("{}:{host}", owner.loom_id));
    let scope = format!(
        "loom-{id}:{}:{}",
        owner.binding_version, owner.enrollment_generation
    );
    let epoch = match owner.otter_compute.get(host) {
        Some(grant) if host != crate::LOCAL_REGISTRY_HOST => {
            hash(format!("{scope}:{}", grant.compute_epoch()))
        }
        _ => hash(scope),
    };
    format!("orch-loom-{}", hash(format!("{epoch}:false")))
}

fn closed() -> UplinkError {
    err(503, "orch_otter_tunnel_closed")
}

fn enqueue(tx: &SyncSender<String>, text: String) -> UplinkResult<()> {
    tx.try_send(text).map_err(|e| match e {
        std::sync::mpsc::TrySendError::Full(_) => err(503, "orch_otter_backpressure"),
        std::sync::mpsc::TrySendError::Disconnected(_) => closed(),
    })
}

// Include handshakes still unwinding after cancellation. A reconnect cannot race
// an incomplete pairing receipt or accumulate unbounded background workers.
static RUNNING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
struct Slot(String);
impl Slot {
    fn take(node: &str) -> UplinkResult<Self> {
        let mut set = RUNNING.lock().map_err(|_| closed())?;
        if set.len() >= 127 || !set.insert(node.to_owned()) {
            return Err(err(409, "orch_otter_tunnel_busy"));
        }
        Ok(Self(node.to_owned()))
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut set) = RUNNING.lock() {
            set.remove(&self.0);
        }
    }
}

struct Stop {
    // Retain ownership until a cancelled, in-flight HTTP request also exits.
    _slot: Slot,
    cancelled: AtomicBool,
    socket: Mutex<Option<TcpStream>>,
}
impl Stop {
    fn check(&self) -> UplinkResult<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(closed());
        }
        Ok(())
    }
    fn attach(&self, stream: &WsIoStream) -> UplinkResult<()> {
        let tcp = match stream {
            WsIoStream::Plain(t) => t,
            WsIoStream::Tls(t) => t.get_ref(),
        };
        tcp.set_read_timeout(Some(Duration::from_millis(75)))
            .map_err(|_| closed())?;
        let mut socket = self.socket.lock().map_err(|_| closed())?;
        self.check()?;
        *socket = Some(tcp.try_clone().map_err(|_| closed())?);
        Ok(())
    }
    fn cancel(&self) -> bool {
        self.cancelled.store(true, Ordering::Release);
        if let Some(tcp) = self.socket.lock().ok().and_then(|mut s| s.take()) {
            let _ = tcp.shutdown(Shutdown::Both);
            return true;
        }
        false
    }
}

pub(super) struct Tunnel {
    tx: SyncSender<String>,
    rx: Receiver<String>,
    stop: Arc<Stop>,
    worker: Option<JoinHandle<UplinkResult<()>>>,
    welcomed: bool,
}

impl Tunnel {
    pub(super) fn start(root: &Path, owner: &Owner, host: &str, auth: &str) -> UplinkResult<Self> {
        let target = Pairing::new(root, owner, host)?;
        let (scope, frame) = Scope::authenticate(auth, &target.node)?;
        let stop = Arc::new(Stop {
            _slot: Slot::take(&target.node)?,
            cancelled: AtomicBool::new(false),
            socket: Mutex::new(None),
        });
        let (tx, outgoing) = sync_channel(QUEUE);
        let (incoming, rx) = sync_channel(QUEUE);
        let exit = stop.clone();
        let worker = thread::Builder::new()
            .name("orch-otter".into())
            .spawn(move || {
                let result = pump(target, frame, &scope, &exit, outgoing, incoming);
                exit.cancel();
                result
            })
            .map_err(|_| closed())?;
        Ok(Self {
            tx,
            rx,
            stop,
            worker: Some(worker),
            welcomed: false,
        })
    }

    pub(super) fn send(&self, frame: &str) -> UplinkResult<()> {
        self.stop.check()?;
        if !self.welcomed {
            return Err(err(409, "orch_otter_not_ready"));
        }
        if frame.len() > LIMIT {
            return Err(err(400, "orch_otter_frame_invalid"));
        }
        // The caller holds the shared LAN session lock. Parse, verify and route
        // only on this device's worker, never storing more than QUEUE raw frames.
        enqueue(&self.tx, frame.to_owned())
    }

    pub(super) fn poll(&mut self) -> UplinkResult<Option<String>> {
        if !self.stop.cancelled.load(Ordering::Acquire) {
            match self.rx.try_recv() {
                Ok(text) => {
                    // The pump admits nothing before the exact Welcome.
                    self.welcomed = true;
                    return Ok(Some(text));
                }
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => (),
            }
        }
        Err(self
            .worker
            .take()
            .and_then(|w| w.join().ok()?.err())
            .unwrap_or_else(closed))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let attached = self.stop.cancel();
        if let Some(worker) = self.worker.take() {
            // Wake and join active I/O now. Pending bounded HTTP/WS handshakes own
            // their slot until they exit; never stall a device poll on the network.
            if attached || worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

fn pump(
    target: Pairing,
    mut auth: Value,
    scope: &Scope,
    stop: &Arc<Stop>,
    outgoing: Receiver<String>,
    incoming: SyncSender<String>,
) -> UplinkResult<()> {
    let token = target.token(&auth["profile"], stop)?;
    stop.check()?;
    let mut ws = open_ws_socket(&target.ws).map_err(|_| closed())?;
    stop.attach(ws.get_ref())?;
    ws.set_config(|c| {
        c.max_frame_size = Some(LIMIT);
        c.max_message_size = Some(LIMIT);
        c.write_buffer_size = 0;
        c.max_write_buffer_size = LIMIT + 1024;
    });
    auth["node_token"] = Value::String(token.clone());
    let text = frames::encode(&auth)?;
    let mut output = output::Outputs::new(&target, &token, &auth["profile"]["tags"], stop);
    drop(auth);
    stop.check()?;
    ws.send(Message::Text(text)).map_err(|_| closed())?;
    let start = Instant::now();
    let mut welcomed = false;
    loop {
        stop.check()?;
        if !welcomed && start.elapsed() >= Duration::from_secs(12) {
            return Err(err(504, "orch_welcome_timeout"));
        }
        for text in outgoing.try_iter().take(QUEUE) {
            stop.check()?;
            let frame = scope.upstream(&text)?;
            if frame["type"] == "otter_output" {
                output.submit(frame, &incoming)?;
                continue;
            }
            output.observe(&frame);
            ws.send(Message::Text(frames::encode(&frame)?))
                .map_err(|_| closed())?;
        }
        output.poll(&incoming)?;
        match ws.read() {
            Ok(Message::Text(text)) => {
                let frame = scope.downstream(&text, welcomed)?;
                let text = frames::safe_reply(&frame, &token)?;
                output.observe(&frame);
                stop.check()?;
                enqueue(&incoming, text)?;
                welcomed = true;
            }
            Ok(Message::Ping(_)) => ws.flush().map_err(|_| closed())?,
            Ok(Message::Pong(_)) => (),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                ()
            }
            _ => return Err(closed()),
        }
    }
}
