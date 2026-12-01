// Pure Bezier curve scoring and drawing-hull link reconstruction for Otter WorkspaceChrome layers.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChromeRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl ChromeRect {
    fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    fn contains_point(self, x: i32, y: i32, pad: i32) -> bool {
        x >= self.left.saturating_sub(pad)
            && x <= self.right.saturating_add(pad)
            && y >= self.top.saturating_sub(pad)
            && y <= self.bottom.saturating_add(pad)
    }
}

#[derive(Clone, Debug)]
struct ChromePinPorts {
    window_id: u64,
    rect: ChromeRect,
    inputs: Vec<(usize, (i32, i32))>,
    outputs: Vec<(usize, (i32, i32))>,
}

fn otter_curve_bounds(a: (i32, i32), b: (i32, i32)) -> ChromeRect {
    let shift = ((i64::from(b.0) - i64::from(a.0)).abs() / 2).clamp(40, 160) as i32;
    ChromeRect {
        left: a.0.min(b.0.saturating_sub(shift)).saturating_sub(2),
        top: a.1.min(b.1).saturating_sub(2),
        right: a.0.saturating_add(shift).max(b.0).saturating_add(3),
        bottom: a.1.max(b.1).saturating_add(3),
    }
}

fn otter_bezier_sample(a: (i32, i32), b: (i32, i32), t: f64) -> (i32, i32) {
    let shift = ((i64::from(b.0) - i64::from(a.0)).abs() / 2).clamp(40, 160) as f64;
    let (p0x, p0y) = (f64::from(a.0), f64::from(a.1));
    let (p1x, p1y) = (p0x + shift, p0y);
    let (p2x, p2y) = (f64::from(b.0) - shift, f64::from(b.1));
    let (p3x, p3y) = (f64::from(b.0), f64::from(b.1));
    let u = 1.0 - t;
    let x = u * u * u * p0x + 3.0 * u * u * t * p1x + 3.0 * u * t * t * p2x + t * t * t * p3x;
    let y = u * u * u * p0y + 3.0 * u * u * t * p1y + 3.0 * u * t * t * p2y + t * t * t * p3y;
    (x.round() as i32, y.round() as i32)
}

fn is_otter_wire_bgra_on_black(b: u8, g: u8, r: u8) -> bool {
    let is_cyan = b >= 165 && g >= 140 && r <= 65;
    let is_light_dash = r >= 195 && g >= 195 && b >= 190;
    let is_lime = g >= 205 && r >= 165 && b <= 100;
    is_cyan || is_light_dash || is_lime
}

fn is_otter_cyan_bgra_on_screen(b: u8, g: u8, r: u8) -> bool {
    b >= 180
        && g >= 150
        && r <= 42
        && b.saturating_sub(r) >= 145
        && g.saturating_sub(r) >= 115
}

