// Top-level authenticated HTTP route selection and handler dispatch.
fn route_runtime_response(
    runtime: &DaemonRuntime,
    request: &ParsedHttpRequest,
) -> Result<RouteResponse> {
    let text = |(status, body)| RouteResponse::Text { status, body };
    runtime_log_debug(format!("{} {}", request.method, request.path));
    if let Some(response) = route_outbound_mcp_http(runtime, request) {
        return response.map(text);
    }
    if let Some(response) = route_cloud_relay_mcp_dispatch(runtime, request) {
        return response.map(text);
    }
    let path = request.path.split('?').next().unwrap_or_default();
    if path == otter_visual_wire::ROUTE {
        return otter_visual_tools::receive(runtime, request).map(text);
    }
    if offline_peers::OfflinePeers::handles(path) {
        // Peer proofs have their own pinned-key authentication; config remains admin-only.
        return match runtime.offline_peers.handle(
            request,
            request.has_admin_credential(&runtime.auth_token),
            &runtime.device_registry,
            &runtime.control_plane_root,
        ) {
            Ok(value) => Ok((200, serde_json::to_string(&value)?)),
            Err(error) => structured_error(
                error.status,
                json!({"code": error.code, "message": error.code}),
            ),
        }
        .map(text);
    }
    let public_device_auth_route = is_public_device_auth_route(request.method.as_str(), path);
    let admin_authenticated = request.has_admin_credential(&runtime.auth_token);
    // The administrator bearer is decided first on purpose. A desktop client that has just been
    // re-paired still sends its previous `Authorization: Device …` credential, and surfacing that
    // credential's error ahead of a valid administrator bearer would reject a request the caller
    // was already entitled to make. A stale device credential alongside a valid admin bearer is
    // therefore ignored rather than fatal; with no admin bearer it is still reported in full.
    let authenticated_device_id =
        match authenticate_http_device_session(request, &runtime.device_registry) {
            Ok(device_id) => device_id,
            Err(_) if admin_authenticated => None,
            Err(error) => return device_auth_error_response(error).map(text),
        };
    if !public_device_auth_route && !admin_authenticated && authenticated_device_id.is_none() {
        return structured_error(
            401,
            json!({
                "code": "unauthorized",
                "message": "missing or invalid Loom administrator or device session credential",
            }),
        )
        .map(text);
    }
    if authenticated_device_id.is_some()
        && !device_session_route_allowed(request.method.as_str(), path)
        && !public_device_auth_route
    {
        return structured_error(
            403,
            json!({
                "code": "device_session_scope_denied",
                "message": "device session is not permitted to access this Loom route",
            }),
        )
        .map(text);
    }

    if let Some(response) = ai_models::images::route(
        request,
        authenticated_device_id.as_deref(),
        &runtime.auth_token,
        &runtime.ai_gateway,
        &runtime.device_registry,
    ) {
        return response.map(|(status, body)| RouteResponse::SharedText { status, body });
    }
    let (status, body) = route_authenticated(
        runtime,
        request,
        path,
        admin_authenticated,
        authenticated_device_id,
    )?;
    if status == 200
        && ((request.method == "POST" && path == "/v1/projections/targets")
            || (request.method == "GET" && path == "/v1/projection-settings"))
    {
        let mut value: Value = serde_json::from_str(&body)?;
        connected_users::initialize(&mut value, &runtime.control_plane_root)?;
        runtime.offline_peers.append_targets(&mut value);
        value["friends"]["status"] = value["peerDirectory"]["status"].clone();
        if path == "/v1/projections/targets" {
            // Peer I/O has finished before taking the registry lock. Directory membership
            // is advisory; create/offer still recheck live device and recipient authority.
            let registry = runtime
                .device_registry
                .lock()
                .map_err(|_| anyhow::anyhow!("device registry lock poisoned"))?;
            match registry.projection_settings.view() {
                Ok(document) => projection_settings::append_groups(&mut value, document),
                Err(error) => {
                    return structured_error(
                        error.status,
                        json!({"code": error.code, "message": error.code}),
                    )
                    .map(text)
                }
            }
        }
        return Ok(text((status, serde_json::to_string(&value)?)));
    }
    Ok(text((status, body)))
}

