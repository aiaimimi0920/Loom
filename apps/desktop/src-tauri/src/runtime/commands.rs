//! Tauri command adapters around daemon and preview operations.

use super::*;

#[tauri::command]
pub(super) async fn start_loom_daemon() -> Result<LoomDaemonStartResult, String> {
    run_blocking_command(start_loom_daemon_blocking).await
}

#[tauri::command]
pub(super) async fn post_loom_daemon_json(
    base_url: String,
    path: String,
    body: Value,
) -> Result<Value, String> {
    run_blocking_command(move || {
        let resolved_base_url = resolve_command_base_url(base_url);
        let path = normalize_daemon_path(path)?;
        http_post_json(&resolved_base_url, &path, &body)
    })
    .await
}

#[tauri::command]
pub(super) async fn get_loom_daemon_json(base_url: String, path: String) -> Result<Value, String> {
    run_blocking_command(move || {
        let resolved_base_url = resolve_command_base_url(base_url);
        let path = normalize_daemon_path(path)?;
        http_get_json(&resolved_base_url, &path)
    })
    .await
}

#[tauri::command]
pub(super) async fn put_loom_daemon_json(
    base_url: String,
    path: String,
    body: Value,
) -> Result<Value, String> {
    run_blocking_command(move || {
        let resolved_base_url = resolve_command_base_url(base_url);
        let path = normalize_daemon_path(path)?;
        http_put_json(&resolved_base_url, &path, &body)
    })
    .await
}

#[tauri::command]
pub(super) async fn delete_loom_daemon_json(
    base_url: String,
    path: String,
    body: Option<Value>,
) -> Result<Value, String> {
    run_blocking_command(move || {
        let resolved_base_url = resolve_command_base_url(base_url);
        let path = normalize_daemon_path(path)?;
        http_delete_json(&resolved_base_url, &path, body.as_ref())
    })
    .await
}

// The native client owns authentication and image validation. Send the original
// raster bytes over binary IPC, not a Base64 string inside a JSON response.
#[tauri::command]
pub(super) async fn read_otter_canvas_preview(
    base_url: String,
    path: String,
) -> Result<tauri::ipc::Response, String> {
    run_blocking_command(move || {
        let resolved_base_url = resolve_command_base_url(base_url);
        let path = normalize_daemon_path(path)?;
        http_get_binary(&resolved_base_url, &path).map(tauri::ipc::Response::new)
    })
    .await
}
