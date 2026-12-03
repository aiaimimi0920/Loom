//! Socket readiness and out-of-band wakes share one OS wait. Never connect to a management
//! or TLS endpoint just to interrupt accept; a wake carries no request and consumes no slot.
use mio::{Events, Interest, Poll, Token, Waker};
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub(crate) struct ListenerEvents {
    socket: mio::net::TcpListener,
    poll: Poll,
    events: Events,
    pub(crate) wake: Arc<ListenerWake>,
}

// On Windows each Waker::wake posts an IOCP packet. Under sustained accepts the loop may
// not need to poll for a long time: keep at most one outstanding packet for all completions.
pub(crate) struct ListenerWake {
    pending: AtomicBool,
    waker: Waker,
}

impl ListenerWake {
    pub(crate) fn wake(&self) -> io::Result<()> {
        if !self.pending.swap(true, Ordering::AcqRel) {
            if let Err(error) = self.waker.wake() {
                self.pending.store(false, Ordering::Release);
                return Err(error);
            }
        }
        Ok(())
    }
}

impl ListenerEvents {
    pub(crate) fn new(socket: TcpListener) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let mut socket = mio::net::TcpListener::from_std(socket);
        let poll = Poll::new()?;
        poll.registry()
            .register(&mut socket, Token(0), Interest::READABLE)?;
        let wake = Arc::new(ListenerWake {
            pending: AtomicBool::new(false),
            waker: Waker::new(poll.registry(), Token(1))?,
        });
        Ok(Self {
            socket,
            poll,
            events: Events::with_capacity(2),
            wake,
        })
    }

    pub(crate) fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub(crate) fn accept(&self) -> io::Result<(TcpStream, SocketAddr)> {
        self.socket
            .accept()
            .map(|(stream, peer)| (stream.into(), peer))
    }

    // Call accept until WouldBlock before sleeping. Recheck all authoritative state on wake,
    // including after an interrupt, rather than treating event counts as request counts.
    pub(crate) fn wait(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self.poll.poll(&mut self.events, timeout) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(()),
            Ok(()) => {
                if self.events.iter().any(|event| event.token() == Token(1)) {
                    // Everything posted up to this point is inspected again by the caller.
                    self.wake.pending.swap(false, Ordering::AcqRel);
                }
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

/// Cloneable explicit stop signal. Dropping a handle is not a shutdown request.
#[derive(Clone)]
pub struct DaemonShutdown {
    requested: Arc<AtomicBool>,
    wake: Arc<ListenerWake>,
}

impl DaemonShutdown {
    pub(crate) fn new(listener: &ListenerEvents) -> Self {
        Self {
            requested: Arc::new(AtomicBool::new(false)),
            wake: listener.wake.clone(),
        }
    }

    pub fn request(&self) -> io::Result<()> {
        self.requested.store(true, Ordering::Release);
        self.wake.wake()
    }

    pub(crate) fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
}

// Auxiliary listeners belong to an optional service. Unlike a cloned daemon handle, dropping
// their sole owner must revoke the listener even if startup or publication returned early.
pub(crate) struct ListenerOwner {
    pub(crate) stop: Arc<AtomicBool>,
    wake: Arc<ListenerWake>,
}

impl ListenerOwner {
    pub(crate) fn new(listener: &ListenerEvents) -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            wake: listener.wake.clone(),
        }
    }

    pub(crate) fn request(&self) {
        self.stop.store(true, Ordering::Release);
        if let Err(error) = self.wake.wake() {
            eprintln!("loom listener stop wake failed: {error}");
        }
    }
}

impl Drop for ListenerOwner {
    fn drop(&mut self) {
        self.request();
    }
}

// The worker signals *after* its socket/permit work, including on unwind. A JoinHandle may
// still report !is_finished inside this destructor, so reap by the explicit completion flag.
pub(crate) struct NotifyOnFinish {
    done: Arc<AtomicBool>,
    wake: Arc<ListenerWake>,
}

impl NotifyOnFinish {
    pub(crate) fn pair(wake: &Arc<ListenerWake>) -> (Arc<AtomicBool>, Self) {
        let done = Arc::new(AtomicBool::new(false));
        (
            done.clone(),
            Self {
                done,
                wake: wake.clone(),
            },
        )
    }
}

impl Drop for NotifyOnFinish {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Err(error) = self.wake.wake() {
            eprintln!("loom listener completion wake failed: {error}");
        }
    }
}
