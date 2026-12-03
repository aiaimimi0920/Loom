//! Offscreen GDI rendering and font ownership using Otter's neuro-mini native palette.

use super::model::{row_columns, scaled, PixelRect, TrayMenuItem};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, RECT},
    Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontIndirectW,
        DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GetDC, GetStockObject,
        ReleaseDC, RestoreDC, SaveDC, SelectObject, SetBkMode, SetDCBrushColor, SetTextColor,
        CLEARTYPE_QUALITY, DC_BRUSH, DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
        DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_NORMAL, HDC, HFONT, HGDIOBJ, LOGFONTW,
        PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    },
    UI::WindowsAndMessaging::GetClientRect,
};

// Exact Win32 COLORREF (0x00BBGGRR) constants aligned with Otter's native_menu_panel_draw.rs.
const COLOR_PANEL_BG: COLORREF = 0x0018_120e; // #0e1218 (--n-panel)
const COLOR_PANEL_BORDER: COLORREF = 0x0033_2820; // #202833 subtle 1px edge frame
const COLOR_ROW_HOVER: COLORREF = 0x002c_2218; // #18222c (--n-hover)
const COLOR_SIGNAL_BAR: COLORREF = 0x0038_ffd9; // #d9ff38 (--n-signal)
const COLOR_TEXT: COLORREF = 0x00ef_f8f7; // #f7f8ef (--n-text)
const COLOR_MUTED: COLORREF = 0x009f_9a92; // #929a9f (--n-muted)

pub(super) struct OwnedFont(HFONT);

impl OwnedFont {
    pub(super) fn new(dpi: u32) -> Result<Self, String> {
        let mut descriptor: LOGFONTW = unsafe { std::mem::zeroed() };
        descriptor.lfHeight = -scaled(13, dpi);
        descriptor.lfWeight = FW_NORMAL as i32;
        descriptor.lfCharSet = DEFAULT_CHARSET;
        descriptor.lfQuality = CLEARTYPE_QUALITY;
        for (slot, unit) in descriptor
            .lfFaceName
            .iter_mut()
            .zip("Microsoft YaHei UI".encode_utf16())
        {
            *slot = unit;
        }
        let handle = unsafe { CreateFontIndirectW(&descriptor) };
        if handle.is_null() {
            Err("Failed to create tray menu font".to_owned())
        } else {
            Ok(Self(handle))
        }
    }

    pub(super) fn raw(&self) -> HGDIOBJ {
        self.0
    }
}

impl Drop for OwnedFont {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

struct SavedDc(HDC, i32);

impl Drop for SavedDc {
    fn drop(&mut self) {
        if self.1 != 0 {
            unsafe {
                let _ = RestoreDC(self.0, self.1);
            }
        }
    }
}

struct WindowMeasureDc(HWND, HDC, i32);

impl Drop for WindowMeasureDc {
    fn drop(&mut self) {
        unsafe {
            if self.2 != 0 {
                let _ = RestoreDC(self.1, self.2);
            }
            if !self.1.is_null() {
                let _ = ReleaseDC(self.0, self.1);
            }
        }
    }
}

struct PaintGuard(HWND, PAINTSTRUCT);

impl Drop for PaintGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = EndPaint(self.0, &self.1);
        }
    }
}

struct OffscreenBuffer {
    mem_dc: HDC,
    bitmap: HGDIOBJ,
    previous_bitmap: HGDIOBJ,
}

