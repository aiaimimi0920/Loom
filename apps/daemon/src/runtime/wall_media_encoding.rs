// At most two scaled PNG encodes run concurrently. Admission never waits behind another terminal.
use loom_protocol::wall::media::{
    WallMediaCodec, WallMediaFrame, WallMediaMetadata, WALL_MEDIA_PROTOCOL_VERSION,
};
static WALL_IMAGE_ENCODERS: AtomicUsize = AtomicUsize::new(0);
struct WallImageEncodePermit;
impl Drop for WallImageEncodePermit {
    fn drop(&mut self) {
        WALL_IMAGE_ENCODERS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy)]
struct WallMediaProfile {
    codec: WallMediaCodec,
    width: u32,
    height: u32,
    fps: u64,
}
impl WallMediaProfile {
    fn read(request: &ParsedHttpRequest) -> std::result::Result<Self, LiveRuntimeError> {
        let codec = match request.query_parameter("format").as_deref() {
            Some("raw_bgra") => WallMediaCodec::RawBgra,
            Some("png") => WallMediaCodec::Png,
            _ => {
                return Err(LiveRuntimeError::new(
                    400,
                    "wall_media_format_invalid",
                    "format must be raw_bgra or png",
                ))
            }
        };
        let integer = |name| {
            parse_live_query_u64(request, name).map_err(|_| {
                LiveRuntimeError::new(
                    400,
                    "wall_media_profile_invalid",
                    "media limits must be unsigned integers",
                )
            })
        };
        if codec == WallMediaCodec::RawBgra
            && (request.query_parameter("maxWidth").is_some()
                || request.query_parameter("maxHeight").is_some())
        {
            return Err(LiveRuntimeError::new(
                400,
                "wall_media_profile_invalid",
                "raw BGRA does not support scaling parameters",
            ));
        }
        let width = integer("maxWidth")?.unwrap_or(640);
        let height = integer("maxHeight")?.unwrap_or(360);
        let fps = integer("maxFps")?.unwrap_or(if codec == WallMediaCodec::Png { 10 } else { 30 });
        if width == 0
            || height == 0
            || width > 1280
            || height > 720
            || fps == 0
            || fps > if codec == WallMediaCodec::Png { 10 } else { 60 }
        {
            return Err(LiveRuntimeError::new(
                400,
                "wall_media_profile_invalid",
                "media profile exceeds its size or frame-rate bounds",
            ));
        }
        Ok(Self {
            codec,
            width: width as u32,
            height: height as u32,
            fps,
        })
    }
    fn admitted(self, endpoint: &loom_protocol::wall::TileEndpoint) -> bool {
        use loom_protocol::wall::TileRenderMode;
        endpoint.render_modes.contains(&match self.codec {
            WallMediaCodec::RawBgra => TileRenderMode::RawBgra,
            WallMediaCodec::Png => TileRenderMode::Image,
        })
    }
}

enum WallPixels {
    Raw(Arc<Vec<u8>>),
    Png(Arc<WallPngImage>),
}

impl WallPixels {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Raw(wire) => &wire[loom_protocol::LIVE_BINARY_HEADER_LEN..],
            Self::Png(image) => &image.bytes,
        }
    }
}

// Keep the frame or PNG reservation alive only until this viewer finishes writing.
struct WallTransmission {
    header: [u8; loom_protocol::wall::media::WALL_MEDIA_HEADER_LEN],
    pixels: WallPixels,
}

fn prepare_wall_media_frame(
    frame: &StoredLiveFrame,
    walls: &SharedWallStore,
    profile: WallMediaProfile,
) -> std::result::Result<Option<WallTransmission>, &'static str> {
    let Some(representation) = frame.representation(LiveMediaProfile::Legacy)? else {
        return Ok(None);
    };
    let bytes = representation.as_slice();
    if bytes.len() < 64 || bytes.get(56..58) != Some(&[1, 1]) {
        return Err("wall_source_codec_unsupported");
    }
    let u32_at =
        |at| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("admitted NLLV header"));
    let u64_at =
        |at| u64::from_be_bytes(bytes[at..at + 8].try_into().expect("admitted NLLV header"));
    let mut metadata = WallMediaMetadata {
        epoch: frame.epoch,
        frame_id: frame.frame_id,
        capture_timestamp_ms: u64_at(24),
        encode_timestamp_ms: u64_at(32),
        received_timestamp_ms: walls
            .media_timestamp(frame.received_at)
            .map_err(|_| "wall_clock_unavailable")?,
        sent_timestamp_ms: 0,
        width: u32_at(40),
        height: u32_at(44),
        dropped_frames: u32_at(48),
        codec: profile.codec,
    };
    let pixels = if profile.codec == WallMediaCodec::Png {
        let Some(image) = frame.wall_png_image(bytes, metadata.width, metadata.height, profile)?
        else {
            return Ok(None);
        };
        metadata.width = image.width;
        metadata.height = image.height;
        WallPixels::Png(image)
    } else {
        WallPixels::Raw(representation)
    };
    metadata.sent_timestamp_ms = walls
        .media_timestamp(Instant::now())
        .map_err(|_| "wall_clock_unavailable")?;
    let header = WallMediaFrame {
        metadata,
        payload: pixels.bytes(),
    }
    .encode_header()
    .map_err(|_| "wall_media_frame_limit")?;
    Ok(Some(WallTransmission { header, pixels }))
}

