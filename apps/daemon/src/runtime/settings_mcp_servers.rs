// Settings documents and MCP server list, create, delete, and enable operations.
fn settings_index(registry: &ConfigRegistry, store: &FileDocumentStore) -> Result<(u16, String)> {
    let managed = managed_app_set();
    let mut documents = Vec::new();
    for app in managed.managed_apps() {
        let (document, _) = match store.read_or_create(app, registry) {
            Ok(document) => document,
            Err(error) => return managed_config_error_response(error),
        };
        documents.push(document);
    }
    Ok((200, render_settings_index(registry, &managed, &documents)))
}

fn settings_app(
    app: ManagedAppId,
    registry: &ConfigRegistry,
    store: &FileDocumentStore,
) -> Result<(u16, String)> {
    if !managed_app_set().contains(app) {
        return managed_config_error_response(ManagedConfigError::new(
            ManagedConfigErrorCode::AppNotManaged,
            format!("{app} is not managed by Loom"),
        ));
    }
    let (document, _) = match store.read_or_create(app, registry) {
        Ok(document) => document,
        Err(error) => return managed_config_error_response(error),
    };
    Ok((200, render_app_settings_page(registry, app, &document)))
}

fn get_managed_config(
    app: ManagedAppId,
    registry: &ConfigRegistry,
    store: &FileDocumentStore,
) -> Result<(u16, String)> {
    if !managed_app_set().contains(app) {
        return managed_config_error_response(ManagedConfigError::new(
            ManagedConfigErrorCode::AppNotManaged,
            format!("{app} is not managed by Loom"),
        ));
    }
    let adapter = registry.get(app).expect("registered adapter");
    let (document, created) = match store.read_or_create(app, registry) {
        Ok(document) => document,
        Err(error) => return managed_config_error_response(error),
    };
    let config = document.config.clone();
    let ui_sections = adapter.ui_sections(&config);
    Ok((
        200,
        serde_json::to_string(&json!({
            "app": app,
            "owner": "loom",
            "source": "loom-managed",
            "writable": true,
            "created": created,
            "document": document.metadata(),
            "config": config,
            "ui": {
                "title": adapter.display_name(),
                "sections": ui_sections,
            }
        }))?,
    ))
}

fn put_managed_config(
    app: ManagedAppId,
    body: &str,
    registry: &ConfigRegistry,
    store: &FileDocumentStore,
) -> Result<(u16, String)> {
    if !managed_app_set().contains(app) {
        return managed_config_error_response(ManagedConfigError::new(
            ManagedConfigErrorCode::AppNotManaged,
            format!("{app} is not managed by Loom"),
        ));
    }
    let request = match serde_json::from_str::<PutManagedConfigRequest>(body) {
        Ok(request) => request,
        Err(error) => {
            return structured_error(
                400,
                json!({
                    "code": "invalid_request",
                    "message": error.to_string(),
                }),
            );
        }
    };
    let document =
        match store.write_validated(app, request.expected_revision, request.config, registry) {
            Ok(document) => document,
            Err(error) => return managed_config_error_response(error),
        };
    let config = document.config.clone();
    Ok((
        200,
        serde_json::to_string(&json!({
            "ok": true,
            "app": app,
            "owner": "loom",
            "source": "loom-managed",
            "writable": true,
            "created": false,
            "document": document.metadata(),
            "config": config,
            "validation": { "errors": [] },
        }))?,
    ))
}

fn managed_config_error_response(error: ManagedConfigError) -> Result<(u16, String)> {
    let status = match error.code() {
        ManagedConfigErrorCode::UnknownApp => 404,
        ManagedConfigErrorCode::AppNotManaged => 409,
        ManagedConfigErrorCode::InvalidConfiguration => 400,
        ManagedConfigErrorCode::RevisionConflict => 409,
        ManagedConfigErrorCode::StorageError => 500,
    };
    structured_error(
        status,
        json!({
            "code": managed_config_error_code(error.code()),
            "message": error.message(),
            "validation": { "errors": error.validation_errors() },
        }),
    )
}

