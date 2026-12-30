// Bounded preview caching and host isolation policy for live Otter desktop window observation.

const MAX_OTTER_LIVE_PREVIEWS: usize = 64;

#[cfg(any(test, target_os = "windows"))]
fn encode_otter_live_preview(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<str>> {
    loom_image_io::rgba8_to_png_data_url(width, height, rgba)
        .ok()
        .map(Into::into)
}

type OtterDesktopProbe = fn() -> Option<otter_canvas::LiveDesktopProbeSnapshot>;

#[cfg(any(test, not(target_os = "windows")))]
fn local_otter_desktop_probe() -> Option<OtterDesktopProbe> {
    None
}

#[cfg(all(not(test), target_os = "windows"))]
mod win32_otter_live_probe {
    use super::win32_otter_chrome_links::analyze as analyze_chrome_links;
    use super::win32_otter_live_capture::{
        capture_bounded_rgba, enumerate_otter_windows, DpiScope,
    };
    use super::*;

    const PREVIEW_REFRESH_TTL: Duration = Duration::from_millis(1800);

    #[derive(Clone)]
    struct CachedPreview {
        width: u32,
        height: u32,
        captured_at: Instant,
        pixel_digest: String,
        data_url: Arc<str>,
    }

    #[derive(Default)]
    struct LivePreviewCache {
        windows: HashMap<u64, CachedPreview>,
    }

    static LIVE_PREVIEW_CACHE: OnceLock<Mutex<LivePreviewCache>> = OnceLock::new();

    fn should_probe_host_desktop() -> bool {
        let non_empty_env = |name: &str| {
            std::env::var_os(name).is_some_and(|val| !val.is_empty())
                || loom_local_channel::brand_env::var_os(name).is_some_and(|val| !val.is_empty())
        };
        if non_empty_env("LOOM_HOOK_SESSION_PATH")
            || non_empty_env("LOOM_HOOK_APPDATA_DIR")
            || non_empty_env("OTTER_NATIVE_PROFILE_DIR")
        {
            return false;
        }
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        match (appdata.as_deref(), local.as_deref()) {
            (Some(a), Some(l)) => a.parent().zip(l.parent()).is_some_and(|(pa, pl)| pa == pl),
            _ => false,
        }
    }

    pub(super) fn local_otter_desktop_probe() -> Option<OtterDesktopProbe> {
        should_probe_host_desktop().then_some(probe)
    }

    fn probe() -> Option<otter_canvas::LiveDesktopProbeSnapshot> {
        let _dpi = DpiScope::enter_per_monitor_v2();
        let enum_state = enumerate_otter_windows()?;
        if !enum_state.otter_running {
            return Some(otter_canvas::LiveDesktopProbeSnapshot {
                otter_running: false,
                visible_windows: Vec::new(),
                link_layer_active: None,
                live_links: Vec::new(),
            });
        }
        let chrome = analyze_chrome_links(&enum_state);

        let mut cache = LIVE_PREVIEW_CACHE
            .get_or_init(|| Mutex::new(LivePreviewCache::default()))
            .lock()
            .ok()?;
        let live_ids: HashSet<u64> = enum_state
            .visible
            .iter()
            .map(|win| win.hwnd as usize as u64)
            .collect();
        cache.windows.retain(|id, _| live_ids.contains(id));

        let mut observations = Vec::with_capacity(enum_state.visible.len());
        for raw in enum_state.visible {
            let window_id = raw.hwnd as usize as u64;
            let width = (raw.rect.right - raw.rect.left) as u32;
            let height = (raw.rect.bottom - raw.rect.top) as u32;

            let fresh_cached = cache.windows.get(&window_id).and_then(|entry| {
                (entry.width == width
                    && entry.height == height
                    && entry.captured_at.elapsed() < PREVIEW_REFRESH_TTL)
                    .then(|| (entry.pixel_digest.clone(), entry.data_url.clone()))
            });

            let (pixel_digest, preview_data_url) = if let Some((digest, url)) = fresh_cached {
                (Some(digest), Some(url))
            } else if let Some((enc_w, enc_h, rgba)) = capture_bounded_rgba(raw.hwnd, raw.rect) {
                let digest = format!("{:x}", Sha256::digest(&rgba));
                let unchanged_url = cache
                    .windows
                    .get(&window_id)
                    .filter(|entry| entry.pixel_digest == digest)
                    .map(|entry| entry.data_url.clone());
                let resolved_url =
                    unchanged_url.or_else(|| encode_otter_live_preview(enc_w, enc_h, &rgba));
                if let Some(url) = resolved_url {
                    if cache.windows.contains_key(&window_id)
                        || cache.windows.len() < MAX_OTTER_LIVE_PREVIEWS
                    {
                        cache.windows.insert(
                            window_id,
                            CachedPreview {
                                width,
                                height,
                                captured_at: Instant::now(),
                                pixel_digest: digest.clone(),
                                data_url: url.clone(),
                            },
                        );
                    }
                    (Some(digest), Some(url))
                } else {
                    (None, None)
                }
            } else if let Some(prior) = cache.windows.get(&window_id) {
                (
                    Some(prior.pixel_digest.clone()),
                    Some(prior.data_url.clone()),
                )
            } else {
                (None, None)
            };

            let (input_port_count, output_port_count) = chrome
                .port_counts
                .get(&window_id)
                .copied()
                .unwrap_or((None, None));

            observations.push(otter_canvas::LiveDesktopWindowObservation {
                window_id,
                kind: raw.kind,
                x: raw.rect.left,
                y: raw.rect.top,
                width,
                height,
                pixel_digest,
                preview_data_url,
                input_port_count,
                output_port_count,
            });
        }

        Some(otter_canvas::LiveDesktopProbeSnapshot {
            otter_running: true,
            visible_windows: observations,
            link_layer_active: chrome.link_layer_active,
            live_links: chrome.live_links,
        })
    }
}

#[cfg(all(not(test), target_os = "windows"))]
use win32_otter_live_probe::local_otter_desktop_probe;
