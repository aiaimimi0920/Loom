//! Presentation visibility is independent of background saves, commands and subscriptions.
use super::*;
use tauri::Emitter;

static VISIBLE: AtomicBool = AtomicBool::new(true);

pub(super) fn set_main_visible(app: &tauri::AppHandle, visible: bool) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if VISIBLE.swap(visible, Ordering::AcqRel) == visible {
        return;
    }
    let _ = window.emit(tray::LOOM_WINDOW_VISIBLE_EVENT, visible);
    #[cfg(windows)]
    if let Err(error) = window.with_webview(|webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL,
        };
        use windows_core::Interface;

        // Hiding the parent HWND alone leaves the document visible and still painting.
        // Hide the controller, not the JS runtime: background saves and subscriptions stay alive.
        // Read the latest state on the UI/COM thread so a queued hide cannot undo a restore.
        let visible = VISIBLE.load(Ordering::Acquire);
        let controller = webview.controller();
        if let Err(error) = unsafe { controller.SetIsVisible(visible) } {
            eprintln!("[WARN] WebView2 controller visibility: {error}");
        }
        let target = if visible { NORMAL } else { LOW };
        let result = (|| -> windows_core::Result<()> {
            let core = unsafe { controller.CoreWebView2()? };
            let core = match core.cast::<ICoreWebView2_19>() {
                Ok(core) => core,
                Err(error) if error.code().0 == windows_sys::Win32::Foundation::E_NOINTERFACE => {
                    return Ok(()); // Older runtime: controller visibility still applies.
                }
                Err(error) => return Err(error),
            };
            unsafe {
                core.SetMemoryUsageTargetLevel(target)?;
            }
            if std::env::var("LOOM_SMOKE_ALLOW_MULTIPLE_INSTANCES").as_deref() == Ok("1") {
                let mut actual = NORMAL;
                unsafe {
                    core.MemoryUsageTargetLevel(&mut actual)?;
                }
                eprintln!("loom-webview-memory-target={}", actual.0);
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("[WARN] WebView2 memory target: {error}");
        }
    }) {
        eprintln!("[WARN] Schedule WebView2 memory target: {error}");
    }
}

pub(super) fn sync_main_visibility(window: &tauri::Window) {
    if window.label() != "main" {
        return;
    }
    if let (Ok(shown), Ok(minimized)) = (window.is_visible(), window.is_minimized()) {
        set_main_visible(window.app_handle(), shown && !minimized);
    }
}