fn managed_config_error_code(code: ManagedConfigErrorCode) -> &'static str {
    match code {
        ManagedConfigErrorCode::UnknownApp => "unknown_app",
        ManagedConfigErrorCode::AppNotManaged => "app_not_managed",
        ManagedConfigErrorCode::InvalidConfiguration => "invalid_configuration",
        ManagedConfigErrorCode::RevisionConflict => "revision_conflict",
        ManagedConfigErrorCode::StorageError => "storage_error",
    }
}

fn configuration_claim_app(path: &str) -> Option<&str> {
    let query = path.strip_prefix("/v1/configuration/claims?")?;
    query.split('&').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        (name == "app" && !value.is_empty()).then_some(value)
    })
}

fn capabilities() -> Result<(u16, String)> {
    Ok((
        200,
        serde_json::to_string(&json!({
            "capabilities": [
                {
                    "id": CAPABILITY_AI_CHAT,
                    "mode": "run",
                    "description": "Execute a non-streaming OpenAI-compatible chat request through Loom's global AI Gateway relay.",
                    "input_schema": {
                        "type": "object",
                        "properties": {
                            "prompt": { "type": "string" },
                            "system": { "type": "string" },
                            "model": { "type": "string" },
                            "messages": { "type": "array" }
                        }
                    }
                },
                {
                    "id": CAPABILITY_RUNTIME_PROBE,
                    "mode": "run",
                    "description": "Verify Loom control-plane invoke routing and durable run-evidence storage.",
                    "input_schema": {
                        "type": "object",
                        "properties": {
                            "label": { "type": "string" }
                        },
                        "required": ["label"]
                    }
                }
            ]
        }))?,
    ))
}

fn list_mcp_servers(
    mcp_servers: &SharedMcpServerStore,
    tool_registry: &ToolRegistry,
    control_plane_root: &Path,
) -> Result<(u16, String)> {
    let configured_servers = mcp_servers
        .lock()
        .map_err(|_| anyhow::anyhow!("lock MCP server store"))?
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let tools = tool_registry
        .list_tools()
        .map_err(|error| anyhow::anyhow!("list installed Arts for MCP usage: {error}"))?;
    let mut servers = configured_servers
        .into_iter()
        .map(|server| mcp_server_view(&server, &tools, control_plane_root))
        .collect::<Vec<_>>();
    servers.sort_by(|left, right| {
        left.get("id")
            .and_then(Value::as_str)
            .cmp(&right.get("id").and_then(Value::as_str))
    });
    Ok((200, serde_json::to_string(&json!({ "servers": servers }))?))
}

fn mcp_server_view(
    server: &McpServerConfig,
    tools: &[ToolDefinition],
    control_plane_root: &Path,
) -> Value {
    let mut value = serde_json::to_value(server).unwrap_or_else(|_| json!({}));
    let Some(object) = value.as_object_mut() else {
        return value;
    };
    object.remove("credentialBindings");
    let package_id = server
        .package
        .as_ref()
        .map(|package| package.qualified_id.clone());
    let used_by_art_ids = tools
        .iter()
        .filter(|tool| {
            let dependencies = read_dependencies(tool);
            dependencies
                .mcp_servers
                .iter()
                .any(|dependency| Some(dependency.id.as_str()) == package_id.as_deref())
                || tool
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.pointer("/mcp/serverId"))
                    .and_then(Value::as_str)
                    == Some(server.id.as_str())
        })
        .map(ToolDefinition::qualified_id)
        .collect::<Vec<_>>();
    let credential_required = server
        .credential_requirements
        .iter()
        .any(|requirement| requirement.required);
    let required_bindings = server
        .credential_requirements
        .iter()
        .filter(|requirement| requirement.required)
        .filter_map(|requirement| {
            server
                .credential_bindings
                .get(&requirement.id)
                .map(|name| (requirement.id.clone(), name.clone()))
        })
        .collect::<BTreeMap<_, _>>();
    let credential_bound = !credential_required
        || (required_bindings.len()
            == server
                .credential_requirements
                .iter()
                .filter(|requirement| requirement.required)
                .count()
            && CredentialStore::new(control_plane_root)
                .grants_for_mcp_bindings(&server.id, &required_bindings)
                .is_ok());
    object.insert(
        "source".to_owned(),
        Value::String(if server.package.is_some() {
            "package".to_owned()
        } else {
            "manual".to_owned()
        }),
    );
    object.insert("credentialRequired".to_owned(), json!(credential_required));
    object.insert("credentialBound".to_owned(), json!(credential_bound));
    object.insert("usageCount".to_owned(), json!(used_by_art_ids.len()));
    object.insert("usedByArtIds".to_owned(), json!(used_by_art_ids));
    value
}

