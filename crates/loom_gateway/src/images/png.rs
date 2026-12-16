//! Raster trust boundary in both directions. Never forward the source container,
//! even when every pixel is opaque: it can carry previews and private metadata.

use std::io::{Cursor, Write};

use image::codecs::png::{PngDecoder, PngEncoder};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
};
use sha2::{Digest, Sha256};

use super::{MAX_PNG_BYTES, MIB};

const EDGE: u32 = 4096;
const MAX_DECODED_BYTES: usize = 256 * MIB;
const IEND: &[u8] = b"\0\0\0\0IEND\xaeB\x60\x82";

type Check<T> = Result<T, &'static str>;

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(EDGE);
    limits.max_image_height = Some(EDGE);
    limits.max_alloc = Some(64 * MIB as u64);
    limits
}

pub(super) struct Raster {
    pub png: Vec<u8>,
    pub dimensions: (u32, u32),
    pub digest: [u8; 32],
    pub has_clear: bool,
    pub opaque: bool,
}

/// One budget per direction. Charge original and normalized byte counts
/// separately, plus the total RGBA work, before decoding the next surface.
pub(super) struct Budget {
    raw: usize,
    encoded: usize,
    rgba: usize,
}

impl Budget {
    pub fn new(limit: usize) -> Self {
        Self {
            raw: limit,
            encoded: limit,
            rgba: MAX_DECODED_BYTES,
        }
    }

    pub fn normalize(&mut self, data: &[u8], mask: bool) -> Check<Raster> {
        if data.len() > self.raw.min(MAX_PNG_BYTES) || !data.ends_with(IEND) {
            return Err("PNG size or trailer is invalid");
        }
        self.raw -= data.len();
        let decoder = PngDecoder::with_limits(Cursor::new(data), limits())
            .map_err(|_| "invalid or oversized PNG")?;
        if decoder.is_apng().map_err(|_| "invalid PNG animation")?
            || decoder.color_type().bytes_per_pixel() > decoder.color_type().channel_count()
        {
            return Err("expected a static PNG with at most eight bits per channel");
        }
        self.normalize_pixels(decoder, mask)
    }

    pub fn normalize_output(&mut self, data: &[u8], mime_type: Option<&str>) -> Check<Raster> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") || mime_type == Some("image/png") {
            return self.normalize(data, false);
        }
        if data.len() > self.raw.min(MAX_PNG_BYTES) {
            return Err("image size exceeds the decoding budget");
        }
        self.raw -= data.len();
        let format = match image::guess_format(data) {
            Ok(ImageFormat::Jpeg) => ImageFormat::Jpeg,
            Ok(ImageFormat::WebP) => {
                // In extended WebP the VP8X flags byte advertises animation (bit 1).
                if data.get(12..16) == Some(b"VP8X") && data.get(20).is_some_and(|b| b & 2 != 0) {
                    return Err("animated WebP is not supported");
                }
                ImageFormat::WebP
            }
            _ => return Err("unsupported image format"),
        };
        // Only codecs compiled into this binary can produce a decoder.
        let mut reader = ImageReader::with_format(Cursor::new(data), format);
        reader.limits(limits());
        let decoder = reader
            .into_decoder()
            .map_err(|_| "invalid, unsupported or oversized image")?;
        self.normalize_pixels(decoder, false)
    }

    fn normalize_pixels(&mut self, decoder: impl ImageDecoder, mask: bool) -> Check<Raster> {
        let dimensions @ (width, height) = decoder.dimensions();
        let cost = width as usize * height as usize * 4;
        self.rgba = self
            .rgba
            .checked_sub(cost)
            .ok_or("decoded image budget exceeded")?;
        let mut pixels = DynamicImage::from_decoder(decoder)
            .map_err(|_| "invalid image pixels")?
            .into_rgba8();
        let (mut has_clear, mut visible, mut opaque) = (false, false, true);
        for pixel in pixels.pixels_mut() {
            let alpha = pixel[3];
            has_clear |= alpha == 0;
            visible |= alpha != 0;
            opaque &= alpha == 255;
            if mask && !matches!(alpha, 0 | 255) {
                return Err("mask must use binary alpha");
            }
            if mask || alpha == 0 {
                pixel.0 = [0, 0, 0, alpha];
            }
        }
        if (mask && !has_clear) || (!mask && !visible) {
            return Err("empty image or mask selection");
        }
        let mut output = BoundedPng {
            bytes: Vec::new(),
            limit: self.encoded.min(MAX_PNG_BYTES),
        };
        PngEncoder::new(&mut output)
            .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
            .map_err(|_| "normalized PNG exceeds the encoding budget")?;
        if !output.bytes.ends_with(IEND) {
            return Err("incomplete normalized PNG");
        }
        self.encoded -= output.bytes.len();
        Ok(Raster {
            digest: Sha256::digest(&output.bytes).into(),
            png: output.bytes,
            dimensions,
            has_clear,
            opaque,
        })
    }
}

struct BoundedPng {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for BoundedPng {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() > self.limit - self.bytes.len() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
