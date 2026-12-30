// Win32 capture and port-strip matching for live Otter `Otter.Native.WorkspaceChrome` windows.

#[cfg(all(not(test), target_os = "windows"))]
mod win32_otter_chrome_links {
    use super::win32_otter_live_capture::{
        is_dwm_cloaked, window_dpi, EnumState, GetWindow, GetWindowDisplayAffinity,
        GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, Hwnd, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, GW_HWNDPREV, WS_EX_TRANSPARENT,
    };
    use super::win32_otter_live_dib::DibCapture;
    use super::*;
    use std::mem::zeroed;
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

    // Consume the borrowed pixels synchronously, before the owning DC is released.
    fn with_chrome_drawing_bgra<T>(
        hwnd: Hwnd,
        rect: RECT,
        inspect: impl FnOnce(u32, u32, &[u8], bool) -> T,
    ) -> Option<T> {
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
        if unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) } != 0 && affinity != 0 {
            return None;
        }
        let mut dib = DibCapture::new(width, height)?;
        if dib.print_window(hwnd) {
            if let Some(pixels) = dib.pixels().filter(|pixels| {
                pixels
                    .chunks_exact(4)
                    .any(|px| is_otter_wire_bgra_on_black(px[0], px[1], px[2]))
            }) {
                return Some(inspect(width, height, pixels, false));
            }
        }
        if !dib.copy_screen(rect.left, rect.top) {
            return None;
        }
        let pixels = dib.pixels().filter(|pixels| {
            pixels
                .chunks_exact(4)
                .any(|px| is_otter_cyan_bgra_on_screen(px[0], px[1], px[2]))
        })?;
        Some(inspect(width, height, pixels, true))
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
                        (strip.right - (expected_edge_x + normal_diam / 2)).abs() <= normal_diam + 6
                    } else {
                        (strip.left - (expected_edge_x - normal_diam / 2)).abs() <= normal_diam + 6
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
        let strips: Vec<ChromeRect> = state
            .port_strips
            .iter()
            .copied()
            .map(to_chrome_rect)
            .collect();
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
                let out_count = if has_out {
                    Some(outputs.len())
                } else {
                    Some(0)
                };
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
        let live_links = resolve_chrome_links(&pins, drawing_rect, || {
            with_chrome_drawing_bgra(drawing_hwnd, raw_drawing_rect, |w, h, bgra, from_screen| {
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
                detect_links_from_wire_bitmap(
                    &pins,
                    drawing_rect,
                    w,
                    h,
                    bgra,
                    from_screen,
                    &occluders,
                )
            })
        });

        LiveChromeAnalysis {
            link_layer_active: Some(true),
            live_links,
            port_counts,
        }
    }
}

#[cfg(any(test, target_os = "windows"))]
fn resolve_chrome_links(
    pins: &[ChromePinPorts],
    drawing_rect: ChromeRect,
    trace: impl FnOnce() -> Option<Vec<otter_canvas::LiveDesktopLinkObservation>>,
) -> Vec<otter_canvas::LiveDesktopLinkObservation> {
    // Both bitmap tracing and the hull fallback require ports on two distinct
    // pins inside the same padded drawing rectangle. Avoid GDI entirely otherwise.
    let mut candidates = pins.iter().filter(|pin| {
        pin.inputs
            .iter()
            .chain(&pin.outputs)
            .any(|&(_, (x, y))| drawing_rect.contains_point(x, y, 8))
    });
    if candidates.nth(1).is_none() {
        return Vec::new();
    }
    trace()
        .filter(|links| !links.is_empty())
        .unwrap_or_else(|| detect_links_from_drawing_hull(pins, drawing_rect))
}

#[test]
fn chrome_trace_skips_unconnectable_pins_and_preserves_hull_fallback() {
    let rect = ChromeRect {
        left: 0,
        top: 0,
        right: 400,
        bottom: 100,
    };
    let mut pins = [1, 2].map(|window_id| ChromePinPorts {
        window_id,
        rect,
        inputs: Vec::new(),
        outputs: Vec::new(),
    });
    pins[0].outputs = vec![(1, (50, 40)), (2, (60, 40))];
    pins[1].inputs = vec![(0, (409, 60))];
    assert!(resolve_chrome_links(&pins, rect, || panic!("unexpected capture")).is_empty());
    pins[1].inputs = vec![(0, (350, 60))];
    let fallback = detect_links_from_drawing_hull(&pins, rect);
    assert_eq!(fallback.len(), 1);
    assert_eq!(resolve_chrome_links(&pins, rect, || None), fallback);
    assert_eq!(
        resolve_chrome_links(&pins, rect, || Some(Vec::new())),
        fallback
    );
    let mut traced = fallback;
    traced[0].from_port_index = 2;
    assert_eq!(
        resolve_chrome_links(&pins, rect, || Some(traced.clone())),
        traced
    );
}