fn put_mcp_server(
    path_id: &str,
    body: &str,
    mcp_servers: &SharedMcpServerStore,
    store_path: &Path,
) -> Result<(u16, String)> {
    let server = match serde_json::from_str::<McpServerConfig>(body) {
        Ok(server) => server,
        Err(error) => return invalid_request(error.to_string()),
    };
    if server.id != path_id {
        return id_mismatch("server", path_id, &server.id);
    }
    if server.package.is_some() {
        return structured_error(
            400,
            json!({
                "code": "mcp_package_state_read_only",
                "message": "package metadata can only be changed through MCP package install or upgrade",
            }),
        );
    }
    if let Err(error) = server.validate() {
        return invalid_request(error.to_string());
    }

    {
        let mut guard = mcp_servers
            .lock()
            .map_err(|_| anyhow::anyhow!("lock MCP server store"))?;
        let previous = guard.insert(server.id.clone(), server.clone());
        if let Err(error) = persist_mcp_servers_snapshot(store_path, &guard) {
            match previous {
                Some(previous_server) => {
                    guard.insert(server.id.clone(), previous_server);
                }
                None => {
                    guard.remove(&server.id);
                }
            }
            return Err(error);
        }
    }

    Ok((200, serde_json::to_string(&json!({ "server": server }))?))
}

#[derive(Debug)]
enum McpServerPackageBase64Error {
    Invalid(base64::DecodeError),
    TooLarge,
}

/// Rejects an oversized encoded archive before Base64 decoding allocates its output buffer.
fn decode_mcp_server_package_base64(
    encoded: &str,
    max_decoded_bytes: usize,
) -> Result<Vec<u8>, McpServerPackageBase64Error> {
    let max_encoded_bytes = max_decoded_bytes
        .checked_add(2)
        .and_then(|value| value.checked_div(3))
        .and_then(|value| value.checked_mul(4))
        .unwrap_or(usize::MAX);
    if encoded.len() > max_encoded_bytes {
        return Err(McpServerPackageBase64Error::TooLarge);
    }
    let bytes = BASE64
        .decode(encoded)
        .map_err(McpServerPackageBase64Error::Invalid)?;
    if bytes.len() > max_decoded_bytes {
        return Err(McpServerPackageBase64Error::TooLarge);
    }
    Ok(bytes)
}

fn install_mcp_server_package(
    body: &str,
    mcp_servers: &SharedMcpServerStore,
    control_plane_root: &Path,
    store_path: &Path,
) -> Result<(u16, String)> {
    let request: McpServerPackageInstallRequest = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => return invalid_request(error.to_string()),
    };
    if request.zip_base64.trim().is_empty() {
        return invalid_request("zipBase64 is required");
    }
    let package_bytes = match decode_mcp_server_package_base64(
        request.zip_base64.trim(),
        MAX_MCP_SERVER_PACKAGE_BYTES,
    ) {
        Ok(bytes) => bytes,
        Err(McpServerPackageBase64Error::Invalid(error)) => {
            return invalid_request(format!("zipBase64 is invalid: {error}"))
        }
        Err(McpServerPackageBase64Error::TooLarge) => {
            return structured_error(
                400,
                json!({
                    "code": "invalid_mcp_server_package",
                    "message": McpPackageError::PackageTooLarge.to_string(),
                }),
            )
        }
    };
    install_mcp_server_bytes(
        &package_bytes,
        mcp_servers,
        control_plane_root,
        store_path,
        None,
    )
}

