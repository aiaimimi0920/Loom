//! Real daemon listener and HTTP admission against a synthetic, per-test Gateway.
//! Never inherit a daemon token, discovery manifest, provider secret or persistent profile.
use super::*;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::thread;

pub(super) struct Daemon {
    address: SocketAddr,
    token: String,
    client: reqwest::blocking::Client,
    shutdown: crate::DaemonShutdown,
    worker: Option<thread::JoinHandle<anyhow::Result<()>>>,
    _root: tempfile::TempDir,
}

impl Daemon {
    pub(super) fn start(listener: &TcpListener) -> Self {
        let root = tempfile::tempdir().unwrap();
        let token = Uuid::new_v4().simple().to_string();
        let config = crate::DaemonConfig::localhost(0)
            .with_control_plane_root(root.path().join("control"))
            .with_configuration_root(root.path().join("configuration"))
            .with_manifest_dir(root.path().join("manifest"))
            .with_bounded_request_executor(2, 8)
            .with_bearer_token(&token)
            .with_ai_gateway(AiGatewayConfig::Gateway(AiGatewayEndpointConfig {
                base_url: format!("http://{}", listener.local_addr().unwrap()),
                auth_token: Some("fixture-bearer".into()),
                default_model: Some("chat-only".into()),
                timeout: Duration::from_secs(5),
            }));
        let daemon = crate::LoomDaemon::bind(config).unwrap();
        let address = daemon.local_addr().unwrap();
        let shutdown = daemon.shutdown_handle();
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(root.path().join("manifest/loom.json")).unwrap())
                .unwrap();
        assert_eq!(
            manifest["transport"]["baseUrl"],
            format!("http://{address}")
        );
        assert_eq!(manifest["transport"]["auth"], "bearer");
        assert!(manifest["transport"]["authToken"] == token);
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        Self {
            address,
            token,
            client,
            shutdown,
            worker: Some(thread::spawn(move || daemon.serve())),
            _root: root,
        }
    }

    fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        payload: Option<&Value>,
        expected: u16,
    ) -> Value {
        let mut req = self
            .client
            .request(method, format!("http://{}{path}", self.address))
            .bearer_auth(&self.token);
        if let Some(body) = payload {
            req = req.json(body);
        }
        let response = req.send().unwrap();
        assert_eq!(response.status().as_u16(), expected, "{path}");
        response.json().unwrap()
    }

    pub(super) fn post(&self, path: &str, body: &Value, status: u16) -> Value {
        self.call(reqwest::Method::POST, path, Some(body), status)
    }

    pub(super) fn get(&self, path: &str) -> Value {
        self.call(reqwest::Method::GET, path, None, 200)
    }

    pub(super) fn enable(&self) -> Value {
        assert_eq!(
            self.get("/v1/otter/identity")["protocolVersion"],
            "loom.connection.v1"
        );
        assert!(self.get(CAPS).get("operations").is_none());
        let config = self.get(CONFIG);
        let update = json!({"expectedConfigId":config["configId"],"enabled":true,"allowLocalAdmin":true,
            "allowedDeviceIds":[],"channel":"gateway1","model":"fixture","timeoutSeconds":10});
        let saved = self.call(reqwest::Method::PUT, CONFIG, Some(&update), 200);
        assert_eq!(saved["enabled"], true);
        let caps = self.get(CAPS);
        assert_eq!(caps["authorized"], true);
        assert_eq!(caps["polishModel"], "");
        assert_eq!(caps["verification"], "unverified");
        assert_eq!(caps["trialOnly"], true);
        assert!(caps.get("verifiedOperations").is_none());
        caps
    }

    // A client waiting to upload must receive a denial without disclosing any body bytes.
    fn refused_before_body(&self, path: &str, header: &str, len: usize, status: u16) {
        let mut stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(3)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(stream,"POST {path} HTTP/1.1\r\nHost: {}\r\n{header}\r\nContent-Type: application/json\r\nContent-Length: {len}\r\n\r\n",self.address).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with(&format!("HTTP/1.1 {status} ")));
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.shutdown.request();
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !thread::panicking() {
                result.unwrap().unwrap();
            }
        }
    }
}

pub(super) fn gateway_request(listener: &TcpListener, path: &str, deadline: Instant) -> TcpStream {
    let mut stream = loop {
        assert!(Instant::now() < deadline, "no request for {path}");
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::yield_now(),
            Err(e) => panic!("{e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let req = if path == "/v1/images/edits" {
        read_multipart_edit(&mut stream)
    } else {
        let crate::HttpReadOutcome::Request(raw) = crate::read_http_request(&mut stream).unwrap()
        else {
            panic!("expected request")
        };
        ParsedHttpRequest::from_raw(raw)
    };
    assert_eq!(req.path, path);
    assert!(req.has_bearer("fixture-bearer"));
    stream
}

// The daemon's own HTTP reader requires a UTF-8 body. Only the mock upstream
// accepts raw PNG bytes, and these tiny fixtures never need a large buffer.
fn read_multipart_edit(stream: &mut TcpStream) -> ParsedHttpRequest {
    let mut reader = BufReader::new(stream.take(64 * 1024));
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        assert_ne!(reader.read_until(b'\n', &mut headers).unwrap(), 0);
    }
    let req = ParsedHttpRequest::from_raw(headers);
    assert_eq!(req.method, "POST");
    let boundary = req
        .header("content-type")
        .unwrap()
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let len: usize = req.header("content-length").unwrap().parse().unwrap();
    assert!(len <= 64 * 1024);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    assert!(body.starts_with(format!("--{boundary}\r\n").as_bytes()));
    let mut file =
        b"name=\"image\"; filename=\"image-0.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
    file.extend(STANDARD.decode(png(1)).unwrap());
    write!(file, "\r\n--{boundary}--\r\n").unwrap();
    assert!(body.ends_with(&file));
    req
}

