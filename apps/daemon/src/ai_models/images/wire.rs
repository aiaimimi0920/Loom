//! Strict, bounded wire format. Resources are scoped to one request, never filesystem paths or URLs.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use loom_gateway::{GatewayImageRequest, GatewayImageResponse};
use serde::de::{SeqAccess, Visitor};

const MIB: usize = 1024 * 1024;
const MAX_IMAGE: usize = 12 * MIB;
const MAX_INPUT: usize = 24 * MIB;
const MAX_REFS: usize = 4;
const TOO_LARGE: Failure = (413, "image_input_too_large");

pub(super) fn limits() -> Value {
    json!({"maxReferences":MAX_REFS,"maxSide":4096,"maxImageBytes":MAX_IMAGE,
        "maxInputBytes":MAX_INPUT,"maxOutputBytes":32*MIB,"formats":["png"],
        "maxLayers":6,"maxPromptBytes":4096,"maxDecodedBytes":256*MIB})
}

// Bound the sequence during deserialization: millions of empty strings could exceed the wire budget.
pub(super) fn bounded_images<'de, D: serde::Deserializer<'de>, const MAX: usize>(
    d: D,
) -> Result<Vec<&'de str>, D::Error> {
    struct References<const N: usize>;
    impl<'de, const N: usize> Visitor<'de> for References<N> {
        type Value = Vec<&'de str>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bounded list of PNGs")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self::Value, A::Error> {
            let mut list = Vec::new();
            while let Some(value) = items.next_element()? {
                if list.len() == N {
                    return Err(serde::de::Error::custom("too many references"));
                }
                list.push(value);
            }
            Ok(list)
        }
    }
    d.deserialize_seq(References::<MAX>)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Submit<'a> {
    version: u8,
    config_id: &'a str,
    request_id: &'a str,
    model: &'a str,
    prompt: String,
    image: &'a str,
    #[serde(borrow, deserialize_with = "bounded_images::<_, MAX_REFS>")]
    references: Vec<&'a str>,
    #[serde(default)]
    mask: Option<&'a str>,
    #[serde(default)]
    background: Option<&'a str>,
    #[serde(default)]
    image_size: Option<&'a str>,
    #[serde(default)]
    aspect_ratio: Option<&'a str>,
    redaction_reviewed: bool,
}

pub(super) struct Input {
    pub id: String,
    pub digest: String,
    pub request: GatewayImageRequest,
    pub reviewed: bool,
    pub deadline: Instant,
}

pub(super) fn request_id(version: u8, id: &str) -> Checked<String> {
    let uuid = Uuid::parse_str(id).map_err(|_| INVALID)?;
    if version != 1 || uuid.is_nil() || uuid.to_string() != id {
        return Err(INVALID);
    }
    Ok(id.to_owned())
}

pub(super) fn query(body: &str) -> Checked<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Query<'a> {
        version: u8,
        request_id: &'a str,
    }
    let query: Query<'_> = serde_json::from_str(body).map_err(|_| INVALID)?;
    request_id(query.version, query.request_id)
}

pub(super) fn png_decoder(mut budget: usize) -> impl FnMut(&str) -> Checked<Vec<u8>> {
    move |encoded| {
        if encoded.len() > MAX_IMAGE.min(budget).div_ceil(3) * 4 {
            return Err(TOO_LARGE);
        }
        let bytes = STANDARD.decode(encoded).map_err(|_| INVALID)?;
        budget = budget.checked_sub(bytes.len()).ok_or(TOO_LARGE)?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(INVALID);
        }
        Ok(bytes)
    }
}

pub(super) fn decode(
    body: &str,
    grant: &Grant,
    config_id: &str,
    review: impl FnOnce(bool) -> Checked<()>,
) -> Checked<Input> {
    let deadline = Instant::now() + Duration::from_secs(grant.timeout_seconds);
    let value: Submit<'_> = serde_json::from_str(body).map_err(|_| INVALID)?;
    let id = request_id(value.version, value.request_id)?;
    if value.config_id != config_id || value.model != grant.model {
        return Err(CHANGED);
    }
    if value.prompt.trim().is_empty() || value.prompt.len() > 4096 || value.prompt.contains('\0') {
        return Err(INVALID);
    }
    review(value.redaction_reviewed)?;
    let mut png = png_decoder(MAX_INPUT);
    // The Gateway adapter performs bounded PNG decoding/sanitization and canvas checks
    // on the dedicated worker before any pixels can leave Loom.
    let request = GatewayImageRequest {
        model: value.model.to_owned(),
        prompt: value.prompt,
        background: value.background.map(str::to_owned),
        image_size: value.image_size.map(str::to_owned),
        aspect_ratio: value.aspect_ratio.map(str::to_owned),
        image: png(value.image)?,
        references: value
            .references
            .into_iter()
            .map(&mut png)
            .collect::<Checked<_>>()?,
        mask: value.mask.map(png).transpose()?,
    };
    if !request.valid_controls() {
        return Err(INVALID);
    }
    Ok(Input {
        id,
        digest: crate::sha256_bytes(body.as_bytes()),
        request,
        reviewed: value.redaction_reviewed,
        deadline,
    })
}

pub(super) fn success(id: &str, response: GatewayImageResponse) -> Checked<String> {
    use std::fmt::Write;

    // Only the standard Base64 alphabet and hex digests are safe to append
    // inside quotes verbatim. Keep all external text and enum escaping in serde.
    let id = serde_json::to_string(id).map_err(|_| UNAVAILABLE)?;
    let model = serde_json::to_string(&response.model).map_err(|_| UNAVAILABLE)?;
    // The adapter bounds the result to six images and 32 MiB total. Allow
    // 256 bytes per image for its small fixed fields, plus the outer envelope.
    let capacity = response
        .images
        .iter()
        .fold(128 + id.len() + model.len(), |n, image| {
            n + 256 + image.png.len().div_ceil(3) * 4
        });
    let mut body = String::new();
    body.try_reserve_exact(capacity).map_err(|_| UNAVAILABLE)?;
    write!(
        body,
        r#"{{"version":1,"requestId":{id},"state":"succeeded","result":{{"model":{model},"images":["#
    )
    .map_err(|_| UNAVAILABLE)?;
    // Consume each plane immediately; no list of full-size Base64 strings and
    // no second JSON escaping pass over the already safe Base64 bytes.
    for (index, item) in response.images.into_iter().enumerate() {
        if index != 0 {
            body.push(',');
        }
        body.push_str(r#"{"png":""#);
        STANDARD.encode_string(&item.png, &mut body);
        write!(
            body,
            r#"","width":{},"height":{},"hasAlpha":{},"opaque":{},"order":{},"sha256":"{}"}}"#,
            item.width,
            item.height,
            item.has_alpha,
            item.opaque,
            item.order,
            crate::sha256_bytes(&item.png)
        )
        .map_err(|_| UNAVAILABLE)?;
    }
    body.push_str("]}}");
    Ok(body)
}
