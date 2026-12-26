// HTTP origin and host policy, settings exchange, route response dispatch, and observers.
fn is_reserved_probe(request: &ParsedHttpRequest) -> bool {
    let route_path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    request.method == "GET" && matches!(route_path, "/health" | "/status")
}

enum RouteResponse {
    // An in-flight response owns only a reference. Expiry/cancellation removes
    // the record for future lookups without holding a queue lock across I/O.
    SharedText {
        status: u16,
        body: std::sync::Arc<String>,
    },
    Text {
        status: u16,
        body: String,
    },
    TextWithHeaders {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    Binary {
        status: u16,
        content_type: String,
        body: Vec<u8>,
    },
    SharedBinary {
        status: u16,
        content_type: &'static str,
        body: Arc<Vec<u8>>,
    },
}

fn loopback_host_from_authority(authority: &str) -> Option<&str> {
    let authority = authority.trim();
    if authority.is_empty()
        || authority
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return None;
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']')?;
        let host = &bracketed[..end];
        let remainder = &bracketed[end + 1..];
        if !remainder.is_empty()
            && (!remainder.starts_with(':')
                || remainder[1..].is_empty()
                || !remainder[1..].bytes().all(|byte| byte.is_ascii_digit()))
        {
            return None;
        }
        return host
            .parse::<IpAddr>()
            .ok()
            .filter(IpAddr::is_loopback)
            .map(|_| host);
    }
    if authority.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
        return Some(authority);
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty()
                && !port.is_empty()
                && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        Some(_) => return None,
        None => authority,
    };
    (host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
    .then_some(host)
}

fn valid_remote_management_authority(authority: &str) -> bool {
    let authority = authority.trim();
    if authority.is_empty()
        || authority.len() > 255
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('@')
        || authority
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return false;
    }
    if loopback_host_from_authority(authority).is_some() {
        return true;
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some(end) = bracketed.find(']') else {
            return false;
        };
        let remainder = &bracketed[end + 1..];
        if !remainder.is_empty()
            && (!remainder.starts_with(':')
                || remainder[1..].is_empty()
                || !remainder[1..].bytes().all(|byte| byte.is_ascii_digit()))
        {
            return false;
        }
        &bracketed[..end]
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.is_empty() || port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        host
    } else {
        authority
    };
    host.parse::<IpAddr>().is_ok()
        || host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
}

fn origin_matches_authority(origin: &str, host: &str, allow_remote_host: bool) -> bool {
    let Some(authority) = origin
        .trim()
        .strip_prefix("http://")
        .or_else(|| origin.trim().strip_prefix("https://"))
    else {
        return false;
    };
    if authority.contains('/') || authority.contains('?') || authority.contains('#') {
        return false;
    }
    let host_allowed = if allow_remote_host {
        valid_remote_management_authority(authority)
    } else {
        loopback_host_from_authority(authority).is_some()
    };
    host_allowed && authority.eq_ignore_ascii_case(host.trim())
}

fn request_requires_json_content_type(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH")
}

fn content_type_is_json(value: &str) -> bool {
    let media_type = value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    media_type == "application/json" || media_type.ends_with("+json")
}

fn request_security_error(status: u16, code: &str, message: &str) -> (u16, String) {
    structured_error(status, json!({ "code": code, "message": message }))
        .expect("serialize request security error")
}

fn is_naccount_callback_navigation(request: &ParsedHttpRequest) -> bool {
    // OAuth redirect is a cross-site navigation; only the fixed top-level callback may proceed to pending login state/PKCE verification.
    request.method == "GET"
        && request.path.split('?').next() == Some("/v1/naccount/callback")
        && matches!(
            request.header("sec-fetch-site"),
            Some("cross-site" | "same-site")
        )
        && request.header_count("sec-fetch-mode") == 1
        && request.header("sec-fetch-mode") == Some("navigate")
        && request.header_count("sec-fetch-dest") == 1
        && request.header("sec-fetch-dest") == Some("document")
}