#[cfg(test)]
fn encode_wall_media_frame(
    frame: &StoredLiveFrame,
    walls: &SharedWallStore,
    profile: WallMediaProfile,
) -> std::result::Result<Option<Vec<u8>>, &'static str> {
    Ok(prepare_wall_media_frame(frame, walls, profile)?
        .map(|wire| [wire.header.as_slice(), wire.pixels.bytes()].concat()))
}

// Plan before looking up the cache. Distinct viewer limits can resolve to
// identical pixels, and a cache hit must never mask a malformed source.
struct WallScale<'a> {
    source: &'a [u8],
    width: usize,
    height: usize,
    output: (u32, u32),
}

fn plan_wall_bgra(
    bytes: &[u8],
    width: u32,
    height: u32,
    max_width: u32,
    max_height: u32,
) -> std::result::Result<WallScale<'_>, &'static str> {
    if width == 0
        || height == 0
        || width > 16_384
        || height > 16_384
        || u64::from(width) * u64::from(height) * 4 != bytes.len() as u64
        || max_width == 0
        || max_height == 0
        || max_width > 1280
        || max_height > 720
    {
        return Err("wall_source_dimensions_invalid");
    }
    let scale = (max_width as f64 / width as f64)
        .min(max_height as f64 / height as f64)
        .min(1.0);
    let w = ((width as f64 * scale).floor() as u32).max(1);
    let h = ((height as f64 * scale).floor() as u32).max(1);
    Ok(WallScale {
        source: bytes,
        width: width as usize,
        height: height as usize,
        output: (w, h),
    })
}

impl WallScale<'_> {
    fn rgb(&self) -> Vec<u8> {
        let (w, h) = (self.output.0 as usize, self.output.1 as usize);
        // The checked 1280x720 limit bounds this map. Divide once per column
        // and row instead of once per pixel, retaining floor sampling.
        let columns: Vec<_> = (0..w).map(|x| (x * self.width / w) * 4).collect();
        let mut rgb = vec![0; w * h * 3];
        for (y, row) in rgb.chunks_exact_mut(w * 3).enumerate() {
            let start = (y * self.height / h) * self.width * 4;
            let source = &self.source[start..start + self.width * 4];
            for (out, &x) in row.chunks_exact_mut(3).zip(&columns) {
                out.copy_from_slice(&[source[x + 2], source[x + 1], source[x]]);
            }
        }
        rgb
    }
}

#[cfg(test)]
fn scale_wall_bgra(
    bytes: &[u8],
    width: u32,
    height: u32,
    max_width: u32,
    max_height: u32,
) -> std::result::Result<(u32, u32, Vec<u8>), &'static str> {
    let plan = plan_wall_bgra(bytes, width, height, max_width, max_height)?;
    Ok((plan.output.0, plan.output.1, plan.rgb()))
}

#[cfg(test)]
mod wall_media_encoding_tests {
    use super::*;

    #[test]
    fn wall_png_sampling_matches_integer_floor_on_both_axes() {
        for (width, height, max_w, max_h) in [
            (17, 11, 7, 5),
            (1, 19, 2, 5),
            (19, 1, 6, 1),
            (11, 7, 11, 7),
            (1281, 721, 1280, 720),
        ] {
            let bytes: Vec<_> = (0..width * height * 4).map(|i| (i % 251) as u8).collect();
            let (w, h, rgb) = scale_wall_bgra(&bytes, width, height, max_w, max_h).unwrap();
            let mut expected = Vec::with_capacity(rgb.len());
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * height / h * width + x * width / w) * 4) as usize;
                    expected.extend([bytes[i + 2], bytes[i + 1], bytes[i]]);
                }
            }
            assert_eq!(rgb, expected, "source={width}x{height}");
        }
    }

    #[test]
    fn image_profile_preserves_channel_order_and_aspect_and_enforces_dimension_limits() {
        let bytes = [0, 0, 255, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 255];
        let (w, h, rgb) = scale_wall_bgra(&bytes, 4, 1, 2, 2).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgb, vec![255, 0, 0, 0, 255, 0]);
        assert!(scale_wall_bgra(&bytes, 4, 1, 0, 1).is_err());
        assert!(scale_wall_bgra(&bytes, 5, 1, 2, 2).is_err());
        assert_eq!(scale_wall_bgra(&bytes, 4, 1, 1280, 720).unwrap().0, 4);
        for (max_width, max_height) in [(1281, 720), (1280, 721)] {
            assert_eq!(
                scale_wall_bgra(&bytes, 4, 1, max_width, max_height),
                Err("wall_source_dimensions_invalid")
            );
        }
    }
}
