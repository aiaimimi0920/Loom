// Shared by the manual intake and AssetLibrary graph after registry commit.
fn finish_art_install(
    result: std::result::Result<
        loom_tool_registry::install::ArtInstallReport,
        loom_tool_registry::install::ArtInstallError,
    >,
    tool_registry: &ToolRegistry,
    workflow_store: &WorkflowStore,
    hook_bridge: &SharedOtterBridgeRuntime,
) -> Result<(u16, String)> {
    use loom_tool_registry::install::ArtInstallError;
    match result {
        Ok(report) => {
            if let Err(message) = sync_registered_workflow_definition(
                &report.qualified_id,
                tool_registry,
                workflow_store,
            ) {
                return structured_error(
                    400,
                    json!({ "code": "workflow_art_install_failed", "message": message }),
                );
            }
            broadcast_tool_capabilities_updated(hook_bridge);
            Ok((200, serde_json::to_string(&json!({ "report": report }))?))
        }
        Err(ArtInstallError::FrameworkNotReady {
            art_id,
            framework,
            reason,
        }) => structured_error(
            409,
            json!({
                "code": "framework_not_ready",
                "message": format!("art `{art_id}` requires framework `{framework}` ({reason}); install the framework first"),
                "framework": framework,
            }),
        ),
        Err(ArtInstallError::InvalidArtId(id)) => invalid_request(format!("invalid art id `{id}`")),
        Err(ArtInstallError::DependencyAlreadyInstalled(_)) => {
            structured_error(409, json!({"code":"art_dependency_changed"}))
        }
        Err(error) => structured_error(
            400,
            json!({ "code": "art_install_failed", "message": error.to_string() }),
        ),
    }
}