pub(super) fn jpeg_response() -> Value {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode(&[240, 10, 20, 220, 30, 40], 2, 1, ExtendedColorType::Rgb8)
        .unwrap();
    json!({"created":1713833628, "output_format":"jpeg", "data":[{
        "b64_json":STANDARD.encode(jpeg), "revised_prompt":"ok"
    }]})
}

pub(super) fn reply(mut stream: TcpStream, body: Value) {
    let body = body.to_string();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
}

#[test]
fn http_control_cancel_wins_before_submit_and_no_pixels_leave_the_daemon() {
    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway.set_nonblocking(true).unwrap();
    let daemon = Daemon::start(&gateway);
    let mut input = sample(&daemon.enable());
    let key = json!({"version":1,"requestId":input["requestId"]});
    assert_eq!(
        daemon.post(POLL, &key, 404)["error"]["code"],
        "image_task_unknown"
    );
    let receipt = daemon.post(CANCEL, &key, 200);
    assert_eq!(receipt["state"], "cancelled");
    assert_eq!(daemon.post(SUBMIT, &input, 200), receipt);
    assert_eq!(daemon.post(POLL, &key, 200), receipt);
    input["prompt"] = json!("changed");
    assert_eq!(
        daemon.post(SUBMIT, &input, 409)["error"]["code"],
        "image_request_conflict"
    );
    assert_eq!(daemon.post(CANCEL, &key, 200), receipt);
    assert_eq!(
        gateway.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn http_rejects_bodies_before_grant_and_cancels_an_admitted_large_upload_before_gateway_send() {
    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway.set_nonblocking(true).unwrap();
    let daemon = Daemon::start(&gateway);
    let auth = format!("Authorization: Bearer {}", daemon.token);
    for (path, limit) in [(SUBMIT, MAX_BODY), (POLISH, MAX_POLISH_BODY)] {
        daemon.refused_before_body(path, &auth, limit, 403);
        daemon.refused_before_body(path, &auth, limit + 1, 413);
    }
    let caps = daemon.enable();
    let cookie = format!("Cookie: {}={}", crate::ADMIN_AUTH_COOKIE_NAME, daemon.token);
    daemon.refused_before_body(SUBMIT, &cookie, MAX_BODY, 401);
    daemon.refused_before_body(POLISH, &cookie, MAX_POLISH_BODY, 401);
    assert_eq!(
        gateway.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    // A real, valid noisy PNG pushes this specific request beyond the ordinary 1 MiB cap.
    let mut seed = 1234567u32;
    let mut rgba = vec![255; 1024 * 512 * 4];
    for pixel in rgba.chunks_exact_mut(4) {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        pixel[..3].copy_from_slice(&seed.to_le_bytes()[1..]);
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&rgba, 1024, 512, ExtendedColorType::Rgba8)
        .unwrap();
    let mut input = sample(&caps);
    input["image"] = json!(STANDARD.encode(png));
    assert!(input["image"].as_str().unwrap().len() > crate::MAX_HTTP_BODY_BYTES);
    assert_eq!(daemon.post(SUBMIT, &input, 200)["state"], "queued");
    let deadline = Instant::now() + Duration::from_secs(8);
    let first = gateway_request(&gateway, "/v1/models", deadline);
    let key = json!({"version":1,"requestId":input["requestId"]});
    let stop = daemon.post(CANCEL, &key, 200);
    assert_eq!(stop["state"], "cancelled");
    assert_eq!(stop["upstreamCancellation"], "notConfirmed");
    reply(first, json!({"data":[{"id":"fixture"}]}));
    // The single worker can reach the next probe only after abandoning the previous
    // job. An accidental image POST instead of GET will fail this assertion.
    let second = sample(&caps);
    assert_eq!(daemon.post(SUBMIT, &second, 200)["state"], "queued");
    let probe = gateway_request(&gateway, "/v1/models", deadline);
    reply(probe, json!({"data":[{"id":"another-model"}]}));
    let other = json!({"version":1,"requestId":second["requestId"]});
    loop {
        let status = daemon.post(POLL, &other, 200);
        if status["state"] == "failed" {
            assert_eq!(status["error"], "image_model_missing");
            break;
        }
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert_eq!(daemon.post(POLL, &key, 200), stop);
    assert_eq!(
        gateway.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
