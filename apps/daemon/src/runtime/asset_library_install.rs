// Cloud origin grants no extra trust: forward through the same host lifecycle entrypoints as manual installation.
#[allow(clippy::too_many_arguments)]
fn install_asset_library_package(
    package: asset_library::InstallPackage,
    control_plane_root: &Path,
    capability_runtime: &SharedCapabilityRuntime,
    capability_resources: &SharedCapabilityResourceBroker,
    hook_bridge: &SharedOtterBridgeRuntime,
    tool_registry: &ToolRegistry,
    framework_registry: &FrameworkRegistry,
    workflow_store: &WorkflowStore,
    mcp_servers: &SharedMcpServerStore,
) -> Result<(u16, String)> {
    if package.kind == "application" {
        return match asset_library::application::install(control_plane_root, &package) {
            Ok(installation) => Ok((
                200,
                serde_json::to_string(
                    &json!({"download":package.download, "installation":installation}),
                )?,
            )),
            Err(_) => structured_error(
                400,
                json!({"code":"asset_library_host_install_rejected", "message":"application package rejected"}),
            ),
        };
    }
    let response = if package.kind == "capability" {
        let path = "/v1/capability-plugins/install";
        let request = ParsedHttpRequest {
            method: "POST".into(),
            path: path.into(),
            headers: vec![],
            body: serde_json::to_string(&json!({"zipBase64": BASE64.encode(&package.bytes)}))?,
        };
        // Reuse the original route's mutation lock and manifest broadcast; never auto-approve permissions or enable after installation.
        route_capability_plugins(
            &request,
            path,
            control_plane_root,
            capability_runtime,
            capability_resources,
            hook_bridge,
        )
        .expect("fixed capability install route")?
    } else if package.kind == "mcp" {
        // Reuse host signature verification and config persistence; updates preserve existing enabled state and credential bindings.
        install_mcp_server_bytes(
            &package.bytes,
            mcp_servers,
            control_plane_root,
            &mcp_server_store_path(control_plane_root),
            None,
        )?
    } else {
        let plan = match loom_tool_registry::install::plan_asset_library_art_dependencies(
            &package.bytes,
            control_plane_root,
        ) {
            Ok(plan) => plan,
            Err(_) => {
                return structured_error(
                    400,
                    json!({
                        "code": "asset_library_host_install_rejected", "message": "asset_library_host_install_rejected",
                        "hostCode": "art_install_failed"
                    }),
                )
            }
        };
        if let Some(plan) = plan {
            asset_library_art_graph::Installer {
                root: control_plane_root,
                servers: mcp_servers,
                tools: tool_registry,
                frameworks: framework_registry,
                workflows: workflow_store,
                bridge: hook_bridge,
            }
            .install(&package.bytes, plan)?
        } else {
            // Legacy packages have no remote dependency authority or bundled trust bypass.
            install_art_bytes(
                &package.bytes,
                tool_registry,
                framework_registry,
                workflow_store,
                control_plane_root,
                hook_bridge,
                false,
                &BTreeSet::new(),
            )?
        }
    };
    if response.0 >= 400 {
        let payload: Value = serde_json::from_str(&response.1)?;
        if payload["error"]["dependencyKind"].is_string() {
            return Ok(response);
        }
        let code = if payload["error"]["code"] == "framework_not_ready" {
            "asset_library_framework_required"
        } else {
            "asset_library_host_install_rejected"
        };
        return structured_error(
            response.0,
            json!({"code":code, "message":code,
            "hostCode":payload["error"]["code"]}),
        );
    }
    Ok((
        response.0,
        serde_json::to_string(&json!({
            "download": package.download,
            "installation": serde_json::from_str::<Value>(&response.1)?,
        }))?,
    ))
}
