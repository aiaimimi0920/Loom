//! Tauri application bootstrap, tray lifecycle, and command registration.

use super::*;

#[cfg(target_os = "windows")]
pub(super) fn configured_webview2_browser_args() -> Option<String> {
    let port = std::env::var(LOOM_WEBVIEW2_REMOTE_DEBUGGING_PORT_ENV)
        .ok()?
        .trim()
        .parse::<u16>()
        .ok()?;
    if port == 0 {
        return None;
    }
    Some(format!(
        "{DEFAULT_WEBVIEW2_BROWSER_ARGS} --remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
    ))
}

#[cfg(target_os = "windows")]
pub(super) fn configure_webview2_browser_args(context: &mut tauri::Context<tauri::Wry>) {
    let Some(arguments) = configured_webview2_browser_args() else {
        return;
    };
    for window in &mut context.config_mut().app.windows {
        window.additional_browser_args = Some(arguments.clone());
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    LOOM_EXITING.store(false, Ordering::Release);
    let mut context = tauri::generate_context!();
    #[cfg(target_os = "windows")]
    configure_webview2_browser_args(&mut context);

    let mut builder = tauri::Builder::default();
    let allow_multiple_instances = matches!(
        std::env::var("LOOM_SMOKE_ALLOW_MULTIPLE_INSTANCES").as_deref(),
        Ok("1")
    );
    if !allow_multiple_instances {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::restore_main_window(app);
        }));
    }

    let run_result = builder
        .setup(|app| {
            otter_bridge_subscription::start()?;
            let general =
                read_loom_persisted_general_settings().unwrap_or(LoomGeneralRuntimeSettings {
                    minimize_to_tray: true,
                });
            LOOM_CLOSE_TO_TRAY.store(general.minimize_to_tray, Ordering::Relaxed);
            let settings = read_loom_persisted_cache_settings().unwrap_or_default();
            std::thread::spawn(move || {
                let _ = apply_loom_cache_preferences(&settings);
            });
            if !is_remote_connection_mode() {
                std::thread::spawn(|| {
                    if let Err(error) = start_loom_daemon_blocking() {
                        eprintln!("[ERROR] Failed to start Loom local service: {error}");
                    }
                });
            }
            if let Some(window) = app.get_webview_window("main") {
                let icon = tauri::image::Image::from_bytes(include_bytes!("../../icons/icon.png"))?;
                window.set_icon(icon)?;
            }
            tray::setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if LOOM_CLOSE_TO_TRAY.load(Ordering::Relaxed) {
                    api.prevent_close();
                    if window.hide().is_ok() {
                        if window.label() == "main" {
                            display_visibility::set_main_visible(window.app_handle(), false);
                        }
                    }
                } else {
                    begin_desktop_exit();
                    window.app_handle().exit(0);
                }
            } else if matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(true)) {
                display_visibility::sync_main_visibility(window);
            }
        })
        .invoke_handler(tauri::generate_handler![
            otter_bridge_subscription::read_otter_bridge_subscription_state,
            daemon::resolve_loom_daemon_url,
            connection_profile::get_loom_connection_profile,
            connection_profile::save_loom_connection_profile,
            diagnostics::resolve_application_diagnostics,
            diagnostics::open_application_log_location,
            diagnostics::open_external_url,
            diagnostics::open_mcp_source_url,
            loom_cache::apply_loom_general_settings,
            tray::set_loom_tray_language,
            loom_cache::get_loom_cache_snapshot,
            loom_cache::apply_loom_cache_settings,
            loom_cache::clear_loom_cache,
            otter_cache::get_otter_cache_snapshot,
            otter_watermark::read_otter_watermark,
            otter_watermark::save_otter_watermark,
            otter_cache::wait_for_otter_cache_settings,
            otter_cache::clear_otter_cache,
            daemon::read_loom_snapshot,
            commands::start_loom_daemon,
            commands::get_loom_daemon_json,
            commands::put_loom_daemon_json,
            commands::delete_loom_daemon_json,
            commands::post_loom_daemon_json,
            commands::open_loom_models_folder,
            account_login::open_loom_account_login,
            account_login::open_loom_naccount_login,
            account_login::open_loom_naccount_center,
            commands::read_otter_canvas_preview
        ])
        .run(context);
    begin_desktop_exit();
    run_result.expect("error while running Loom desktop");
}
