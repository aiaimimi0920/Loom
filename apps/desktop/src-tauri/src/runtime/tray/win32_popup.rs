//! Cascade session controller and modal pointer/keyboard loop for Loom's tray menu.

use super::{
    model::{
        hit_test_row, place_submenu_popup, place_tray_root_popup, PixelRect, TrayAction,
        TrayMenuItem,
    },
    win32_window::{create_popup_page, monitor_work_area, PopupPage},
};
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_LBUTTON,
            VK_MBUTTON, VK_RBUTTON,
        },
        WindowsAndMessaging::{
            DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, IsWindow, KillTimer,
            LoadCursorW, PostMessageW, PostQuitMessage, SetCursor, SetTimer, TranslateMessage,
            IDC_ARROW, MSG, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
            WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_NCRBUTTONDOWN, WM_NULL, WM_RBUTTONDOWN,
            WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER,
        },
    },
};

static TRAY_POPUP_ACTIVE: AtomicBool = AtomicBool::new(false);
const TRAY_TIMER_ID: usize = 0x4C4D_5452;

struct ActivePopupGuard;

impl ActivePopupGuard {
    fn acquire() -> Option<Self> {
        (!TRAY_POPUP_ACTIVE.swap(true, Ordering::AcqRel)).then(|| Self)
    }
}

impl Drop for ActivePopupGuard {
    fn drop(&mut self) {
        TRAY_POPUP_ACTIVE.store(false, Ordering::Release);
    }
}

struct TrayPopupSession {
    owner: HWND,
    dpi: u32,
    root: PopupPage,
    submenu: RefCell<Option<PopupPage>>,
    pressed: Cell<Option<(usize, usize)>>,
    selected: Cell<Option<TrayAction>>,
    closed: Cell<bool>,
}

impl TrayPopupSession {
    fn open(owner: HWND, items: Vec<TrayMenuItem>, mut anchor: POINT) -> Result<Self, String> {
        if anchor.x == 0 && anchor.y == 0 {
            unsafe {
                let _ = GetCursorPos(&mut anchor);
            }
        }
        let raw_dpi = unsafe { GetDpiForWindow(owner) };
        let dpi = if raw_dpi == 0 {
            96
        } else {
            raw_dpi.clamp(48, 768)
        };
        let work = monitor_work_area(anchor.x, anchor.y)?;
        let root = create_popup_page(owner, dpi, items, None, |w, h| {
            place_tray_root_popup(anchor.x, anchor.y, w, h, work)
        })?;
        Ok(Self {
            owner,
            dpi,
            root,
            submenu: RefCell::new(None),
            pressed: Cell::new(None),
            selected: Cell::new(None),
            closed: Cell::new(false),
        })
    }

    fn check_health(&self) -> bool {
        if self.closed.get() || !self.root.alive() || self.root.state.canceled.get() {
            self.closed.set(true);
            return false;
        }
        if let Some(sub) = self.submenu.borrow().as_ref() {
            if !sub.alive() || sub.state.canceled.get() {
                self.closed.set(true);
                return false;
            }
        }
        true
    }

    fn open_submenu(&self, root_index: usize) -> Result<(), String> {
        if self
            .submenu
            .borrow()
            .as_ref()
            .is_some_and(|sub| sub.parent_index == Some(root_index))
        {
            return Ok(());
        }
        *self.submenu.borrow_mut() = None;
        let Some(children) = self
            .root
            .state
            .items
            .get(root_index)
            .filter(|item| item.enabled)
            .and_then(|item| item.children.clone())
        else {
            return Ok(());
        };
        let parent_row = PixelRect {
            left: self.root.bounds.left,
            top: self.root.bounds.top + root_index as i32 * self.root.state.row_height,
            right: self.root.bounds.right,
            bottom: self.root.bounds.top + (root_index as i32 + 1) * self.root.state.row_height,
        };
        let work = monitor_work_area(parent_row.right, parent_row.top)?;
        let sub = create_popup_page(self.owner, self.dpi, children, Some(root_index), |w, h| {
            place_submenu_popup(parent_row, w, h, work)
        })?;
        *self.submenu.borrow_mut() = Some(sub);
        Ok(())
    }

    fn hit_test(&self, screen_x: i32, screen_y: i32) -> Option<(usize, usize)> {
        if let Some(sub) = self.submenu.borrow().as_ref() {
            if let Some(idx) = hit_test_row(
                sub.bounds,
                sub.state.row_height,
                sub.state.items.len(),
                screen_x,
                screen_y,
            ) {
                return sub.state.items[idx].enabled.then_some((1, idx));
            }
            if sub.bounds.contains(screen_x, screen_y) {
                return None;
            }
        }
        let idx = hit_test_row(
            self.root.bounds,
            self.root.state.row_height,
            self.root.state.items.len(),
            screen_x,
            screen_y,
        )?;
        self.root.state.items[idx].enabled.then_some((0, idx))
    }

