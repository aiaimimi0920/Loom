//! Admission for one flat PNG. No data URLs, attachments, animation, or metadata are needed.
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngDecoder, ImageDecoder, Limits};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    io::Cursor,
    sync::atomic::{compiler_fence, Ordering},
    time::Duration,
};
use uuid::Uuid;

pub(super) const ROUTE: &str = "/v1/otter/mcp-visual-context";
pub(super) const PROTOCOL: &str = "neuro.otter.mcp-visual-context.v1";
pub(super) const PREFIX: &str = "@otter:ctx_";
const MAX_PNG: usize = 16 * 1024 * 1024;
const MAX_BASE64: usize = MAX_PNG.div_ceil(3) * 4;
pub(super) const MAX_BODY: usize = MAX_BASE64 + 256 * 1024;
const MAX_PIXELS: u32 = 67_108_864;

/// Exclusive ownership of retained visual data; no dependency or lockfile change.
pub(super) struct Erased(Vec<u8>);
impl Erased {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn as_text(&self) -> &str {
        std::str::from_utf8(&self.0).expect("validated UTF-8")
    }
    fn text(value: Cow<'_, str>) -> Self {
        Self(value.into_owned().into_bytes())
    }
}
impl Drop for Erased {
    fn drop(&mut self) {
        // Wipe the full owned allocation (including decoded padding) even on rejection.
        for byte in self.0.spare_capacity_mut() {
            unsafe {
                std::ptr::write_volatile(byte.as_mut_ptr(), 0);
            }
        }
        for byte in &mut self.0 {
            unsafe {
                std::ptr::write_volatile(byte, 0);
            }
        }
        compiler_fence(Ordering::SeqCst);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire<'a> {
    protocol: &'a str,
    request_id: &'a str,
    png_sha256: &'a str,
    width: u32,
    height: u32,
    ttl_seconds: u32,
    burn_on_first_read: bool,
    #[serde(borrow)]
    intent_note: Cow<'a, str>,
    #[serde(borrow)]
    ocr_text: Option<Cow<'a, str>>,
    png_base64: &'a str,
}

pub(super) struct Admitted {
    pub png: Erased,
    pub note: Erased,
    pub ocr: Option<Erased>,
    pub size: [u32; 2],
    pub expiration: Duration,
    pub burn: bool,
    pub digest: String,
}

impl Admitted {
    pub fn bytes(&self) -> usize {
        self.png.0.capacity()
            + self.note.0.capacity()
            + self.ocr.as_ref().map_or(0, |s| s.0.capacity())
    }
}

pub(super) fn parse(body: &str) -> Option<Admitted> {
    if body.len() > MAX_BODY {
        return None;
    }
    let wire: Wire<'_> = serde_json::from_str(body).ok()?;
    let request_id = Uuid::parse_str(wire.request_id).ok()?;
    let [w, h] = [wire.width, wire.height];
    if wire.protocol != PROTOCOL
        || request_id.is_nil()
        || request_id.hyphenated().to_string() != wire.request_id
        || !matches!(
            (wire.ttl_seconds, wire.burn_on_first_read),
            (900, _) | (3600, false)
        )
        || !(1..=16384).contains(&w)
        || !(1..=16384).contains(&h)
        || w.checked_mul(h)? > MAX_PIXELS
        || wire.intent_note.chars().count() > 500
        || wire.intent_note.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || wire.ocr_text.as_ref().is_some_and(|s| {
            s.trim().is_empty()
                || s.len() > 32768
                || s.chars().any(|c| {
                    (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
                        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
        })
        || wire.png_base64.is_empty()
        || wire.png_base64.len() > MAX_BASE64
        || wire.png_sha256.len() != 64
    {
        return None;
    }
    let mut raw = Erased(Vec::new());
    let decoded_cap = (wire.png_base64.len() / 4) * 3 + 4;
    raw.0.try_reserve_exact(decoded_cap.min(MAX_PNG + 4)).ok()?;
    STANDARD.decode_vec(wire.png_base64, &mut raw.0).ok()?;
    let png = raw;
    if png.0.len() > MAX_PNG {
        return None;
    }
    let digest = format!("{:x}", Sha256::digest(&png.0));
    if digest != wire.png_sha256 || !valid_png(&png.0, [w, h]) {
        return None;
    }
    Some(Admitted {
        png,
        note: Erased::text(wire.intent_note),
        ocr: wire.ocr_text.map(Erased::text),
        size: [w, h],
        expiration: Duration::from_secs(wire.ttl_seconds.into()),
        burn: wire.burn_on_first_read,
        digest,
    })
}

fn valid_png(bytes: &[u8], [w, h]: [u32; 2]) -> bool {
    if !flat_chunks(bytes) {
        return false;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(u64::from(MAX_PIXELS) * 4);
    let Ok(decoder) = PngDecoder::with_limits(Cursor::new(bytes), limits) else {
        return false;
    };
    if decoder.dimensions() != (w, h) || decoder.total_bytes() != u64::from(w) * u64::from(h) * 4 {
        return false;
    }
    let Ok(total) = usize::try_from(decoder.total_bytes()) else {
        return false;
    };
    let mut flat = Erased(Vec::new());
    if flat.0.try_reserve_exact(total).is_err() {
        return false;
    }
    flat.0.resize(total, 0);
    decoder.read_image(&mut flat.0).is_ok()
}

fn flat_chunks(bytes: &[u8]) -> bool {
    // The Otter encoder writes RGBA8 and no embedded metadata. Never preserve
    // text, EXIF, other frames or opaque private PNG chunks in the inbox.
    let Some(mut tail) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let mut header = false;
    let mut data = false;
    while tail.len() >= 12 {
        let size = u32::from_be_bytes(tail[..4].try_into().unwrap()) as usize;
        let Some(next) = size.checked_add(12).and_then(|n| tail.get(n..)) else {
            return false;
        };
        match &tail[4..8] {
            b"IHDR" if !header && size == 13 && tail[16] == 8 && tail[17] == 6 => header = true,
            b"IDAT" if header => data = true,
            b"IEND" if data && size == 0 && next.is_empty() => return true,
            _ => return false,
        }
        tail = next;
    }
    false
}

pub(super) fn context_id(handle: &str) -> Option<&str> {
    let id = handle.strip_prefix(PREFIX).unwrap_or(handle);
    (id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(id)
}

/// Prevent concurrent large LAN reads from taking every general-purpose TLS worker.
pub(super) struct LanUpload;
static LAN_UPLOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
impl LanUpload {
    pub fn acquire() -> Option<Self> {
        LAN_UPLOADS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < 2).then_some(active + 1)
            })
            .ok()
            .map(|_| Self)
    }
}
impl Drop for LanUpload {
    fn drop(&mut self) {
        LAN_UPLOADS.fetch_sub(1, Ordering::Release);
    }
}