impl OffscreenBuffer {
    unsafe fn create(target_dc: HDC, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let mem_dc = CreateCompatibleDC(target_dc);
        if mem_dc.is_null() {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(target_dc, width, height);
        if bitmap.is_null() {
            let _ = DeleteDC(mem_dc);
            return None;
        }
        let previous_bitmap = SelectObject(mem_dc, bitmap);
        if previous_bitmap.is_null() {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(mem_dc);
            return None;
        }
        Some(Self {
            mem_dc,
            bitmap,
            previous_bitmap,
        })
    }
}

impl Drop for OffscreenBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() && !self.previous_bitmap.is_null() {
                let _ = SelectObject(self.mem_dc, self.previous_bitmap);
            }
            if !self.bitmap.is_null() {
                let _ = DeleteObject(self.bitmap);
            }
            if !self.mem_dc.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

fn to_win_rect(rect: PixelRect) -> RECT {
    RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

unsafe fn fill_solid(dc: HDC, rect: PixelRect, color: COLORREF) {
    let raw = to_win_rect(rect);
    SetDCBrushColor(dc, color);
    FillRect(dc, &raw, GetStockObject(DC_BRUSH));
}

unsafe fn frame_solid(dc: HDC, rect: PixelRect, color: COLORREF) {
    let raw = to_win_rect(rect);
    SetDCBrushColor(dc, color);
    FrameRect(dc, &raw, GetStockObject(DC_BRUSH));
}

unsafe fn draw_singleline_text(dc: HDC, units: &mut [u16], rect: PixelRect, format: u32) {
    if units.is_empty() || rect.left >= rect.right || rect.top >= rect.bottom {
        return;
    }
    let mut raw = to_win_rect(rect);
    let _ = DrawTextW(
        dc,
        units.as_mut_ptr(),
        units.len() as i32,
        &mut raw,
        format | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
    );
}

pub(super) fn measure_panel_width(
    owner: HWND,
    dpi: u32,
    font: &OwnedFont,
    items: &[TrayMenuItem],
    min_logical_width: i32,
) -> Result<i32, String> {
    let dc = unsafe { GetDC(owner) };
    if dc.is_null() {
        return Err("Failed to acquire tray measurement DC".to_owned());
    }
    let saved = unsafe { SaveDC(dc) };
    let _guard = WindowMeasureDc(owner, dc, saved);
    if saved == 0 {
        return Err("Failed to save tray measurement DC".to_owned());
    }
    unsafe {
        SelectObject(dc, font.raw());
    }
    let mut max_label = 0i32;
    let mut utf16 = Vec::new();
    for item in items {
        utf16.clear();
        utf16.extend(item.label.encode_utf16());
        if utf16.is_empty() {
            continue;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let measured = unsafe {
            DrawTextW(
                dc,
                utf16.as_mut_ptr(),
                utf16.len() as i32,
                &mut rect,
                DT_CALCRECT | DT_SINGLELINE | DT_LEFT | DT_NOPREFIX,
            )
        };
        if measured > 0 {
            max_label = max_label.max(rect.right - rect.left);
        }
    }
    Ok((max_label + scaled(72, dpi)).max(scaled(min_logical_width, dpi)))
}

pub(super) unsafe fn paint_panel_window(
    hwnd: HWND,
    dpi: u32,
    row_height: i32,
    font: &OwnedFont,
    items: &[TrayMenuItem],
    focused: Option<usize>,
) {
    let mut paint = PaintGuard(hwnd, std::mem::zeroed());
    let target_dc = BeginPaint(hwnd, &mut paint.1);
    if target_dc.is_null() {
        return;
    }
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if GetClientRect(hwnd, &mut client) == 0 {
        return;
    }
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    let Some(buffer) = OffscreenBuffer::create(target_dc, width, height) else {
        return;
    };
    let saved = SaveDC(buffer.mem_dc);
    if saved == 0 {
        return;
    }
    let _saved = SavedDc(buffer.mem_dc, saved);
    paint_panel_surface(
        buffer.mem_dc,
        width,
        height,
        dpi,
        row_height,
        font,
        items,
        focused,
    );
    let _ = BitBlt(target_dc, 0, 0, width, height, buffer.mem_dc, 0, 0, SRCCOPY);
}

unsafe fn paint_panel_surface(
    dc: HDC,
    width: i32,
    height: i32,
    dpi: u32,
    row_height: i32,
    font: &OwnedFont,
    items: &[TrayMenuItem],
    focused: Option<usize>,
) {
    let full = PixelRect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    fill_solid(dc, full, COLOR_PANEL_BG);
    frame_solid(dc, full, COLOR_PANEL_BORDER);
    SetBkMode(dc, TRANSPARENT as i32);
    SelectObject(dc, font.raw());

    let mut label_units = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let top = index as i32 * row_height;
        if top >= height {
            break;
        }
        let row_rect = PixelRect {
            left: 0,
            top,
            right: width,
            bottom: (top + row_height).min(height),
        };
        let is_focused = focused == Some(index) && item.enabled;
        if is_focused {
            let hover_rect = PixelRect {
                left: 1.min(width),
                top: row_rect.top.max(1),
                right: (width - 1).max(1.min(width)),
                bottom: row_rect.bottom.min((height - 1).max(row_rect.top.max(1))),
            };
            fill_solid(dc, hover_rect, COLOR_ROW_HOVER);
            let marker = PixelRect {
                left: 0,
                top: row_rect.top,
                right: scaled(2, dpi).max(1).min(width),
                bottom: row_rect.bottom,
            };
            fill_solid(dc, marker, COLOR_SIGNAL_BAR);
        }
        SetTextColor(
            dc,
            if item.enabled {
                COLOR_TEXT
            } else {
                COLOR_MUTED
            },
        );
        let cols = row_columns(row_rect, dpi);
        if item.checked {
            let mut mark = [if item.radio {
                '●' as u16
            } else {
                '✓' as u16
            }];
            draw_singleline_text(dc, &mut mark, cols.mark, DT_CENTER | DT_NOPREFIX);
        }
        if item.children.is_some() {
            let mut chevron = ['›' as u16];
            draw_singleline_text(dc, &mut chevron, cols.arrow, DT_CENTER | DT_NOPREFIX);
        }
        label_units.clear();
        label_units.extend(item.label.encode_utf16());
        draw_singleline_text(dc, &mut label_units, cols.label, DT_LEFT | DT_NOPREFIX);
    }

    let _ = null_mut::<core::ffi::c_void>();
}