fn route_authenticated(
    runtime: &DaemonRuntime,
    request: &ParsedHttpRequest,
    route_path: &str,
    admin_authenticated: bool,
    authenticated_device_id: Option<String>,
) -> Result<(u16, String)> {
    let DaemonRuntime {
        run_store,
        ai_gateway,
        capability_runtime,
        capability_dispatch,
        capability_resources,
        config_registry,
        config_store,
        mcp_servers,
        tool_registry,
        workflow_store,
        hook_bridge,
        device_registry,
        live_sessions,
        walls,
        surface_instances,
        surface_actions,
        surface_resources,
        settings,
        shared_images,
        settings_base_url,
        mcp_registry_endpoint,
        canvas_workflow_root,
        framework_registry,
        control_plane_root,
        bundled_art_sha256_allowlist,
        projection_owner,
        offline_peers,
        local_art_tasks,
        shutting_down,
        ..
    } = runtime;
    if let Some(response) = route_ai_gateway(
        request,
        route_path,
        admin_authenticated,
        ai_gateway,
        control_plane_root,
    ) {
        return response;
    }
    if route_path == crate::orch_uplink::OTTER_COMPUTE {
        return crate::orch_uplink::route_device(request, authenticated_device_id.as_deref(), device_registry, control_plane_root);
    }
    if let Some(response) = terminal_relay::route(
        request,
        route_path,
        authenticated_device_id.as_deref(),
        admin_authenticated,
        control_plane_root,
    ) {
        return response;
    }
    if let Some(response) = cloud_relay::route(
        request,
        route_path,
        authenticated_device_id.as_deref(),
        admin_authenticated,
        control_plane_root,
    ) {
        return response;
    }
    if let Some(response) = otter_sync::route(
        request,
        route_path,
        authenticated_device_id.as_deref(),
        admin_authenticated,
        control_plane_root,
        workflow_store,
        hook_bridge,
    ) {
        return response;
    }
    if admin_authenticated {
        if let Some(response) = orch_uplink::route_admin(
            request,
            route_path,
            device_registry,
            control_plane_root,
        ) {
            return response;
        }
        if request.method == "GET" && route_path == "/v1/devices/hierarchy" {
            return build_devices_hierarchy_response(
                device_registry,
                hook_bridge,
                control_plane_root,
            );
        }
        if let Some(response) = mcp_share_tokens::route_admin(
            request,
            route_path,
            control_plane_root,
            settings_base_url,
        ) {
            return response;
        }
        if let Some(response) = companion_config::route(request, route_path, config_store.root()) {
            return response;
        }
        if let Some(response) = route_unified_store(
            request,
            route_path,
            tool_registry,
            capability_runtime,
            mcp_servers,
            control_plane_root,
        ) {
            return response;
        }
    }
    for handle in [
        otter_locale::handle,
        otter_shortcuts::handle,
        otter_pin_interaction::handle,
        otter_watermark::handle,
    ] {
        if let Some(response) = handle(
            request,
            route_path,
            authenticated_device_id.as_deref(),
            admin_authenticated,
            device_registry,
        ) {
            return response;
        }
    }
    if let Some(response) = local_art::route(
        request,
        authenticated_device_id.as_deref(),
        admin_authenticated,
        &local_art::Services {
            root: control_plane_root,
            devices: device_registry,
            tools: tool_registry,
            frameworks: framework_registry,
            issuer: offline_peers,
            tasks: local_art_tasks,
            runtime: capability_runtime,
            resources: capability_resources,
            surface_resources,
            live_sessions,
        },
    ) {
        return response;
    }
    if matches!(
        route_path,
        "/v1/otter/identity" | "/v1/otter/connection-info"
    ) || route_path.starts_with("/v1/otter/connections")
    {
        return route_otter_connections(
            request,
            route_path,
            authenticated_device_id.as_deref(),
            admin_authenticated,
            device_registry,
            hook_bridge,
            control_plane_root,
        );
    }
    if request.method == "POST"
        && route_path == "/v1/projections/edit"
        && authenticated_device_id.is_some()
        && projection_edit::needs_prune(&request.body)
    {
        if let Err(error) = offline_peers.prune_edit_sessions(device_registry) {
            return structured_error(
                error.status,
                json!({"code": error.code, "message": error.code}),
            );
        }
    }
    if route_path == "/v1/projection-settings" {
        if !admin_authenticated {
            return structured_error(403, json!({"code":"projection_settings_admin_required"}));
        }
        return route_projection_settings(request, device_registry);
    }
    if request.method == "POST"
        && (route_path.starts_with("/v1/naccount/")
            || route_path.starts_with("/v1/hosted-accounts/")
            || route_path.starts_with("/v1/asset-library/"))
    {
        if !admin_authenticated {
            return structured_error(403, json!({"code":"cloud_account_admin_required"}));
        }
        if route_path == "/v1/asset-library/install" {
            let package = match asset_library::prepare_install(control_plane_root, &request.body) {
                Ok(package) => package,
                Err(error) => {
                    return structured_error(
                        error.status,
                        json!({"code":error.code, "message":error.code}),
                    )
                }
            };
            return install_asset_library_package(
                package,
                control_plane_root,
                capability_runtime,
                capability_resources,
                hook_bridge,
                tool_registry,
                framework_registry,
                workflow_store,
                mcp_servers,
            );
        }
        let result = if let Some(action) = route_path.strip_prefix("/v1/naccount/") {
            if action == "start"
                && reqwest::Url::parse(settings_base_url).ok().is_none_or(|url| {
                    url.origin().ascii_serialization() != naccount::expected_callback_origin()
                })
            {
                return structured_error(
                    409,
                    json!({"code":"naccount_callback_port_required", "message":"naccount_callback_port_required"}),
                );
            }
            naccount::handle_with_body(control_plane_root, action, request.body.as_bytes())
        } else if let Some(action) = route_path.strip_prefix("/v1/hosted-accounts/") {
            hosted_accounts::handle(control_plane_root, action, &request.body)
        } else {
            asset_library::handle(control_plane_root, &route_path[18..], &request.body)
        };
        return match result {
            Ok(value) => Ok((200, serde_json::to_string(&value)?)),
            Err(error) => structured_error(
                error.status,
                json!({"code":error.code, "message":error.code}),
            ),
        };
    }
    // Account credentials remain admin-only; Otter device sessions cannot operate this API.
    if request.method == "POST" && route_path.starts_with("/v1/account/") {
        return match projection_owner.account(control_plane_root, &route_path[12..], &request.body)
        {
            Ok(value) => Ok((200, serde_json::to_string(&value)?)),
            Err(error) => structured_error(
                error.status,
                json!({"code":error.code, "message":error.code}),
            ),
        };
    }
    if request.method == "POST" && PROJECTION_V2_ROUTES.contains(&route_path) {
        return handle_projection_v2_route(
            route_path,
            &request.body,
            authenticated_device_id.as_deref(),
            control_plane_root,
            projection_owner,
        );
    }
    if let Some(response) = route_capability_plugins(
        request,
        route_path,
        control_plane_root,
        capability_runtime,
        capability_resources,
        hook_bridge,
    ) {
        return response;
    }
    if request.method == "POST" && route_path == "/v1/invoke/cancel" {
        return cancel_capability_invocation(&request.body, capability_dispatch.plugin_runtime());
    }
    if request.method == "POST" && route_path == "/v1/invoke" {
        return invoke_capability(
            &request.body,
            run_store,
            ai_gateway,
            capability_dispatch,
            capability_resources,
            surface_resources,
            control_plane_root,
        );
    }

    if let Some(response) = route_wall_surfaces(
        request,
        route_path,
        &WallSurfaceServices {
            walls,
            instances: surface_instances,
            actions: surface_actions,
            resources: surface_resources,
            shared_images,
            bridge: hook_bridge,
            tools: tool_registry,
            frameworks: framework_registry,
            root: control_plane_root,
        },
        authenticated_device_id.as_deref(),
    ) {
        return response;
    }

    if let Some(response) = route_walls(
        request,
        route_path,
        walls,
        device_registry,
        surface_resources,
        live_sessions,
        authenticated_device_id.as_deref(),
    ) {
        prune_wall_surfaces(
            walls,
            device_registry,
            surface_instances,
            surface_resources,
            shared_images,
        );
        return response;
    }

    if let Some(response) = route_live_sessions(
        request,
        route_path,
        live_sessions,
        surface_instances,
        surface_actions,
        authenticated_device_id.as_deref(),
    ) {
        return response;
    }

    if request.method == "POST" {
        if let Some(tool_id) = tool_execute_path_id(route_path) {
            return execute_registered_tool(
                &tool_id,
                &request.body,
                mcp_servers,
                tool_registry,
                workflow_store,
                framework_registry,
                run_store,
                control_plane_root,
                shutting_down,
                runtime.request_executor_status.mode != "inline",
            );
        }
    }
    // Ordered route groups preserve the former match-table precedence and final fallback.
    route_surfaces_devices(
        request,
        run_store,
        runtime.run_store_status,
        ai_gateway,
        config_registry,
        config_store,
        mcp_servers,
        tool_registry,
        workflow_store,
        hook_bridge,
        capability_runtime,
        capability_resources,
        device_registry,
        live_sessions,
        surface_instances,
        surface_actions,
        surface_resources,
        settings,
        shared_images,
        settings_base_url,
        mcp_registry_endpoint,
        runtime.enable_management_ui,
        runtime.request_executor_status,
        canvas_workflow_root,
        framework_registry,
        control_plane_root,
        bundled_art_sha256_allowlist,
        &authenticated_device_id,
        route_path,
        walls,
    )
}