    fn contains_point(&self, screen_x: i32, screen_y: i32) -> bool {
        self.root.bounds.contains(screen_x, screen_y)
            || self
                .submenu
                .borrow()
                .as_ref()
                .is_some_and(|sub| sub.bounds.contains(screen_x, screen_y))
    }

    fn on_mouse_move(&self, screen_x: i32, screen_y: i32) {
        if let Some(sub) = self.submenu.borrow().as_ref() {
            if sub.bounds.contains(screen_x, screen_y) {
                let idx = hit_test_row(
                    sub.bounds,
                    sub.state.row_height,
                    sub.state.items.len(),
                    screen_x,
                    screen_y,
                )
                .filter(|&i| sub.state.items[i].enabled);
                sub.set_focused(idx);
                return;
            }
        }
        if self.root.bounds.contains(screen_x, screen_y) {
            let idx = hit_test_row(
                self.root.bounds,
                self.root.state.row_height,
                self.root.state.items.len(),
                screen_x,
                screen_y,
            )
            .filter(|&i| self.root.state.items[i].enabled);
            self.root.set_focused(idx);
            match idx {
                Some(i) if self.root.state.items[i].children.is_some() => {
                    let _ = self.open_submenu(i);
                }
                _ => *self.submenu.borrow_mut() = None,
            }
            return;
        }
        if let Some(sub) = self.submenu.borrow().as_ref() {
            sub.set_focused(None);
            self.root.set_focused(sub.parent_index);
        } else {
            self.root.set_focused(None);
        }
    }

    fn activate_item(&self, level: usize, index: usize) {
        if level == 1 {
            if let Some(action) = self
                .submenu
                .borrow()
                .as_ref()
                .and_then(|sub| sub.state.items.get(index))
                .filter(|item| item.enabled)
                .and_then(|item| item.action)
            {
                self.selected.set(Some(action));
                self.closed.set(true);
            }
            return;
        }
        let Some(item) = self.root.state.items.get(index).filter(|item| item.enabled) else {
            return;
        };
        if item.children.is_some() {
            let _ = self.open_submenu(index);
        } else if let Some(action) = item.action {
            self.selected.set(Some(action));
            self.closed.set(true);
        }
    }

    fn expand_focused_submenu(&self) {
        let Some(idx) = self.root.state.focused.get() else {
            return;
        };
        if self.root.state.items[idx].children.is_some() && self.open_submenu(idx).is_ok() {
            if let Some(sub) = self.submenu.borrow().as_ref() {
                sub.set_focused(step_focus(&sub.state.items, None, 1));
            }
        }
    }

    fn on_key_down(&self, vk: u32) {
        let in_submenu = self.submenu.borrow().is_some();
        match vk {
            0x1B => {
                if in_submenu {
                    *self.submenu.borrow_mut() = None;
                } else {
                    self.closed.set(true);
                }
            }
            0x25 if in_submenu => *self.submenu.borrow_mut() = None,
            0x26 | 0x28 => {
                let step: isize = if vk == 0x26 { -1 } else { 1 };
                if let Some(sub) = self.submenu.borrow().as_ref() {
                    sub.set_focused(step_focus(&sub.state.items, sub.state.focused.get(), step));
                } else {
                    let next =
                        step_focus(&self.root.state.items, self.root.state.focused.get(), step);
                    self.root.set_focused(next);
                }
            }
            0x27 if !in_submenu => self.expand_focused_submenu(),
            0x0D | 0x20 => {
                if in_submenu {
                    let idx = self
                        .submenu
                        .borrow()
                        .as_ref()
                        .and_then(|sub| sub.state.focused.get());
                    if let Some(idx) = idx {
                        self.activate_item(1, idx);
                    }
                } else if self
                    .root
                    .state
                    .focused
                    .get()
                    .is_some_and(|i| self.root.state.items[i].children.is_some())
                {
                    self.expand_focused_submenu();
                } else if let Some(idx) = self.root.state.focused.get() {
                    self.activate_item(0, idx);
                }
            }
            0x12 | 0x79 => self.closed.set(true),
            _ => {}
        }
    }
}

fn step_focus(items: &[TrayMenuItem], current: Option<usize>, step: isize) -> Option<usize> {
    let count = items.len();
    if count == 0 {
        return None;
    }
    let start = current
        .map(|i| i as isize)
        .unwrap_or(if step > 0 { -1 } else { 0 });
    (1..=count)
        .map(|offset| (start + step * offset as isize).rem_euclid(count as isize) as usize)
        .find(|&idx| items[idx].enabled)
}