#[allow(clippy::too_many_arguments)]
fn detect_links_from_wire_bitmap(
    pins: &[ChromePinPorts],
    drawing_rect: ChromeRect,
    width: u32,
    height: u32,
    bgra: &[u8],
    from_screen_bitblt: bool,
    occluders: &[ChromeRect],
) -> Vec<otter_canvas::LiveDesktopLinkObservation> {
    if width == 0 || height == 0 || bgra.len() < (width as usize) * (height as usize) * 4 {
        return Vec::new();
    }
    let has_wire_near = |sx: i32, sy: i32| -> bool {
        let (lx, ly) = (sx - drawing_rect.left, sy - drawing_rect.top);
        for dy in -2..=2 {
            let py = ly + dy;
            if py < 0 || py >= height as i32 {
                continue;
            }
            for dx in -2..=2 {
                let px = lx + dx;
                if px < 0 || px >= width as i32 {
                    continue;
                }
                let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                let (b, g, r) = (bgra[idx], bgra[idx + 1], bgra[idx + 2]);
                let ok = if from_screen_bitblt {
                    is_otter_cyan_bgra_on_screen(b, g, r)
                } else {
                    is_otter_wire_bgra_on_black(b, g, r)
                };
                if ok {
                    return true;
                }
            }
        }
        false
    };

    let mut best_by_target: HashMap<(u64, usize), (f64, f64, u64, usize)> = HashMap::new();
    const SAMPLES: usize = 28;

    for src in pins {
        for &(out_idx, a) in &src.outputs {
            if !drawing_rect.contains_point(a.0, a.1, 8) {
                continue;
            }
            for dst in pins {
                if src.window_id == dst.window_id {
                    continue;
                }
                for &(in_idx, b) in &dst.inputs {
                    if !drawing_rect.contains_point(b.0, b.1, 8) {
                        continue;
                    }
                    let cb = otter_curve_bounds(a, b);
                    if cb.left < drawing_rect.left - 8
                        || cb.right > drawing_rect.right + 8
                        || cb.top < drawing_rect.top - 8
                        || cb.bottom > drawing_rect.bottom + 8
                    {
                        continue;
                    }
                    let (mut valid, mut hits) = (0usize, 0usize);
                    let (mut head_valid, mut head_hits) = (0usize, 0usize);
                    let (mut tail_valid, mut tail_hits) = (0usize, 0usize);

                    for step in 0..SAMPLES {
                        let t = 0.06 + 0.88 * (step as f64) / ((SAMPLES - 1) as f64);
                        let (sx, sy) = otter_bezier_sample(a, b, t);
                        if from_screen_bitblt
                            && occluders.iter().any(|occ| occ.contains_point(sx, sy, 0))
                        {
                            continue;
                        }
                        valid += 1;
                        if step < 7 {
                            head_valid += 1;
                        } else if step >= SAMPLES - 7 {
                            tail_valid += 1;
                        }
                        if has_wire_near(sx, sy) {
                            hits += 1;
                            if step < 7 {
                                head_hits += 1;
                            } else if step >= SAMPLES - 7 {
                                tail_hits += 1;
                            }
                        }
                    }

                    let passed = if from_screen_bitblt {
                        valid >= 6 && (hits as f64) / (valid as f64) >= 0.60
                    } else {
                        valid >= 20
                            && hits >= 16
                            && (head_valid == 0 || head_hits >= 2)
                            && (tail_valid == 0 || tail_hits >= 2)
                    };
                    if !passed {
                        continue;
                    }
                    let ratio = (hits as f64) / (valid as f64);
                    let dist = f64::from(b.0 - a.0).hypot(f64::from(b.1 - a.1));
                    let key = (dst.window_id, in_idx);
                    let replace = match best_by_target.get(&key) {
                        None => true,
                        Some(&(best_r, best_d, _, _)) => {
                            ratio > best_r + 0.04 || ((ratio - best_r).abs() <= 0.04 && dist < best_d)
                        }
                    };
                    if replace {
                        best_by_target.insert(key, (ratio, dist, src.window_id, out_idx));
                    }
                }
            }
        }
    }

    let mut links: Vec<otter_canvas::LiveDesktopLinkObservation> = best_by_target
        .into_iter()
        .map(|((to_window_id, to_port_index), (_, _, from_window_id, from_port_index))| {
            otter_canvas::LiveDesktopLinkObservation {
                from_window_id,
                from_port_index,
                to_window_id,
                to_port_index,
            }
        })
        .collect();
    links.sort_by_key(|item| {
        (
            item.from_window_id,
            item.from_port_index,
            item.to_window_id,
            item.to_port_index,
        )
    });
    links
}

fn detect_links_from_drawing_hull(
    pins: &[ChromePinPorts],
    drawing_rect: ChromeRect,
) -> Vec<otter_canvas::LiveDesktopLinkObservation> {
    if drawing_rect.width() <= 4 || drawing_rect.height() <= 4 || pins.len() < 2 {
        return Vec::new();
    }
    let mut active_pins: Vec<&ChromePinPorts> = pins
        .iter()
        .filter(|pin| {
            pin.outputs
                .iter()
                .any(|&(_, p)| drawing_rect.contains_point(p.0, p.1, 8))
                || pin
                    .inputs
                    .iter()
                    .any(|&(_, p)| drawing_rect.contains_point(p.0, p.1, 8))
        })
        .collect();
    if active_pins.len() < 2 {
        return Vec::new();
    }
    active_pins.sort_by_key(|pin| (pin.rect.left, pin.rect.top));

    let mut links = Vec::new();
    for pair in active_pins.windows(2) {
        let (src, dst) = (pair[0], pair[1]);
        let Some(&(out_idx, a)) = src.outputs.first() else {
            continue;
        };
        let Some(&(in_idx, b)) = dst.inputs.first() else {
            continue;
        };
        let cb = otter_curve_bounds(a, b);
        if cb.left >= drawing_rect.left - 8
            && cb.right <= drawing_rect.right + 8
            && cb.top >= drawing_rect.top - 8
            && cb.bottom <= drawing_rect.bottom + 8
        {
            links.push(otter_canvas::LiveDesktopLinkObservation {
                from_window_id: src.window_id,
                from_port_index: out_idx,
                to_window_id: dst.window_id,
                to_port_index: in_idx,
            });
        }
    }
    links
}
