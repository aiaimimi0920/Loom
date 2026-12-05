use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{process, ModelError};

const PROBE_INTERVAL: Duration = Duration::from_millis(100);
const MAX_ACTIVE: u8 = 4;

#[derive(Default)]
pub(super) struct LocalModelSupervisor {
    state: Mutex<Option<Session>>,
}

struct Session {
    child: process::Child,
    endpoint: Arc<Endpoint>,
    model: String,
    ready: bool,
    active: u8,
    last_done: Instant,
    startup_deadline: Instant,
    next_probe: Instant,
}

struct Endpoint {
    port: u16,
    token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_model: Option<String>,
    idle_remaining_seconds: Option<u64>,
}

pub(super) struct Lease<'a> {
    owner: &'a LocalModelSupervisor,
    endpoint: Arc<Endpoint>,
}

impl LocalModelSupervisor {
    pub fn begin(
        &self,
        runtime: &Path,
        path: &Path,
        model: &str,
        startup_budget: Duration,
    ) -> Result<Lease<'_>, ModelError> {
        let wait_deadline = Instant::now() + startup_budget;
        let mut state = loop {
            let mut guard = self.state.lock()?;
            let switching_busy = guard
                .as_mut()
                .is_some_and(|s| s.model != model && s.child.alive() && s.active > 0);
            if !switching_busy {
                break guard;
            }
            drop(guard);
            if Instant::now() >= wait_deadline {
                return Err(ModelError::Unavailable("local inference is busy"));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        if state
            .as_mut()
            .is_some_and(|s| s.model != model || !s.child.alive())
        {
            *state = None;
        }
        if state.is_none() {
            let reservation = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
            let port = reservation.local_addr()?.port();
            let token = format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            );
            drop(reservation);
            let child = process::Child::spawn(runtime, path, port, &token)?;
            let now = Instant::now();
            *state = Some(Session {
                child,
                endpoint: Arc::new(Endpoint { port, token }),
                model: model.to_owned(),
                ready: false,
                active: 0,
                last_done: now,
                startup_deadline: now + startup_budget,
                next_probe: now,
            });
        }
        let session = state.as_mut().expect("begin owns an initialized session");
        if session.active >= MAX_ACTIVE {
            return Err(ModelError::Unavailable("local inference is busy"));
        }
        session.active += 1;
        Ok(Lease {
            owner: self,
            endpoint: Arc::clone(&session.endpoint),
        })
    }

    pub fn stop(&self) -> Result<(), ModelError> {
        *self.state.lock()? = None;
        Ok(())
    }

    pub fn stop_if_model(&self, name: &str) -> Result<(), ModelError> {
        let mut state = self.state.lock()?;
        if state
            .as_ref()
            .is_some_and(|s| s.model.eq_ignore_ascii_case(name))
        {
            *state = None;
        }
        Ok(())
    }

    pub fn reap(&self, idle: Duration) -> Result<(), ModelError> {
        let mut state = self.state.lock()?;
        if state.as_mut().is_some_and(|s| {
            !s.child.alive() || (s.active == 0 && (s.last_done.elapsed() >= idle || !s.ready))
        }) {
            *state = None;
        }
        Ok(())
    }

    pub fn status(&self, idle: Duration) -> Result<Status, ModelError> {
        let mut state = self.state.lock()?;
        if state.as_mut().is_some_and(|s| !s.child.alive()) {
            *state = None;
        }
        Ok(match state.as_ref() {
            Some(s) if s.ready => Status {
                state: "running",
                active_model: Some(s.model.clone()),
                idle_remaining_seconds: (s.active == 0)
                    .then(|| idle.saturating_sub(s.last_done.elapsed()).as_secs()),
            },
            Some(s) => Status {
                state: "starting",
                active_model: Some(s.model.clone()),
                idle_remaining_seconds: None,
            },
            None => Status {
                state: "stopped",
                active_model: None,
                idle_remaining_seconds: None,
            },
        })
    }
}

impl Lease<'_> {
    pub fn connect(&self, deadline: Instant) -> Result<(String, &str, Duration), ModelError> {
        let origin = format!("http://127.0.0.1:{}", self.endpoint.port);
        let mut http = None;
        loop {
            let mut state = self.owner.state.lock()?;
            let Some(session) = state
                .as_mut()
                .filter(|s| Arc::ptr_eq(&s.endpoint, &self.endpoint))
            else {
                return Err(ModelError::Unavailable("local inference was stopped"));
            };
            let now = Instant::now();
            if !session.child.alive() || (!session.ready && now >= session.startup_deadline) {
                *state = None;
                return Err(ModelError::Unavailable(
                    "llama-server exited or did not become ready",
                ));
            }
            let remaining = deadline.saturating_duration_since(now);
            if remaining.is_zero() {
                return Err(ModelError::Unavailable("local inference timed out"));
            }
            if session.ready || now >= session.next_probe {
                // /health is public; prove kernel listener ownership before using the bearer key.
                if session.child.owns_port(self.endpoint.port) {
                    if session.ready {
                        return Ok((origin, &self.endpoint.token, remaining));
                    }
                    let client = match &http {
                        Some(client) => client,
                        None => http.insert(
                            reqwest::blocking::Client::builder()
                                .no_proxy()
                                .redirect(reqwest::redirect::Policy::none())
                                .timeout(Duration::from_millis(250))
                                .build()
                                .map_err(|_| {
                                    ModelError::Unavailable(
                                        "could not initialize local health probe",
                                    )
                                })?,
                        ),
                    };
                    session.ready = client
                        .get(format!("{origin}/health"))
                        .timeout(remaining.min(Duration::from_millis(250)))
                        .send()
                        .is_ok_and(|response| response.status() == 200);
                    if session.ready {
                        continue;
                    }
                } else if session.ready {
                    *state = None;
                    return Err(ModelError::Unavailable("local listener ownership changed"));
                }
                session.next_probe = Instant::now() + PROBE_INTERVAL;
            }
            drop(state);
            std::thread::sleep(remaining.min(PROBE_INTERVAL));
        }
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.owner.state.lock() {
            if let Some(session) = state
                .as_mut()
                .filter(|s| Arc::ptr_eq(&s.endpoint, &self.endpoint))
            {
                session.active -= 1;
                session.last_done = Instant::now();
            }
        }
    }
}
