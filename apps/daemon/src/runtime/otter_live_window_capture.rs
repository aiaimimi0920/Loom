// Win32 window enumeration and bounded GDI/DWM pixel capture for live Otter desktop pins.

#[cfg(all(not(test), target_os = "windows"))]
mod win32_otter_live_capture {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::{LPARAM, RECT};

    type WinBool = i32;
    pub(super) type Hwnd = *mut c_void;
    type Hdc = *mut c_void;
    type HgdIobj = *mut c_void;
    type DpiAwarenessContext = *mut c_void;
    type EnumWindowsProc = Option<unsafe extern "system" fn(Hwnd, LPARAM) -> WinBool>;

    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: DpiAwarenessContext =
        -4isize as DpiAwarenessContext;
    const DWMWA_CLOAKED: u32 = 14;
    pub(super) const GW_HWNDPREV: u32 = 3;
    pub(super) const GWL_EXSTYLE: i32 = -20;
    pub(super) const WS_EX_TRANSPARENT: isize = 0x0000_0020;
    const WM_NULL: u32 = 0x0000;
    const SMTO_BLOCK: u32 = 0x0001;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    pub(super) const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;
    pub(super) const SRCCOPY: u32 = 0x00CC_0020;
    pub(super) const BI_RGB: u32 = 0;
    pub(super) const DIB_RGB_COLORS: u32 = 0;
    const MAX_ENUM_OTTER_WINDOWS: usize = 128;
    const MAX_CAPTURE_DIMENSION: u32 = 4096;
    const MAX_ENCODED_DIMENSION: u32 = 1600;

    #[repr(C)]
    pub(super) struct BitmapInfoHeader {
        pub bi_size: u32,
        pub bi_width: i32,
        pub bi_height: i32,
        pub bi_planes: u16,
        pub bi_bit_count: u16,
        pub bi_compression: u32,
        pub bi_size_image: u32,
        pub bi_x_pels_per_meter: i32,
        pub bi_y_pels_per_meter: i32,
        pub bi_clr_used: u32,
        pub bi_clr_important: u32,
    }

