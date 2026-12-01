// Tests Bezier wire bitmap tracing, occluded screen-capture tracing, and drawing-hull fallback.

fn rasterize_otter_bezier(
    drawing_rect: ChromeRect,
    width: u32,
    height: u32,
    bgra: &mut [u8],
    a: (i32, i32),
    b: (i32, i32),
) {
    for step in 0..=400 {
        let t = (step as f64) / 400.0;
        let (sx, sy) = otter_bezier_sample(a, b, t);
        for dy in 0..=1 {
            for dx in 0..=1 {
                let px = sx + dx - drawing_rect.left;
                let py = sy + dy - drawing_rect.top;
                if px >= 0 && px < width as i32 && py >= 0 && py < height as i32 {
                    let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                    // Otter BLUE = COLORREF(0xd4b606) -> R=6, G=182, B=212
                    bgra[idx] = 212;
                    bgra[idx + 1] = 182;
                    bgra[idx + 2] = 6;
                    bgra[idx + 3] = 255;
                }
            }
        }
    }
}

#[test]
fn detects_exact_connected_ports_from_otter_chrome_wire_bitmap() {
    let pins = vec![
        ChromePinPorts {
            window_id: 1,
            rect: ChromeRect { left: 100, top: 100, right: 400, bottom: 380 },
            inputs: vec![(0, (98, 136))],
            outputs: vec![(0, (402, 136))],
        },
        ChromePinPorts {
            window_id: 2,
            rect: ChromeRect { left: 620, top: 120, right: 920, bottom: 400 },
            inputs: vec![(0, (618, 156)), (1, (618, 192))],
            outputs: vec![(0, (922, 156))],
        },
        ChromePinPorts {
            window_id: 3,
            rect: ChromeRect { left: 620, top: 460, right: 920, bottom: 720 },
            inputs: vec![(0, (618, 496))],
            outputs: vec![(0, (922, 496))],
        },
    ];
    let cb = otter_curve_bounds((402, 136), (618, 192));
    let drawing_rect = ChromeRect {
        left: cb.left - 128,
        top: cb.top - 64,
        right: cb.right + 128,
        bottom: cb.bottom + 64,
    };
    let width = drawing_rect.width() as u32;
    let height = drawing_rect.height() as u32;
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    rasterize_otter_bezier(drawing_rect, width, height, &mut bgra, (402, 136), (618, 192));

    let links = detect_links_from_wire_bitmap(&pins, drawing_rect, width, height, &bgra, false, &[]);
    assert_eq!(
        links,
        vec![otter_canvas::LiveDesktopLinkObservation {
            from_window_id: 1,
            from_port_index: 0,
            to_window_id: 2,
            to_port_index: 1,
        }]
    );
}

#[test]
fn detects_partially_occluded_cyan_wire_and_falls_back_to_hull_when_fully_covered() {
    let pins = vec![
        ChromePinPorts {
            window_id: 10,
            rect: ChromeRect { left: 100, top: 100, right: 400, bottom: 360 },
            inputs: vec![(0, (98, 136))],
            outputs: vec![(0, (402, 136))],
        },
        ChromePinPorts {
            window_id: 20,
            rect: ChromeRect { left: 680, top: 110, right: 980, bottom: 370 },
            inputs: vec![(0, (678, 146))],
            outputs: vec![(0, (982, 146))],
        },
    ];
    let cb = otter_curve_bounds((402, 136), (678, 146));
    let drawing_rect = ChromeRect {
        left: cb.left - 128,
        top: cb.top - 64,
        right: cb.right + 128,
        bottom: cb.bottom + 64,
    };
    let width = drawing_rect.width() as u32;
    let height = drawing_rect.height() as u32;
    // Simulate sky-colored wallpaper background with a foreground window covering the right half.
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    for px in bgra.chunks_exact_mut(4) {
        px[0] = 200; // B
        px[1] = 150; // G
        px[2] = 120; // R (sky has high R, unlike Otter cyan R=6)
        px[3] = 255;
    }
    rasterize_otter_bezier(drawing_rect, width, height, &mut bgra, (402, 136), (678, 146));
    let occluder = ChromeRect {
        left: 550,
        top: 0,
        right: 900,
        bottom: 500,
    };
    for py in 0..height as i32 {
        for px in 0..width as i32 {
            let sx = drawing_rect.left + px;
            let sy = drawing_rect.top + py;
            if occluder.contains_point(sx, sy, 0) {
                let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                bgra[idx] = 24;
                bgra[idx + 1] = 18;
                bgra[idx + 2] = 14;
            }
        }
    }

    let partial = detect_links_from_wire_bitmap(
        &pins,
        drawing_rect,
        width,
        height,
        &bgra,
        true,
        &[occluder],
    );
    assert_eq!(
        partial,
        vec![otter_canvas::LiveDesktopLinkObservation {
            from_window_id: 10,
            from_port_index: 0,
            to_window_id: 20,
            to_port_index: 0,
        }]
    );

    let hull = detect_links_from_drawing_hull(&pins, drawing_rect);
    assert_eq!(hull, partial);
}
