// Win32 capture and port-strip matching for live Otter `Otter.Native.WorkspaceChrome` windows.

#[cfg(all(not(test), target_os = "windows"))]
mod win32_otter_chrome_links {
    use super::win32_otter_live_capture::{
        is_dwm_cloaked, window_dpi, BitBlt, BitmapInfo, BitmapInfoHeader, CreateCompatibleDC,
        CreateDIBSection, DibBitmap, EnumState, GetDC, GetWindow, GetWindowDisplayAffinity,
        GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, Hwnd, IsIconic,
        IsWindowVisible, MemDc, PrintWindow, ScreenDc, SelectObject, BI_RGB, DIB_RGB_COLORS,
        GWL_EXSTYLE, GW_HWNDPREV, PW_RENDERFULLCONTENT, SRCCOPY, WS_EX_TRANSPARENT,
    };
    use super::*;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::RECT;

    const MAX_WIRE_DIM: u32 = 8192;
    const MAX_WIRE_PIXELS: usize = 16_777_216;

    fn to_chrome_rect(r: RECT) -> ChromeRect {
        ChromeRect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }

    unsafe fn collect_non_otter_occluders(target: Hwnd, target_rect: RECT) -> Vec<RECT> {
        let mut target_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(target, &mut target_pid);
        let mut cur = GetWindow(target, GW_HWNDPREV);
        let mut out = Vec::new();
        let mut steps = 0usize;
        while !cur.is_null() && steps < 512 && out.len() < 64 {
            steps += 1;
            if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 && !is_dwm_cloaked(cur) {
                let ex_style = GetWindowLongPtrW(cur, GWL_EXSTYLE);
                let click_through = (ex_style & WS_EX_TRANSPARENT) != 0;
                let mut affinity: u32 = 0;
                let excluded = GetWindowDisplayAffinity(cur, &mut affinity) != 0 && affinity != 0;
                let mut cur_pid: u32 = 0;
                let _ = GetWindowThreadProcessId(cur, &mut cur_pid);
                if !click_through && !excluded && cur_pid != target_pid {
                    let mut r: RECT = zeroed();
                    if GetWindowRect(cur, &mut r) != 0
                        && r.right > r.left
                        && r.bottom > r.top
                        && r.left < target_rect.right
                        && target_rect.left < r.right
                        && r.top < target_rect.bottom
                        && target_rect.top < r.bottom
                    {
                        out.push(r);
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDPREV);
        }
        out
    }

    unsafe fn capture_chrome_drawing_bgra(
        hwnd: Hwnd,
        rect: RECT,
    ) -> Option<(u32, u32, Vec<u8>, bool)> {
        let width = u32::try_from(rect.right.saturating_sub(rect.left)).ok()?;
        let height = u32::try_from(rect.bottom.saturating_sub(rect.top)).ok()?;
        if width <= 4
            || height <= 4
            || width > MAX_WIRE_DIM
            || height > MAX_WIRE_DIM
            || (width as usize).saturating_mul(height as usize) > MAX_WIRE_PIXELS
        {
            return None;
        }
        let mut affinity: u32 = 0;
        if GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity != 0 {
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

        let pw_ok = PrintWindow(hwnd, mem_dc.0, PW_RENDERFULLCONTENT) != 0 && {
            let raw = std::slice::from_raw_parts(bits as *const u8, byte_len);
            raw.chunks_exact(4)
                .any(|px| is_otter_wire_bgra_on_black(px[0], px[1], px[2]))
        };
        if pw_ok {
            let buf = std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec();
            let _ = SelectObject(mem_dc.0, prev);
            return Some((width, height, buf, false));
        }

        std::ptr::write_bytes(bits as *mut u8, 0, byte_len);
        let blt_ok = BitBlt(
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
                raw.chunks_exact(4)
                    .any(|px| is_otter_cyan_bgra_on_screen(px[0], px[1], px[2]))
            };
        let out = blt_ok.then(|| std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec());
        let _ = SelectObject(mem_dc.0, prev);
        out.map(|buf| (width, height, buf, true))
    }

    fn resolve_pin_side_ports(
        pin_rect: ChromeRect,
        dpi: u32,
        strips: &[ChromeRect],
        is_input: bool,
    ) -> (Vec<(usize, (i32, i32))>, bool) {
        let safe_dpi = dpi.clamp(96, 768) as i32;
        let border = (2 * safe_dpi + 48) / 96;
        let normal_diam = (28 * safe_dpi + 48) / 96;
        let compact_diam = ((8 * safe_dpi + 48) / 96).max(4);
        let expected_edge_x = if is_input {
            pin_rect.left - border
        } else {
            pin_rect.right + border
        };

        let matched_strip = strips
            .iter()
            .filter(|strip| {
                strip.bottom >= pin_rect.top - normal_diam
                    && strip.top <= pin_rect.bottom + normal_diam
                    && if is_input {
                        (strip.right - (expected_edge_x + normal_diam / 2)).abs()
                            <= normal_diam + 6
                    } else {
                        (strip.left - (expected_edge_x - normal_diam / 2)).abs()
                            <= normal_diam + 6
                    }
            })
            .min_by_key(|strip| {
                let edge_delta = if is_input {
                    (strip.right - (expected_edge_x + normal_diam / 2)).abs()
                } else {
                    (strip.left - (expected_edge_x - normal_diam / 2)).abs()
                };
                edge_delta + (strip.top - pin_rect.top).abs() / 8
            });

        if let Some(strip) = matched_strip {
            let diam = if strip.height() < normal_diam - 4 {
                compact_diam
            } else {
                normal_diam
            };
            let conn_x = if is_input {
                strip.left + strip.width().min(diam) / 2
            } else {
                strip.right - strip.width().min(diam) / 2
            };
            let mut ports = Vec::new();
            for idx in 0..16usize {
                let row_y = pin_rect.top + ((36 + 36 * (idx as i32)) * safe_dpi) / 96;
                if row_y >= strip.top + 2 && row_y <= strip.bottom - 2 {
                    ports.push((idx, (conn_x, row_y)));
                }
            }
            if ports.is_empty() {
                ports.push((0, (conn_x, (strip.top + strip.bottom) / 2)));
            }
            return (ports, true);
        }

        let default_y = if pin_rect.height() <= (80 * safe_dpi) / 96 {
            (pin_rect.top + pin_rect.bottom) / 2
        } else {
            pin_rect.top + (36 * safe_dpi) / 96
        };
        (vec![(0, (expected_edge_x, default_y))], false)
    }

    pub(super) struct LiveChromeAnalysis {
        pub link_layer_active: Option<bool>,
        pub live_links: Vec<otter_canvas::LiveDesktopLinkObservation>,
        pub port_counts: HashMap<u64, (Option<usize>, Option<usize>)>,
    }

    pub(super) fn analyze(state: &EnumState) -> LiveChromeAnalysis {
        let strips: Vec<ChromeRect> = state.port_strips.iter().copied().map(to_chrome_rect).collect();
        let any_strips = !strips.is_empty();
        let mut pins = Vec::with_capacity(state.visible.len());
        let mut port_counts = HashMap::with_capacity(state.visible.len());

        for raw in &state.visible {
            let window_id = raw.hwnd as usize as u64;
            let pin_rect = to_chrome_rect(raw.rect);
            let dpi = unsafe { window_dpi(raw.hwnd) };
            let (inputs, has_in) = resolve_pin_side_ports(pin_rect, dpi, &strips, true);
            let (outputs, has_out) = resolve_pin_side_ports(pin_rect, dpi, &strips, false);
            if any_strips {
                let in_count = if has_in { Some(inputs.len()) } else { Some(0) };
                let out_count = if has_out { Some(outputs.len()) } else { Some(0) };
                port_counts.insert(window_id, (in_count, out_count));
            }
            pins.push(ChromePinPorts {
                window_id,
                rect: pin_rect,
                inputs,
                outputs,
            });
        }

        let Some((drawing_hwnd, raw_drawing_rect)) = state.link_drawing_window else {
            return LiveChromeAnalysis {
                link_layer_active: state.saw_chrome_layer.then_some(false),
                live_links: Vec::new(),
                port_counts,
            };
        };

        let drawing_rect = to_chrome_rect(raw_drawing_rect);
        let mut live_links = Vec::new();
        if let Some((w, h, bgra, from_screen)) =
            unsafe { capture_chrome_drawing_bgra(drawing_hwnd, raw_drawing_rect) }
        {
            let mut occluders: Vec<ChromeRect> = if from_screen {
                unsafe { collect_non_otter_occluders(drawing_hwnd, raw_drawing_rect) }
                    .into_iter()
                    .map(to_chrome_rect)
                    .collect()
            } else {
                Vec::new()
            };
            if from_screen {
                for pin in &pins {
                    occluders.push(pin.rect);
                }
            }
            live_links = detect_links_from_wire_bitmap(
                &pins,
                drawing_rect,
                w,
                h,
                &bgra,
                from_screen,
                &occluders,
            );
        }
        if live_links.is_empty() {
            live_links = detect_links_from_drawing_hull(&pins, drawing_rect);
        }

        LiveChromeAnalysis {
            link_layer_active: Some(true),
            live_links,
            port_counts,
        }
    }
}