    #[repr(C)]
    pub(super) struct BitmapInfo {
        pub bmi_header: BitmapInfoHeader,
        pub bmi_colors: [u32; 1],
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetThreadDpiAwarenessContext(dpi_context: DpiAwarenessContext) -> DpiAwarenessContext;
        fn EnumWindows(lp_enum_func: EnumWindowsProc, l_param: LPARAM) -> WinBool;
        fn GetClassNameW(hwnd: Hwnd, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        pub(super) fn IsWindowVisible(hwnd: Hwnd) -> WinBool;
        pub(super) fn IsIconic(hwnd: Hwnd) -> WinBool;
        fn IsHungAppWindow(hwnd: Hwnd) -> WinBool;
        pub(super) fn GetWindowRect(hwnd: Hwnd, lp_rect: *mut RECT) -> WinBool;
        pub(super) fn GetWindowDisplayAffinity(hwnd: Hwnd, pdw_affinity: *mut u32) -> WinBool;
        pub(super) fn GetWindowLongPtrW(hwnd: Hwnd, n_index: i32) -> isize;
        pub(super) fn GetWindowThreadProcessId(hwnd: Hwnd, lpdw_process_id: *mut u32) -> u32;
        fn SendMessageTimeoutW(
            hwnd: Hwnd,
            msg: u32,
            w_param: usize,
            l_param: isize,
            fu_flags: u32,
            u_timeout: u32,
            lpdw_result: *mut usize,
        ) -> isize;
        pub(super) fn PrintWindow(hwnd: Hwnd, hdc_blt: Hdc, n_flags: u32) -> WinBool;
        pub(super) fn GetWindow(hwnd: Hwnd, u_cmd: u32) -> Hwnd;
        pub(super) fn GetDC(hwnd: Hwnd) -> Hdc;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        pub(super) fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> WinBool;
        pub(super) fn CreateDIBSection(
            hdc: Hdc,
            pbmi: *const BitmapInfo,
            usage: u32,
            ppv_bits: *mut *mut c_void,
            h_section: *mut c_void,
            offset: u32,
        ) -> HgdIobj;
        pub(super) fn SelectObject(hdc: Hdc, h: HgdIobj) -> HgdIobj;
        fn DeleteObject(ho: HgdIobj) -> WinBool;
        pub(super) fn BitBlt(
            hdc: Hdc,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: Hdc,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> WinBool;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: Hwnd,
            dw_attribute: u32,
            pv_attribute: *mut c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    pub(super) struct DpiScope(DpiAwarenessContext);
    impl DpiScope {
        pub(super) fn enter_per_monitor_v2() -> Self {
            Self(unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            })
        }
    }
    impl Drop for DpiScope {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    pub(super) struct ScreenDc(pub(super) Hdc);
    impl Drop for ScreenDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = ReleaseDC(std::ptr::null_mut(), self.0);
                }
            }
        }
    }

    pub(super) struct MemDc(pub(super) Hdc);
    impl Drop for MemDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    pub(super) struct DibBitmap(pub(super) HgdIobj);
    impl Drop for DibBitmap {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = DeleteObject(self.0);
                }
            }
        }
    }

    #[derive(Clone, Copy)]
    pub(super) struct RawOtterWindow {
        pub hwnd: Hwnd,
        pub kind: otter_canvas::LiveDesktopWindowKind,
        pub rect: RECT,
    }

    pub(super) struct EnumState {
        pub otter_running: bool,
        pub saw_chrome_layer: bool,
        pub visible: Vec<RawOtterWindow>,
        pub port_strips: Vec<RECT>,
        pub link_drawing_window: Option<(Hwnd, RECT)>,
    }

    pub(super) unsafe fn is_dwm_cloaked(hwnd: Hwnd) -> bool {
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) == 0
            && cloaked != 0
    }

    pub(super) unsafe fn window_dpi(hwnd: Hwnd) -> u32 {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            96
        } else {
            dpi.clamp(96, 768)
        }
    }

    unsafe fn window_class_name(hwnd: Hwnd) -> Option<String> {
        let mut class_buf = [0u16; 48];
        let len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        (len > 0).then(|| String::from_utf16_lossy(&class_buf[..len as usize]))
    }

    unsafe fn window_title_text(hwnd: Hwnd) -> String {
        let mut title_buf = [0u16; 64];
        let len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&title_buf[..len as usize])
        }
    }

    pub(super) unsafe fn window_class_kind(
        hwnd: Hwnd,
    ) -> Option<otter_canvas::LiveDesktopWindowKind> {
        match window_class_name(hwnd)?.as_str() {
            "Otter.Native.Workspace" => Some(otter_canvas::LiveDesktopWindowKind::Workspace),
            "Otter.Native.Live" => Some(otter_canvas::LiveDesktopWindowKind::Live),
            "Otter.Native.Tile" => Some(otter_canvas::LiveDesktopWindowKind::Tile),
            _ => None,
        }
    }

    unsafe extern "system" fn visit_window(hwnd: Hwnd, l_param: LPARAM) -> WinBool {
        let state = &mut *(l_param as *mut EnumState);
        if state.visible.len() >= MAX_ENUM_OTTER_WINDOWS {
            return 0;
        }
        let Some(class_name) = window_class_name(hwnd) else {
            return 1;
        };
        if class_name == "Otter.Native.WorkspaceChrome" {
            state.otter_running = true;
            state.saw_chrome_layer = true;
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || is_dwm_cloaked(hwnd) {
                return 1;
            }
            let mut rect: RECT = zeroed();
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return 1;
            }
            let w = rect.right.saturating_sub(rect.left);
            let h = rect.bottom.saturating_sub(rect.top);
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex_style & WS_EX_TRANSPARENT) == 0 {
                if w > 2 && h > 2 && state.port_strips.len() < MAX_ENUM_OTTER_WINDOWS * 2 {
                    state.port_strips.push(rect);
                }
            } else {
                let title = window_title_text(hwnd);
                let is_drawing = title == "Otter \u{00b7} Workspace"
                    || title == "Otter \u{00b7} \u{5de5}\u{4f5c}\u{533a}";
                if is_drawing && w > 4 && h > 4 && state.link_drawing_window.is_none() {
                    state.link_drawing_window = Some((hwnd, rect));
                }
            }
            return 1;
        }

        let kind = match class_name.as_str() {
            "Otter.Native.Workspace" => otter_canvas::LiveDesktopWindowKind::Workspace,
            "Otter.Native.Live" => otter_canvas::LiveDesktopWindowKind::Live,
            "Otter.Native.Tile" => otter_canvas::LiveDesktopWindowKind::Tile,
            _ => return 1,
        };
        state.otter_running = true;
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || is_dwm_cloaked(hwnd) {
            return 1;
        }
        let mut rect: RECT = zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let w = rect.right.saturating_sub(rect.left);
        let h = rect.bottom.saturating_sub(rect.top);
        if (8..=16384).contains(&w) && (8..=16384).contains(&h) {
            state.visible.push(RawOtterWindow { hwnd, kind, rect });
        }
        1
    }

    pub(super) fn enumerate_otter_windows() -> Option<EnumState> {
        let mut state = EnumState {
            otter_running: false,
            saw_chrome_layer: false,
            visible: Vec::new(),
            port_strips: Vec::new(),
            link_drawing_window: None,
        };
        let ok = unsafe {
            EnumWindows(
                Some(visit_window),
                (&mut state as *mut EnumState) as LPARAM,
            )
        };
        if ok == 0 && state.visible.is_empty() && !state.otter_running {
            return None;
        }
        Some(state)
    }

    unsafe fn is_occluded_by_higher_window(target: Hwnd, target_rect: RECT) -> bool {
        let mut target_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(target, &mut target_pid);
        let mut cur = GetWindow(target, GW_HWNDPREV);
        let mut steps = 0usize;
        while !cur.is_null() && steps < 512 {
            steps += 1;
            if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 && !is_dwm_cloaked(cur) {
                let ex_style = GetWindowLongPtrW(cur, GWL_EXSTYLE);
                let click_through = (ex_style & WS_EX_TRANSPARENT) != 0;
                let mut affinity: u32 = 0;
                let excluded = GetWindowDisplayAffinity(cur, &mut affinity) != 0 && affinity != 0;
                let mut cur_pid: u32 = 0;
                let _ = GetWindowThreadProcessId(cur, &mut cur_pid);
                // Ignore Otter's own port/chrome/toolbar helper overlays while still detecting
                // overlapping sibling Otter pins or external topmost windows.
                let is_otter_helper =
                    target_pid != 0 && cur_pid == target_pid && window_class_kind(cur).is_none();
                if !click_through && !excluded && !is_otter_helper {
                    let mut r: RECT = zeroed();
                    if GetWindowRect(cur, &mut r) != 0
                        && r.right > r.left
                        && r.bottom > r.top
                        && r.left < target_rect.right
                        && target_rect.left < r.right
                        && r.top < target_rect.bottom
                        && target_rect.top < r.bottom
                    {
                        return true;
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDPREV);
        }
        false
    }

    pub(super) fn capture_bounded_rgba(hwnd: Hwnd, rect: RECT) -> Option<(u32, u32, Vec<u8>)> {
        let (cap_w, cap_h, bgra) = unsafe { capture_window_bgra(hwnd, rect)? };
        Some(bgra_to_bounded_rgba(cap_w, cap_h, bgra))
    }

    unsafe fn capture_window_bgra(hwnd: Hwnd, rect: RECT) -> Option<(u32, u32, Vec<u8>)> {
        let width = u32::try_from(rect.right.saturating_sub(rect.left)).ok()?;
        let height = u32::try_from(rect.bottom.saturating_sub(rect.top)).ok()?;
        if width == 0
            || height == 0
            || width > MAX_CAPTURE_DIMENSION
            || height > MAX_CAPTURE_DIMENSION
        {
            return None;
        }
        let mut affinity: u32 = 0;
        if GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != 0 {
            return None;
        }
        if IsHungAppWindow(hwnd) != 0 {
            return None;
        }
        let mut ack: usize = 0;
        if SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            0,
            0,
            SMTO_BLOCK | SMTO_ABORTIFHUNG,
            80,
            &mut ack,
        ) == 0
        {
            return None;
        }

        let screen_dc = ScreenDc(GetDC(std::ptr::null_mut()));
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = MemDc(CreateCompatibleDC(screen_dc.0));
        if mem_dc.0.is_null() {
            return None;
        }
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: size_of::<BitmapInfoHeader>() as u32,
                bi_width: width as i32,
                bi_height: -(height as i32),
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: BI_RGB,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = DibBitmap(CreateDIBSection(
            screen_dc.0,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        ));
        if dib.0.is_null() || bits.is_null() {
            return None;
        }
        let byte_len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        let prev = SelectObject(mem_dc.0, dib.0);
        let has_visible_rgb = |slice: &[u8]| {
            slice
                .chunks_exact(4)
                .any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        };

        let mut captured = PrintWindow(hwnd, mem_dc.0, PW_RENDERFULLCONTENT) != 0 && {
            let raw = std::slice::from_raw_parts(bits as *const u8, byte_len);
            has_visible_rgb(raw)
        };
        if !captured && !is_occluded_by_higher_window(hwnd, rect) {
            std::ptr::write_bytes(bits as *mut u8, 0, byte_len);
            captured = BitBlt(
                mem_dc.0,
                0,
                0,
                width as i32,
                height as i32,
                screen_dc.0,
                rect.left,
                rect.top,
                SRCCOPY,
            ) != 0
                && {
                    let raw = std::slice::from_raw_parts(bits as *const u8, byte_len);
                    has_visible_rgb(raw)
                };
        }
        let result =
            captured.then(|| std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec());
        let _ = SelectObject(mem_dc.0, prev);
        result.map(|buf| (width, height, buf))
    }

    fn bgra_to_bounded_rgba(width: u32, height: u32, mut bgra: Vec<u8>) -> (u32, u32, Vec<u8>) {
        let any_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
            if !any_alpha {
                px[3] = 255;
            }
        }
        let max_side = width.max(height);
        if max_side <= MAX_ENCODED_DIMENSION {
            return (width, height, bgra);
        }
        let scale = f64::from(MAX_ENCODED_DIMENSION) / f64::from(max_side);
        let dst_w = ((f64::from(width) * scale).round() as u32).max(1);
        let dst_h = ((f64::from(height) * scale).round() as u32).max(1);
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        for dy in 0..dst_h {
            let sy = ((u64::from(dy) * u64::from(height)) / u64::from(dst_h))
                .min(u64::from(height - 1)) as usize;
            for dx in 0..dst_w {
                let sx = ((u64::from(dx) * u64::from(width)) / u64::from(dst_w))
                    .min(u64::from(width - 1)) as usize;
                let src_idx = (sy * (width as usize) + sx) * 4;
                let dst_idx = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
                out[dst_idx..dst_idx + 4].copy_from_slice(&bgra[src_idx..src_idx + 4]);
            }
        }
        (dst_w, dst_h, out)
    }
}
