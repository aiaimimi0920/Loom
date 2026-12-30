// Preview pixel conversion, independent of GDI and the host desktop.
const MAX_ENCODED_DIMENSION: u32 = 1600;

pub(super) fn bounded_rgba(width: u32, height: u32, pixels: &[u8]) -> (u32, u32, Vec<u8>) {
    // The caller supplies a packed, top-down 32-bit DIB, bounded to 4096 per side.
    debug_assert_eq!(pixels.len(), width as usize * height as usize * 4);
    let max_side = width.max(height);
    if max_side <= MAX_ENCODED_DIMENSION {
        // Without resizing, the frame copy is already the final output buffer.
        let mut out = pixels.to_vec();
        let any_alpha = out.chunks_exact(4).any(|px| px[3] != 0);
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
            if !any_alpha {
                px[3] = 255;
            }
        }
        return (width, height, out);
    }

    // GDI may leave every alpha byte at zero. Inspect the original frame, since
    // the only nonzero byte could be on a row or column omitted by sampling.
    let fill = if pixels.chunks_exact(4).any(|px| px[3] != 0) {
        0
    } else {
        255
    };
    let scale = f64::from(MAX_ENCODED_DIMENSION) / f64::from(max_side);
    let dst_w = ((f64::from(width) * scale).round() as u32).max(1);
    let dst_h = ((f64::from(height) * scale).round() as u32).max(1);
    // Precompute floor(x * width / dst_w) once, not once per row. Convert
    // only the selected pixels while the DIB is borrowed; never clone the frame.
    let offsets: Vec<_> = (0..dst_w)
        .map(|x| (x * width / dst_w) as usize * 4)
        .collect();
    let stride = width as usize * 4;
    let mut out = vec![0; dst_w as usize * dst_h as usize * 4];
    for (y, row) in out.chunks_exact_mut(dst_w as usize * 4).enumerate() {
        let start = (y * height as usize / dst_h as usize) * stride;
        let source = &pixels[start..start + stride];
        for (dst, &x) in row.chunks_exact_mut(4).zip(&offsets) {
            let src = &source[x..x + 4];
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3] | fill]);
        }
    }
    (dst_w, dst_h, out)
}

// Keep the old convert-then-resize order as an independent byte-level oracle.
#[cfg(test)]
fn original_rgba(width: u32, height: u32, mut bgra: Vec<u8>) -> (u32, u32, Vec<u8>) {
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
        let sy = ((u64::from(dy) * u64::from(height)) / u64::from(dst_h)).min(u64::from(height - 1))
            as usize;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(width: u32, height: u32, alpha: bool) -> Vec<u8> {
        let mut pixels = vec![0; (width * height * 4) as usize];
        for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let x = i % width as usize;
            let y = i / width as usize;
            pixel.copy_from_slice(&[
                x as u8,
                y as u8,
                (x ^ y) as u8,
                if alpha { (i % 251) as u8 } else { 0 },
            ]);
        }
        pixels
    }

    #[test]
    fn swaps_bgra_and_only_fills_alpha_if_the_whole_frame_has_none() {
        assert_eq!(
            bounded_rgba(1, 1, &[1, 2, 3, 0]),
            (1, 1, vec![3, 2, 1, 255])
        );
        assert_eq!(
            bounded_rgba(2, 1, &[1, 2, 3, 0, 4, 5, 6, 42]).2,
            [3, 2, 1, 0, 6, 5, 4, 42]
        );
        // The only nonzero alpha is outside the nearest-neighbor sample grid.
        let mut line = vec![0; 3200 * 4];
        line[7] = 9;
        assert_eq!(bounded_rgba(3200, 1, &line), (1600, 1, vec![0; 1600 * 4]));
    }

    #[test]
    fn conversion_preserves_sample_grid_and_rounding() {
        for (w, h) in [
            (3, 7),
            (1600, 31),
            (21, 1601),
            (4096, 1),
            (1, 4096),
            (2351, 673),
            (170, 2880),
        ] {
            for alpha in [true, false] {
                let pixels = fixture(w, h, alpha);
                let (width, height, rgba) = bounded_rgba(w, h, &pixels);
                let (old_w, old_h, old) = original_rgba(w, h, pixels);
                assert_eq!((width, height), (old_w, old_h));
                assert!(rgba == old, "pixel mismatch at {w}x{h}, alpha={alpha}");
            }
        }
    }

    #[test]
    #[ignore = "manual CPU benchmark; synthetic DIB bytes, no native capture or PNG encoding"]
    fn preview_conversion_cost() {
        for (w, h) in [(1280, 720), (1920, 1080), (3840, 2160)] {
            for alpha in [false, true] {
                let pixels = fixture(w, h, alpha);
                let mut samples = Vec::with_capacity(21);
                for iteration in 0..24 {
                    let start = std::time::Instant::now();
                    let output =
                        std::hint::black_box(bounded_rgba(w, h, std::hint::black_box(&pixels)));
                    let elapsed = start.elapsed();
                    assert_eq!(output.2.len(), (output.0 * output.1 * 4) as usize);
                    if iteration >= 3 {
                        samples.push(elapsed);
                    }
                }
                samples.sort_unstable();
                eprintln!(
                    "{w}x{h} alpha={alpha}: median={:?} p95={:?}",
                    samples[10], samples[19]
                );
            }
        }
    }
}
