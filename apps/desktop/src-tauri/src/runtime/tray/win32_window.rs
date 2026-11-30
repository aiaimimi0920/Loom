//! Win32 popup window class, per-panel state ownership, and monitor work-area queries.

use super::{
    model::{row_height_for_dpi, PixelRect, TrayMenuItem},
    win32_paint::{measure_panel_width, paint_panel_window, OwnedFont},
};
use std::{
    cell::Cell,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    System::{LibraryLoader::GetModuleHandleW, SystemServices::SS_NOTIFY},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsWindow, LoadCursorW,
        RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow, CREATESTRUCTW,
        GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SW_SHOWNOACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED,
        WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCREATE, WM_NCDESTROY,
        WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

static TRAY_CLASS_ATOM: OnceLock<Result<u16, String>> = OnceLock::new();

pub(super) struct PanelState {
    pub dpi: u32,
    pub row_height: i32,
    pub font: OwnedFont,
    pub items: Vec<TrayMenuItem>,
    pub focused: Cell<Option<usize>>,
    pub destroyed: Cell<bool>,
    pub canceled: Cell<bool>,
}

pub(super) struct PopupPage {
    pub hwnd: HWND,
    pub bounds: PixelRect,
    pub parent_index: Option<usize>,
    pub state: Box<PanelState>,
}

impl PopupPage {
    pub(super) fn alive(&self) -> bool {
        !self.state.destroyed.get() && unsafe { IsWindow(self.hwnd) != 0 }
    }

    pub(super) fn set_focused(&self, next: Option<usize>) {
        if self.state.focused.replace(next) != next && self.alive() {
            unsafe {
                let _ = InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }
}

impl Drop for PopupPage {
    fn drop(&mut self) {
        if self.alive() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn ensure_tray_window_class() -> Result<u16, String> {
    TRAY_CLASS_ATOM
        .get_or_init(|| unsafe {
            let class_name: Vec<u16> = "LoomNeuroTrayMenu\0".encode_utf16().collect();
            let instance = GetModuleHandleW(null());
            let cursor = LoadCursorW(null_mut(), IDC_ARROW);
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(tray_panel_wndproc);
            wc.hInstance = instance;
            wc.hCursor = cursor;
            wc.lpszClassName = class_name.as_ptr();
            let atom = RegisterClassExW(&wc);
            if atom == 0 {
                Err("Failed to register LoomNeuroTrayMenu window class".to_owned())
            } else {
                Ok(atom)
            }
        })
        .clone()
}

unsafe extern "system" fn tray_panel_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if msg == WM_NCCREATE {
            let create = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PanelState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &*ptr;
        match msg {
            WM_ERASEBKGND => 1,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_PAINT => {
                paint_panel_window(
                    hwnd,
                    state.dpi,
                    state.row_height,
                    &state.font,
                    &state.items,
                    state.focused.get(),
                );
                0
            }
            WM_CANCELMODE | WM_CAPTURECHANGED | WM_CLOSE | WM_DPICHANGED => {
                state.canceled.set(true);
                0
            }
            WM_NCDESTROY => {
                state.destroyed.set(true);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or(0)
}

pub(super) fn monitor_work_area(x: i32, y: i32) -> Result<PixelRect, String> {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return Err("Failed to read tray monitor work area".to_owned());
    }
    Ok(PixelRect {
        left: info.rcWork.left,
        top: info.rcWork.top,
        right: info.rcWork.right,
        bottom: info.rcWork.bottom,
    })
}

pub(super) fn create_popup_page(
    owner: HWND,
    dpi: u32,
    items: Vec<TrayMenuItem>,
    parent_index: Option<usize>,
    place: impl FnOnce(i32, i32) -> PixelRect,
) -> Result<PopupPage, String> {
    ensure_tray_window_class()?;
    let font = OwnedFont::new(dpi)?;
    let row_height = row_height_for_dpi(dpi);
    let min_logical = if parent_index.is_some() { 164 } else { 220 };
    let desired_w = measure_panel_width(owner, dpi, &font, &items, min_logical)?;
    let desired_h = (items.len() as i32 * row_height).max(row_height);
    let bounds = place(desired_w, desired_h);
    let state = Box::new(PanelState {
        dpi,
        row_height,
        font,
        items,
        focused: Cell::new(None),
        destroyed: Cell::new(false),
        canceled: Cell::new(false),
    });
    let class_name: Vec<u16> = "LoomNeuroTrayMenu\0".encode_utf16().collect();
    let title: Vec<u16> = "Loom Menu\0".encode_utf16().collect();
    let state_ptr = (&*state as *const PanelState).cast::<core::ffi::c_void>();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | SS_NOTIFY,
            bounds.left,
            bounds.top,
            bounds.width(),
            bounds.height(),
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            state_ptr,
        )
    };
    if hwnd.is_null() {
        return Err("Failed to create Loom tray popup window".to_owned());
    }
    let page = PopupPage {
        hwnd,
        bounds,
        parent_index,
        state,
    };
    unsafe {
        let _ = SetWindowPos(
            page.hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
        let _ = ShowWindow(page.hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(page)
}
