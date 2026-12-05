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
pub(super) async fn open_loom_models_folder() -> Result<(), String> {
    run_blocking_command(|| {
        let _guard = DAEMON_START_LOCK
            .lock()
            .map_err(|_| "Loom connection is unavailable")?;
        if connection_store().load_profile()?.mode != loom_local_data::ConnectionMode::Local {
            return Err("The models folder belongs to the Loom server.".into());
        }
        let root = desktop_control_plane_root();
        fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let path = root.join("models");
        match fs::create_dir(&path) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.to_string()),
        }
        let meta = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        let canonical = path.canonicalize().map_err(|error| error.to_string())?;
        if !meta.is_dir()
            || file_io::metadata_is_windows_reparse(&meta)
            || meta.file_type().is_symlink()
            || !canonical.starts_with(root.canonicalize().map_err(|error| error.to_string())?)
        {
            return Err("Refusing to open an unsafe models folder.".into());
        }
        diagnostics::open_local_path(&path, false)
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
