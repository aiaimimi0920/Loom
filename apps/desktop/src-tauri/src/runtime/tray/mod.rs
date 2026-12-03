//! Loom desktop system tray facade modeled on Otter's native neuro-mini tray experience.

pub(crate) mod model;
#[cfg(target_os = "windows")]
mod startup;
#[cfg(test)]
mod tests;
#[cfg(target_os = "windows")]
mod win32_paint;
#[cfg(target_os = "windows")]
mod win32_popup;
#[cfg(target_os = "windows")]
mod win32_window;

use super::*;
use model::{build_tray_menu, TrayAction, TrayLanguage};
use std::sync::atomic::{AtomicU8, Ordering};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Emitter;

pub(super) const LOOM_TRAY_ID: &str = "loom";
pub(super) const LOOM_TRAY_LANGUAGE_EVENT: &str = "loom://tray-language";
pub(super) const LOOM_WINDOW_VISIBLE_EVENT: &str = "loom://window-visible";

static LOOM_TRAY_LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub(super) fn read_loom_persisted_tray_language() -> TrayLanguage {
    let path = desktop_control_plane_root()
        .join("settings")
        .join("settings.json");
    let raw = read_bounded_regular_file(&path, MAX_SETTINGS_FILE_BYTES, "Loom tray language")
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| {
            value
                .get("general")
                .and_then(|general| general.get("language"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    TrayLanguage::from_persisted(raw.as_deref())
}

pub(super) fn current_tray_language() -> TrayLanguage {
    TrayLanguage::from_u8(LOOM_TRAY_LANGUAGE.load(Ordering::Acquire))
}

pub(super) fn store_tray_language(raw_language: Option<&str>) -> TrayLanguage {
    let language = TrayLanguage::from_persisted(raw_language);
    LOOM_TRAY_LANGUAGE.store(language.as_u8(), Ordering::Release);
    language
}

pub(super) fn sync_tray_language(app: &tauri::AppHandle, raw_language: Option<&str>) {
    let language = store_tray_language(raw_language);
    if let Some(tray) = app.tray_by_id(LOOM_TRAY_ID) {
        let _ = tray.set_tooltip(Some(language.tooltip()));
    }
}

#[tauri::command]
pub(super) fn set_loom_tray_language(app: tauri::AppHandle, language: String) {
    sync_tray_language(&app, Some(&language));
}

pub(super) fn restore_main_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let shown = window.show().is_ok();
    let _ = window.unminimize();
    if shown && matches!(window.is_minimized(), Ok(false)) {
        display_visibility::set_main_visible(app, true);
    }
    let _ = window.set_focus();
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
            };
            let raw = hwnd.0;
            if IsIconic(raw) != 0 {
                let _ = ShowWindow(raw, SW_RESTORE);
            }
            let _ = SetForegroundWindow(raw);
        }
    }
}

fn persist_tray_language_in_background(language: TrayLanguage) {
    std::thread::spawn(move || {
        let base_url = resolve_command_base_url(String::new());
        let Ok(current) = http_get_json(&base_url, "/v1/settings") else {
            return;
        };
        let mut settings = current
            .get("settings")
            .cloned()
            .unwrap_or_else(|| current.clone());
        let Some(root) = settings.as_object_mut() else {
            return;
        };
        let Some(general) = root.get_mut("general").and_then(Value::as_object_mut) else {
            return;
        };
        general.insert(
            "language".to_owned(),
            Value::String(language.code().to_owned()),
        );
        let _ = http_put_json(&base_url, "/v1/settings", &settings);
    });
}

fn execute_tray_action(app: &tauri::AppHandle, action: TrayAction) {
    match action {
        TrayAction::OpenLoom => restore_main_window(app),
        TrayAction::SetAutostart(enabled) =>
        {
            #[cfg(target_os = "windows")]
            if let Err(error) = startup::set_enabled(enabled) {
                let message = match current_tray_language() {
                    TrayLanguage::English => "Could not change startup at sign-in",
                    TrayLanguage::SimplifiedChinese => "未能更改自启动设置",
                };
                let text: Vec<u16> = format!("{message}: {error}\0").encode_utf16().collect();
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
                    MessageBoxW(
                        std::ptr::null_mut(),
                        text.as_ptr(),
                        windows_sys::w!("Loom"),
                        MB_ICONERROR,
                    );
                }
            }
        }
        TrayAction::SetLanguage(language) => {
            sync_tray_language(app, Some(language.code()));
            let _ = app.emit(LOOM_TRAY_LANGUAGE_EVENT, language.code());
            persist_tray_language_in_background(language);
        }
        TrayAction::Exit => {
            begin_desktop_exit();
            app.exit(0);
        }
    }
}

#[cfg(target_os = "windows")]
fn open_tray_context_menu(app: &tauri::AppHandle, anchor: (i32, i32)) {
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = app_handle.get_webview_window("main") else {
            return;
        };
        let Ok(hwnd) = window.hwnd() else {
            return;
        };
        let language = current_tray_language();
        let startup = startup::enabled()
            .inspect_err(|error| eprintln!("[WARN] Loom startup setting: {error}"))
            .ok();
        let tree = build_tray_menu(language, startup);
        match win32_popup::track_tray_popup(hwnd.0, tree, anchor) {
            Ok(Some(action)) => execute_tray_action(&app_handle, action),
            Ok(None) => {}
            Err(error) => eprintln!("[WARN] Failed to open Loom native tray menu: {error}"),
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn open_tray_context_menu(app: &tauri::AppHandle, _anchor: (i32, i32)) {
    restore_main_window(app);
}

pub(super) fn setup_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let initial_language = read_loom_persisted_tray_language();
    LOOM_TRAY_LANGUAGE.store(initial_language.as_u8(), Ordering::Release);

    let mut builder = TrayIconBuilder::with_id(LOOM_TRAY_ID)
        .tooltip(initial_language.tooltip())
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                restore_main_window(tray.app_handle());
            }
            TrayIconEvent::Click {
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                position,
                ..
            } => {
                open_tray_context_menu(
                    tray.app_handle(),
                    (position.x.round() as i32, position.y.round() as i32),
                );
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    } else {
        let icon = tauri::image::Image::from_bytes(include_bytes!("../../../icons/icon.png"))?;
        builder = builder.icon(icon);
    }
    app.manage(builder.build(app)?);
    Ok(())
}