fn enforce_request_security_with_policy(
    request: &ParsedHttpRequest,
    allow_remote_host: bool,
) -> std::result::Result<(), (u16, String)> {
    if request.header_count("host") != 1 {
        return Err(request_security_error(
            400,
            "invalid_host",
            "exactly one loopback Host header is required",
        ));
    }
    let allow_remote = allow_remote_host
        || (is_outbound_mcp_request(request) && has_scoped_mcp_bearer_header(request));
    let host = request.header("host").unwrap_or_default();
    let valid_host = if allow_remote {
        valid_remote_management_authority(host)
    } else {
        loopback_host_from_authority(host).is_some()
    };
    if !valid_host {
        return Err(request_security_error(
            400,
            "invalid_host",
            "Loom daemon requests require a loopback or localhost Host header",
        ));
    }
    if request.header_count("origin") > 1 {
        return Err(request_security_error(
            403,
            "origin_denied",
            "multiple Origin headers are not allowed",
        ));
    }
    if let Some(origin) = request.header("origin") {
        if !origin_matches_authority(origin, host, allow_remote) {
            return Err(request_security_error(
                403,
                "origin_denied",
                "request Origin must match the Loom daemon loopback origin",
            ));
        }
    }
    if request.header_count("sec-fetch-site") > 1 {
        return Err(request_security_error(
            403,
            "browser_context_denied",
            "multiple Sec-Fetch-Site headers are not allowed",
        ));
    }
    if request.header("sec-fetch-site").is_some_and(|value| {
        !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "same-origin" | "none"
        )
    }) && !is_naccount_callback_navigation(request)
    {
        return Err(request_security_error(
            403,
            "browser_context_denied",
            "cross-origin browser requests are not allowed",
        ));
    }
    if request_requires_json_content_type(&request.method) {
        let ui_login = request.method == "POST" && request.path == "/ui/";
        if request.header_count("content-type") != 1
            || !request.header("content-type").is_some_and(|value| {
                if ui_login {
                    value.split(';').next().is_some_and(|kind| {
                        kind.trim()
                            .eq_ignore_ascii_case("application/x-www-form-urlencoded")
                    })
                } else {
                    content_type_is_json(value)
                }
            })
        {
            return Err(request_security_error(
                415,
                "json_content_type_required",
                "state-changing Loom requests require Content-Type: application/json",
            ));
        }
    }
    Ok(())
}

fn settings_token_exchange(request: &ParsedHttpRequest, auth_token: &str) -> Option<RouteResponse> {
    let route_path = request
        .path
        .split('?')
        .next()
        .unwrap_or(request.path.as_str());
    if request.method != "GET"
        || !(route_path == "/settings"
            || route_path
                .strip_prefix("/settings/")
                .is_some_and(|app| !app.is_empty() && !app.contains('/')))
        || request.query_parameter("token").as_deref() != Some(auth_token)
    {
        return None;
    }
    Some(RouteResponse::TextWithHeaders {
        status: 303,
        headers: vec![
            ("Location".to_owned(), route_path.to_owned()),
            (
                "Set-Cookie".to_owned(),
                format!(
                    "{ADMIN_AUTH_COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/",
                    percent_encode_query_value(auth_token)
                ),
            ),
            ("Cache-Control".to_owned(), "no-store".to_owned()),
            ("Referrer-Policy".to_owned(), "no-referrer".to_owned()),
        ],
        body: String::new(),
    })
}

#[cfg(test)]
fn route_with_runtime(
    runtime: &DaemonRuntime,
    request: &ParsedHttpRequest,
) -> Result<(u16, String)> {
    match route_runtime_response(runtime, request)? {
        RouteResponse::Text { status, body } => Ok((status, body)),
        RouteResponse::SharedText { status, body } => {
            Ok((status, std::sync::Arc::unwrap_or_clone(body)))
        }
        _ => anyhow::bail!("expected a plain text route"),
    }
}

fn route_request(runtime: &DaemonRuntime, request: &ParsedHttpRequest) -> RouteResponse {
    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Err((status, body)) =
            enforce_request_security_with_policy(request, runtime.allow_remote_management_host)
        {
            return Ok(RouteResponse::Text { status, body });
        }
        if request.method == "GET"
            && request.path.split('?').next() == Some("/v1/naccount/callback")
        {
            return Ok(naccount::callback_response(
                &runtime.control_plane_root,
                request,
            ));
        }
        if let Some(response) = route_management_ui(runtime, request) {
            return Ok(response);
        }
        if let Some(response) = settings_token_exchange(request, &runtime.auth_token) {
            return Ok(response);
        }
        if let Some(digest) = surface_resource_request_digest(&request.method, &request.path) {
            if !request.has_admin_credential(&runtime.auth_token) {
                match authenticate_http_device_session(request, &runtime.device_registry) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return structured_error(
                            401,
                            json!({
                                "code": "unauthorized",
                                "message": "missing or invalid Loom administrator or device session credential",
                            }),
                        )
                        .map(|(status, body)| RouteResponse::Text { status, body });
                    }
                    Err(error) => {
                        return device_auth_error_response(error)
                            .map(|(status, body)| RouteResponse::Text { status, body });
                    }
                }
            }
            let lease_id = request.header("x-loom-surface-lease").unwrap_or_default();
            return surface_resource_binary_response(digest, lease_id, &runtime.surface_resources);
        }
        if let Some((workflow_id, node_id)) =
            canvas_workflow_preview_ids(&request.method, &request.path)
        {
            if !request.has_admin_credential(&runtime.auth_token) {
                return structured_error(
                    401,
                    json!({
                        "code": "unauthorized",
                        "message": "missing or invalid Loom bearer token",
                    }),
                )
                .map(|(status, body)| RouteResponse::Text { status, body });
            }
            return canvas_workflow_preview_response(
                &workflow_id,
                &node_id,
                &runtime.canvas_workflow_root,
            );
        }
        if let Some(node_id) = otter_canvas_preview_node_id(&request.method, &request.path) {
            if !request.has_admin_credential(&runtime.auth_token) {
                return structured_error(
                    401,
                    json!({
                        "code": "unauthorized",
                        "message": "missing or invalid Loom bearer token",
                    }),
                )
                .map(|(status, body)| RouteResponse::Text { status, body });
            }
            let target = request.query_parameter("target");
            return otter_canvas_preview_response_for_target(
                &node_id,
                target.as_deref(),
                &runtime.device_registry,
                &runtime.walls,
                &runtime.control_plane_root,
            );
        }
        route_runtime_response(runtime, request)
    }));
    match response {
        // A poll URL stays the same until the next mutation. Neither a full
        // snapshot nor an unchanged marker can be served from an HTTP cache.
        Ok(Ok(RouteResponse::Text { status, body }))
            if request.method == "GET"
                && request.path.split('?').next() == Some("/v1/hook-bridge/canvas") =>
        {
            RouteResponse::TextWithHeaders {
                status,
                body,
                headers: vec![("Cache-Control".to_owned(), "no-store".to_owned())],
            }
        }
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            eprintln!("loom request routing failed: {error:#}");
            let (status, body) = request_worker_failed_response();
            RouteResponse::Text { status, body }
        }
        Err(_) => {
            eprintln!("loom request worker panicked");
            let (status, body) = request_worker_failed_response();
            RouteResponse::Text { status, body }
        }
    }
}

