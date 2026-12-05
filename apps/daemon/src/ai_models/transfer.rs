use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use reqwest::{header, Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::download_catalog::Asset;
use super::downloads::{remove_if_present, Cancellation};
use super::files;
use crate::asset_library::DownloadEngineState;

const MAX_MODEL_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) enum Failure {
    Cancelled,
    Network,
    Invalid(&'static str),
    Io,
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Cancelled => "download cancelled",
            Self::Network => "download interrupted; retry to resume",
            Self::Invalid(message) => message,
            Self::Io => "could not read or write AI download data",
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}

#[derive(Deserialize, Serialize)]
struct Resume {
    source: String,
    etag: Option<String>,
    total: Option<u64>,
}

pub(super) fn check_cancel(signal: &watch::Receiver<Cancellation>) -> Result<(), Failure> {
    if *signal.borrow() == Cancellation::None {
        Ok(())
    } else {
        Err(Failure::Cancelled)
    }
}

pub(super) fn blocking_download_client(
    asset: &Asset,
) -> Result<reqwest::blocking::Client, Failure> {
    if asset.url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok()
    }) {
        loom_security::network::validate_outbound_url(&asset.url, &Default::default())
            .map_err(|_| Failure::Invalid("model download URL must use a public IP address"))?;
    }
    loom_security::network::secure_client(
        "Loom AI models",
        Duration::from_secs(4 * 3600),
        loom_security::network::OutboundPolicy::default(),
    )
    .map_err(|_| Failure::Network)
}

pub(super) fn download_client(asset: &Asset) -> Result<Client, Failure> {
    let policy = loom_security::network::OutboundPolicy::default();
    let client = loom_security::network::apply_outbound_policy_async(
        Client::builder()
            .user_agent("Loom AI models")
            .timeout(Duration::from_secs(4 * 3600))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                let url = attempt.url();
                if attempt.previous().len() >= 5
                    || url.scheme() != "https"
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || loom_security::network::validate_outbound_url(url, &Default::default())
                        .is_err()
                {
                    return attempt.error("unsafe AI download redirect");
                }
                attempt.follow()
            })),
        policy,
    )
    .map_err(|_| Failure::Network)?
    .build()
    .map_err(|_| Failure::Network)?;
    // IP literals bypass DNS resolution; validate them explicitly. Names are checked
    // by the protected resolver at connection time.
    if asset.url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok()
    }) {
        loom_security::network::validate_outbound_url(&asset.url, &Default::default())
            .map_err(|_| Failure::Invalid("model download URL must use a public IP address"))?;
    }
    Ok(client)
}