fn install_mcp_server_bytes(
    package_bytes: &[u8],
    mcp_servers: &SharedMcpServerStore,
    control_plane_root: &Path,
    store_path: &Path,
    expected: Option<(&str, &semver::Version)>,
) -> Result<(u16, String)> {
    // The same store lock covers validation and commit; failure never deletes historical versions of the candidate package.
    let mut guard = mcp_servers
        .lock()
        .map_err(|_| anyhow::anyhow!("lock MCP server store"))?;
    if let Some((id, _)) = expected {
        if guard.values().any(|server| {
            server
                .package
                .as_ref()
                .is_some_and(|package| package.qualified_id == id)
        }) {
            return structured_error(409, json!({"code":"mcp_dependency_changed"}));
        }
    }
    let mut conflict = false;
    let mut persistence_failed = false;
    let commit = |installed: &mut McpServerConfig| {
        if let Some(existing) = guard.get(&installed.id) {
            if expected.is_some()
                || existing.package.as_ref().map(|p| &p.qualified_id)
                    != installed.package.as_ref().map(|p| &p.qualified_id)
            {
                conflict = true;
                return Err(McpPackageError::Integrity(
                    "MCP server id belongs to another package".into(),
                ));
            }
            installed.credential_bindings = existing.credential_bindings.clone();
            installed.enabled = existing.enabled;
        }
        let mut next = guard.clone();
        next.insert(installed.id.clone(), installed.clone());
        persist_mcp_servers_snapshot(store_path, &next).map_err(|error| {
            persistence_failed = true;
            McpPackageError::Io(std::io::Error::other(error.to_string()))
        })?;
        *guard = next;
        Ok(())
    };
    let installed = match expected {
        Some((id, version)) => loom_mcp::package::install_trusted_server_dependency(
            control_plane_root,
            package_bytes,
            id,
            version,
            commit,
        ),
        None => loom_mcp::package::install_server_package_with_commit(
            control_plane_root,
            package_bytes,
            commit,
        ),
    };
    let installed = match installed {
        Ok(installed) => installed,
        Err(error) => {
            return structured_error(
                if conflict {
                    409
                } else if persistence_failed {
                    500
                } else {
                    400
                },
                json!({"code": if conflict { "mcp_server_id_conflict" } else if persistence_failed {
                "mcp_server_persistence_failed" } else { "invalid_mcp_server_package" },
                "message": error.to_string()}),
            )
        }
    };
    drop(guard);
    Ok((
        200,
        serde_json::to_string(&json!({
            "server": mcp_server_view(&installed, &[], control_plane_root),
        }))?,
    ))
}

fn set_mcp_server_enabled(
    path_id: &str,
    body: &str,
    mcp_servers: &SharedMcpServerStore,
    store_path: &Path,
) -> Result<(u16, String)> {
    let request: ToggleRequest = match serde_json::from_str(body) {
        Ok(request) => request,
        Err(error) => return invalid_request(error.to_string()),
    };
    let mut guard = mcp_servers
        .lock()
        .map_err(|_| anyhow::anyhow!("lock MCP server store"))?;
    let Some(previous) = guard.get(path_id).cloned() else {
        return structured_error(
            404,
            json!({ "code": "mcp_server_not_found", "serverId": path_id }),
        );
    };
    let mut updated = previous.clone();
    updated.enabled = request.enabled;
    guard.insert(path_id.to_owned(), updated.clone());
    if let Err(error) = persist_mcp_servers_snapshot(store_path, &guard) {
        guard.insert(path_id.to_owned(), previous);
        return Err(error);
    }
    Ok((200, serde_json::to_string(&json!({ "server": updated }))?))
}
