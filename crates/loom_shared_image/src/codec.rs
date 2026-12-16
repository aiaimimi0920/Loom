//! Bounded RGBA8 dimensions and PNG data-URL codecs for shared image buffers.

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use image::{DynamicImage, ImageBuffer, ImageFormat, ImageReader, Limits, Rgba};

use crate::{SharedImageError, SharedImageResult};

const MAX_SHARED_DECODE_DIM: u32 = 16_384;
const MAX_SHARED_DECODE_BYTES: u64 = 128 * 1024 * 1024;

pub(crate) fn rgba8_size(width: u32, height: u32) -> SharedImageResult<usize> {
    if width == 0 || height == 0 {
        return Err(SharedImageError::InvalidDimensions { width, height });
    }
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .map(|bytes| bytes as usize)
        .ok_or(SharedImageError::InvalidDimensions { width, height })
}

fn decode_data_url(data_url: &str) -> SharedImageResult<Vec<u8>> {
    let payload = data_url
        .split_once(',')
        .map(|(_, payload)| payload)
        .unwrap_or(data_url)
        .trim();
    if payload.is_empty() {
        return Err(SharedImageError::InvalidDataUrl(
            "missing base64 payload".to_owned(),
        ));
    }
    BASE64
        .decode(payload)
        .map_err(|error| SharedImageError::Decode(error.to_string()))
}

pub fn decode_rgba8_data_url(data_url: &str) -> SharedImageResult<(u32, u32, Vec<u8>)> {
    let bytes = decode_data_url(data_url)?;
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| SharedImageError::Decode(error.to_string()))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SHARED_DECODE_DIM);
    limits.max_image_height = Some(MAX_SHARED_DECODE_DIM);
    limits.max_alloc = Some(MAX_SHARED_DECODE_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| SharedImageError::Decode(error.to_string()))?;
    check_rgba_budget(image.width(), image.height())?;
    let image = image.into_rgba8();
    Ok((image.width(), image.height(), image.into_raw()))
}

// Decoder limits account for the original color type, not grayscale-to-RGBA expansion.
fn check_rgba_budget(width: u32, height: u32) -> SharedImageResult<()> {
    if rgba8_size(width, height)? as u64 > MAX_SHARED_DECODE_BYTES {
        return Err(SharedImageError::InvalidDimensions { width, height });
    }
    Ok(())
}

#[test]
fn shared_rgba_expansion_is_bounded_before_conversion() {
    assert!(check_rgba_budget(8192, 4096).is_ok());
    assert!(check_rgba_budget(8192, 4097).is_err());
}

pub fn rgba8_to_png_data_url(width: u32, height: u32, data: Vec<u8>) -> SharedImageResult<String> {
    let image = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, data)
        .ok_or_else(|| SharedImageError::Encode("invalid RGBA8 image buffer".to_owned()))?;
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| SharedImageError::Encode(error.to_string()))?;
    let mut url = String::from("data:image/png;base64,");
    BASE64.encode_string(png.into_inner(), &mut url);
    Ok(url)
}