pub(super) async fn download_from(
    client: &Client,
    asset: &Asset,
    part: &Path,
    metadata: &Path,
    signal: &mut watch::Receiver<Cancellation>,
    engine_state: &DownloadEngineState,
    progress: impl Fn(u64, Option<u64>),
) -> Result<String, Failure> {
    let mut source = Sha256::new();
    source.update(asset.url.as_str());
    source.update(b"\0");
    if let Some(hash) = &asset.sha256 {
        source.update(hash);
    }
    let source = format!("{:x}", source.finalize());
    let limit = asset.size.unwrap_or(MAX_MODEL_BYTES);
    let previous = files::plain_file(metadata)
        .ok()
        .and_then(|f| {
            let mut bytes = Vec::new();
            f.take(4097).read_to_end(&mut bytes).ok()?;
            if bytes.len() > 4096 {
                return None;
            }
            serde_json::from_slice::<Resume>(&bytes).ok()
        })
        .filter(|resume| resume.source == source);
    let existing = files::plain_file(part)
        .ok()
        .and_then(|f| f.metadata().ok())
        .map(|m| m.len());
    let (mut offset, resume) = match (existing, previous) {
        (Some(bytes), Some(saved))
            if bytes < saved.total.unwrap_or(limit)
                && bytes < limit
                && (asset.sha256.is_some() || saved.etag.as_deref().is_some_and(strong_etag)) =>
        {
            (bytes, Some(saved))
        }
        _ => (0, None),
    };
    let mut request = client
        .get(asset.url.clone())
        .header(header::ACCEPT_ENCODING, "identity");
    if offset != 0 {
        request = request.header(header::RANGE, format!("bytes={offset}-"));
        if let Some(tag) = resume
            .as_ref()
            .and_then(|r| r.etag.as_deref())
            .filter(|tag| strong_etag(tag))
        {
            request = request.header(header::IF_RANGE, tag);
        }
    }
    check_cancel(signal)?;
    let mut response = tokio::select! {
        biased;
        _ = signal.changed() => return Err(Failure::Cancelled),
        result = tokio::time::timeout(READ_TIMEOUT, request.send()) => result
            .map_err(|_| Failure::Network)?.map_err(|_| Failure::Network)?,
    };
    // Disallow encoded bodies even if a server disregards the identity request.
    if response
        .headers()
        .get(header::CONTENT_ENCODING)
        .is_some_and(|h| h != "identity")
    {
        return Err(Failure::Invalid("unexpected content encoding"));
    }
    let etag = response
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .filter(|tag| strong_etag(tag))
        .map(str::to_owned);
    let total = match response.status() {
        StatusCode::OK => {
            offset = 0;
            response.content_length()
        }
        StatusCode::PARTIAL_CONTENT if offset != 0 => {
            let total = content_range(&response, offset)?;
            let previous = resume
                .as_ref()
                .expect("nonzero offset requires resume metadata");
            if previous.total.is_some_and(|length| length != total)
                || previous.etag.is_some() && previous.etag != etag
            {
                return Err(Failure::Invalid(
                    "download changed since the partial transfer",
                ));
            }
            Some(total)
        }
        StatusCode::RANGE_NOT_SATISFIABLE if offset != 0 => {
            return Err(Failure::Invalid(
                "download range is no longer available; start again",
            ))
        }
        _ => return Err(Failure::Network),
    };
    if total.is_some_and(|bytes| bytes > limit || asset.size.is_some_and(|size| size != bytes)) {
        return Err(Failure::Invalid("unexpected download size"));
    }
    let total = total.or(asset.size);
    if offset == 0 {
        remove_if_present(part)?;
    }
    let mut output = open_part(part, offset == 0)?;
    if output.metadata()?.len() != offset {
        return Err(Failure::Invalid("partial download changed"));
    }
    if metadata.symlink_metadata().is_ok() && files::plain_file(metadata).is_err() {
        return Err(Failure::Invalid("unsafe partial download metadata"));
    }
    crate::write_json_atomically(
        metadata,
        &Resume {
            source,
            etag,
            total,
        },
    )
    .map_err(|_| Failure::Io)?;
    let mut hasher = Sha256::new();
    if offset != 0 {
        hash_reader(&mut (&mut output).take(offset), &mut hasher, signal, offset)?;
        output.seek(SeekFrom::Start(offset))?;
    }
    let mut received = offset;
    engine_state.completed.store(received, Ordering::Release);
    if let Some(total_bytes) = total {
        engine_state.total.store(total_bytes, Ordering::Release);
    }
    progress(received, total);
    let window_start = Instant::now();
    let mut window_bytes = 0_u64;
    loop {
        while engine_state.control.load(Ordering::Acquire) == 2 {
            engine_state.speed.store(0, Ordering::Release);
            tokio::select! {
                biased;
                _ = signal.changed() => return Err(Failure::Cancelled),
                _ = tokio::time::sleep(Duration::from_millis(60)) => {}
            }
        }
        let next = tokio::select! {
            biased;
            _ = signal.changed() => return Err(Failure::Cancelled),
            result = tokio::time::timeout(READ_TIMEOUT, response.chunk()) => result
                .map_err(|_| Failure::Network)?.map_err(|_| Failure::Network)?,
        };
        let Some(chunk) = next else { break };
        received += chunk.len() as u64;
        if received > total.unwrap_or(limit) {
            return Err(Failure::Invalid("download exceeded its size limit"));
        }
        output.write_all(&chunk)?;
        hasher.update(&chunk);
        window_bytes = window_bytes.saturating_add(chunk.len() as u64);
        let secs = window_start.elapsed().as_secs_f64().max(0.001);
        engine_state
            .speed
            .store((window_bytes as f64 / secs) as u64, Ordering::Release);
        engine_state.completed.store(received, Ordering::Release);
        progress(received, total);
    }
    engine_state.speed.store(0, Ordering::Release);
    if total.is_some_and(|size| size != received) {
        return Err(Failure::Network);
    }
    output.sync_all()?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn open_part(path: &Path, create: bool) -> Result<File, Failure> {
    if !create {
        files::plain_file(path).map_err(|_| Failure::Io)?;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(create);
    files::no_follow(&mut options);
    let file = options.open(path)?;
    if !file.metadata()?.is_file() || loom_security::metadata_has_link_semantics(&file.metadata()?)
    {
        return Err(Failure::Io);
    }
    Ok(file)
}

fn strong_etag(tag: &str) -> bool {
    (2..=512).contains(&tag.len()) && tag.starts_with('"') && tag.ends_with('"')
}

fn content_range(response: &Response, start: u64) -> Result<u64, Failure> {
    let bad = Failure::Invalid("invalid partial download range");
    let raw = response
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes "))
        .ok_or_else(|| Failure::Invalid("missing download range"))?;
    let (range, total) = raw
        .split_once('/')
        .ok_or_else(|| Failure::Invalid("invalid partial download range"))?;
    let (first, last) = range
        .split_once('-')
        .ok_or_else(|| Failure::Invalid("invalid partial download range"))?;
    let total = total
        .parse::<u64>()
        .map_err(|_| Failure::Invalid("invalid partial download size"))?;
    if first.parse::<u64>().ok() != Some(start)
        || start >= total
        || last.parse::<u64>().ok() != Some(total - 1)
        || response
            .content_length()
            .is_some_and(|length| length != total - start)
    {
        return Err(bad);
    }
    Ok(total)
}

pub(super) fn verify_downloaded_file(
    path: &Path,
    asset: &Asset,
    signal: &watch::Receiver<Cancellation>,
) -> Result<String, Failure> {
    let mut file = files::plain_file(path).map_err(|_| Failure::Io)?;
    let size = file.metadata()?.len();
    let limit = asset.size.unwrap_or(MAX_MODEL_BYTES);
    if size == 0 || size > limit || asset.size.is_some_and(|expected| expected != size) {
        return Err(Failure::Invalid("unexpected download size"));
    }
    if !asset.runtime {
        files::check_gguf(&mut file)
            .map_err(|_| Failure::Invalid("download does not contain a GGUF header"))?;
        file.rewind()?;
    }
    let mut hash = Sha256::new();
    hash_reader(&mut file, &mut hash, signal, size)?;
    let got = format!("{:x}", hash.finalize());
    if asset
        .sha256
        .as_ref()
        .is_some_and(|expected| expected != &got)
    {
        return Err(Failure::Invalid("SHA-256 verification failed"));
    }
    Ok(got)
}

pub(super) fn verify(
    part: &Path,
    asset: &Asset,
    signal: &watch::Receiver<Cancellation>,
    streamed: String,
) -> Result<String, Failure> {
    let mut file = files::plain_file(part).map_err(|_| Failure::Io)?;
    let size = file.metadata()?.len();
    if !asset.runtime {
        files::check_gguf(&mut file)
            .map_err(|_| Failure::Invalid("download does not contain a GGUF header"))?;
        file.rewind()?;
    }
    let mut hash = Sha256::new();
    hash_reader(
        &mut file,
        &mut hash,
        signal,
        size.min(asset.size.unwrap_or(MAX_MODEL_BYTES)),
    )?;
    let got = format!("{:x}", hash.finalize());
    if got != streamed
        || asset
            .sha256
            .as_ref()
            .is_some_and(|expected| expected != &got)
    {
        return Err(Failure::Invalid("SHA-256 verification failed"));
    }
    Ok(got)
}

fn hash_reader(
    input: &mut impl Read,
    hash: &mut Sha256,
    signal: &watch::Receiver<Cancellation>,
    expected: u64,
) -> Result<(), Failure> {
    let mut buffer = vec![0; 128 * 1024];
    let mut total = 0;
    loop {
        check_cancel(signal)?;
        let len = input.read(&mut buffer)?;
        if len == 0 {
            break;
        }
        total += len as u64;
        if total > expected {
            return Err(Failure::Invalid("verified data is larger than expected"));
        }
        hash.update(&buffer[..len]);
    }
    if total != expected {
        return Err(Failure::Invalid("verified data size changed"));
    }
    Ok(())
}