fn write_response_safely(mut stream: TcpStream, status: u16, body: &str) {
    if let Err(error) = write_response(&mut stream, status, body) {
        eprintln!("loom response write failed: {error:#}");
    }
}

fn write_route_response_safely(mut stream: TcpStream, response: RouteResponse) {
    let result = match response {
        RouteResponse::SharedText { status, body } => write_response(&mut stream, status, &body),
        RouteResponse::Text { status, body } => write_response(&mut stream, status, &body),
        RouteResponse::TextWithHeaders {
            status,
            headers,
            body,
        } => write_response_with_headers(&mut stream, status, &body, &headers),
        RouteResponse::Binary {
            status,
            content_type,
            body,
        } => write_binary_response(&mut stream, status, &content_type, &body),
        RouteResponse::SharedBinary {
            status,
            content_type,
            body,
        } => write_binary_response(&mut stream, status, content_type, &body),
    };
    if let Err(error) = result {
        eprintln!("loom response write failed: {error:#}");
    }
}

fn handle_parsed_request(stream: TcpStream, request: ParsedHttpRequest, runtime: &DaemonRuntime) {
    write_route_response_safely(stream, route_request(runtime, &request));
}

fn handle_request_job(job: RequestJob, runtime: &DaemonRuntime) {
    let RequestJob { stream, request } = job;
    let response = match request_concurrency_class(&request) {
        RequestConcurrencyClass::Concurrent => route_request(runtime, &request),
        RequestConcurrencyClass::Serialized => {
            let route_guard = match runtime.serialized_route_lock.lock() {
                Ok(route_guard) => route_guard,
                Err(_) => {
                    eprintln!("loom serialized route lock is poisoned");
                    let (status, body) = request_worker_failed_response();
                    write_response_safely(stream, status, &body);
                    return;
                }
            };
            let observer_guard = serialized_route_observer_guard(runtime);
            let response = route_request(runtime, &request);
            drop(observer_guard);
            drop(route_guard);
            response
        }
    };
    write_route_response_safely(stream, response);
}

fn record_shutdown_observed(runtime: &DaemonRuntime) {
    runtime.shutting_down.store(true, Ordering::Release);
    #[cfg(test)]
    if let Some(observer) = runtime.shutdown_observer.as_ref() {
        observer.record();
    }
}

fn record_connection_accepted(runtime: &DaemonRuntime) {
    #[cfg(test)]
    if let Some(observer) = runtime.connection_accept_observer.as_ref() {
        observer.record();
    }
    #[cfg(not(test))]
    let _ = runtime;
}

#[cfg(test)]
fn serialized_route_observer_guard(
    runtime: &DaemonRuntime,
) -> Option<SerializedRouteObserverGuard> {
    runtime
        .serialized_route_observer
        .as_ref()
        .map(SerializedRouteObserver::enter)
}

#[cfg(not(test))]
fn serialized_route_observer_guard(
    _runtime: &DaemonRuntime,
) -> Option<SerializedRouteObserverGuard> {
    None
}

#[cfg(test)]
fn record_request_submission(runtime: &DaemonRuntime) {
    if let Some(observer) = runtime.request_submission_observer.as_ref() {
        observer.record();
    }
}

#[cfg(not(test))]
fn record_request_submission(_runtime: &DaemonRuntime) {}