struct MenuInputGuard {
    hwnd: HWND,
    keys: Vec<i32>,
}

impl Drop for MenuInputGuard {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                let _ = KillTimer(self.hwnd, TRAY_TIMER_ID);
                for key in &self.keys {
                    UnregisterHotKey(self.hwnd, *key);
                }
            }
        }
    }
}

pub(super) fn track_tray_popup(
    owner: HWND,
    items: Vec<TrayMenuItem>,
    anchor: (i32, i32),
) -> Result<Option<TrayAction>, String> {
    let Some(_single) = ActivePopupGuard::acquire() else {
        return Ok(None);
    };
    // Explorer's overflow flyout must keep foreground ownership on hover.
    let active_foreground = unsafe { GetForegroundWindow() };
    let cursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
    let session = TrayPopupSession::open(
        owner,
        items,
        POINT {
            x: anchor.0,
            y: anchor.1,
        },
    )?;
    let root_hwnd = session.root.hwnd;
    let mut input = MenuInputGuard {
        hwnd: root_hwnd,
        keys: Vec::new(),
    };
    unsafe {
        SetCursor(cursor);
        if SetTimer(root_hwnd, TRAY_TIMER_ID, 30, None) == 0 {
            return Err("Failed to start tray lifecycle timer".to_owned());
        }
        for key in [0x1B, 0x25, 0x26, 0x27, 0x28, 0x0D, 0x20] {
            if RegisterHotKey(root_hwnd, key, MOD_NOREPEAT, key as u32) != 0 {
                input.keys.push(key);
            }
        }
    }
    let mut pressed_button: Option<u32> = None;

    while session.check_health() {
        unsafe {
            if GetForegroundWindow() != active_foreground {
                break;
            }
            let mut msg: MSG = std::mem::zeroed();
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            if status == -1 {
                break;
            }
            if status == 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            if !session.check_health() || GetForegroundWindow() != active_foreground {
                // This was already dequeued; do not eat an unrelated window's message.
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                break;
            }
            let ours = msg.hwnd == root_hwnd
                || session
                    .submenu
                    .borrow()
                    .as_ref()
                    .is_some_and(|page| page.hwnd == msg.hwnd);
            match msg.message {
                WM_MOUSEMOVE if ours => {
                    SetCursor(cursor);
                    if let Some(pt) = message_screen_point(&msg) {
                        session.on_mouse_move(pt.x, pt.y);
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN if ours => {
                    let Some(pt) = message_screen_point(&msg) else {
                        break;
                    };
                    if !session.contains_point(pt.x, pt.y) {
                        break;
                    }
                    if pressed_button.is_none() {
                        pressed_button = Some(msg.message);
                        session.pressed.set(session.hit_test(pt.x, pt.y));
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP if ours => {
                    let expected = if msg.message == WM_LBUTTONUP {
                        WM_LBUTTONDOWN
                    } else {
                        WM_RBUTTONDOWN
                    };
                    if pressed_button == Some(expected) {
                        pressed_button = None;
                        let down_target = session.pressed.take();
                        if let Some(pt) = message_screen_point(&msg) {
                            if let Some((lvl, idx)) =
                                down_target.filter(|t| Some(*t) == session.hit_test(pt.x, pt.y))
                            {
                                session.activate_item(lvl, idx);
                            }
                        }
                    }
                }
                WM_HOTKEY | WM_KEYDOWN | WM_SYSKEYDOWN if ours => {
                    session.on_key_down(msg.wParam as u32)
                }
                WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN if ours => break,
                WM_TIMER if msg.hwnd == root_hwnd && msg.wParam == TRAY_TIMER_ID => {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt) == 0
                        || (!session.contains_point(pt.x, pt.y)
                            && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                                .into_iter()
                                .any(|key| GetAsyncKeyState(i32::from(key)) < 0))
                    {
                        break;
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    drop(input);
    let selected = session.selected.get();
    drop(session);
    unsafe {
        if IsWindow(owner) != 0 {
            let _ = PostMessageW(owner, WM_NULL, 0, 0);
        }
    }
    Ok(selected)
}

unsafe fn message_screen_point(msg: &MSG) -> Option<POINT> {
    let mut pt = POINT {
        x: (msg.lParam & 0xffff) as i16 as i32,
        y: ((msg.lParam >> 16) & 0xffff) as i16 as i32,
    };
    (ClientToScreen(msg.hwnd, &mut pt) != 0).then_some(pt)
}
