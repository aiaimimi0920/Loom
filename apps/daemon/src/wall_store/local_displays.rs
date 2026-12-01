//! Local host physical display enumeration and idempotent WallStore endpoint synchronization.
use std::sync::atomic::Ordering;

use loom_protocol::wall::{
    TileDisplayInfo, TileEndpoint, TileInputCapability, TilePixelSize, TileRenderMode,
    WALL_MAX_PIXEL_DIMENSION, WALL_PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};

use super::*;

pub(crate) const LOCAL_HOST_DEVICE_ID: &str = "device-000-local";
const LOCAL_DISPLAY_PROBE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LocalDisplayOutput {
    pub output_id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

pub(crate) fn output_identity(interface: &str) -> String {
    format!(
        "monitor-{:x}",
        Sha256::digest(interface.trim().to_lowercase().as_bytes())
    )
}

pub(crate) fn local_endpoint_id(device_id: &str, output_id: &str) -> String {
    format!(
        "tile-{:x}",
        Sha256::digest(format!("{device_id}\n{output_id}").as_bytes())
    )
}

pub(crate) fn format_display_label(sz_device: &str, device_string: &str) -> String {
    let sanitize = |raw: &str| -> String {
        raw.chars()
            .filter(|ch| *ch > '\u{1f}' && *ch != '\u{7f}')
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let raw_dev = sanitize(sz_device);
    let short_dev = raw_dev
        .strip_prefix(r"\\.\")
        .unwrap_or(raw_dev.as_str())
        .trim();
    let desc = sanitize(device_string);
    let combined = match (short_dev.is_empty(), desc.is_empty()) {
        (true, true) => "Display".to_owned(),
        (false, true) => short_dev.to_owned(),
        (true, false) => desc,
        (false, false) if desc.eq_ignore_ascii_case(short_dev) => short_dev.to_owned(),
        (false, false) => format!("{short_dev} · {desc}"),
    };
    combined.chars().take(120).collect()
}

fn build_local_tile_endpoint(output: &LocalDisplayOutput) -> TileEndpoint {
    TileEndpoint {
        protocol_version: WALL_PROTOCOL_VERSION.to_owned(),
        endpoint_id: local_endpoint_id(LOCAL_HOST_DEVICE_ID, &output.output_id),
        device_id: LOCAL_HOST_DEVICE_ID.to_owned(),
        output_id: output.output_id.clone(),
        pixel_size: TilePixelSize {
            width: output.width,
            height: output.height,
        },
        render_modes: vec![
            TileRenderMode::Image,
            TileRenderMode::RawBgra,
            TileRenderMode::SurfaceV1,
        ],
        input_capabilities: vec![TileInputCapability::Pointer],
        scheduled_presentation: true,
        display: Some(TileDisplayInfo {
            name: output.name.clone(),
            can_identify: false,
        }),
    }
}

impl WallStore {
    pub(crate) fn enable_local_display_discovery(&self) {
        self.discover_local_displays.store(true, Ordering::SeqCst);
        self.refresh_local_displays_now();
    }

    pub(crate) fn refresh_local_displays_now(&self) {
        if !self.discover_local_displays.load(Ordering::SeqCst) {
            return;
        }
        let outputs = enumerate_local_displays();
        let _ = self.sync_local_host_displays(&outputs);
    }

    pub(crate) fn refresh_local_displays_if_due(&self) {
        if !self.discover_local_displays.load(Ordering::SeqCst) {
            return;
        }
        let due = match self.lock() {
            Ok(state) => state
                .last_local_probe
                .is_none_or(|at| at.elapsed() >= LOCAL_DISPLAY_PROBE_INTERVAL),
            Err(_) => false,
        };
        if due {
            let outputs = enumerate_local_displays();
            let _ = self.sync_local_host_displays(&outputs);
        }
    }

    pub(crate) fn sync_local_host_displays(
        &self,
        outputs: &[LocalDisplayOutput],
    ) -> WallResult<bool> {
        let mut desired_by_id = BTreeMap::new();
        for output in outputs.iter().take(64) {
            if !(1..=WALL_MAX_PIXEL_DIMENSION).contains(&output.width)
                || !(1..=WALL_MAX_PIXEL_DIMENSION).contains(&output.height)
            {
                continue;
            }
            let endpoint = build_local_tile_endpoint(output);
            if validate_tile_endpoint(&endpoint).is_ok() {
                desired_by_id.insert(endpoint.endpoint_id.clone(), endpoint);
            }
        }

        let mut state = self.lock()?;
        state.last_local_probe = Some(Instant::now());
        let online_ids: BTreeSet<String> = desired_by_id.keys().cloned().collect();

        let referenced_ids: BTreeSet<&str> = state
            .document
            .layouts
            .iter()
            .flat_map(|layout| layout.tiles.iter().map(|tile| tile.endpoint_id.as_str()))
            .collect();

        let mut next_endpoints: Vec<TileEndpoint> = Vec::with_capacity(
            state
                .document
                .endpoints
                .len()
                .saturating_add(desired_by_id.len()),
        );
        let mut remaining = desired_by_id;

        for existing in &state.document.endpoints {
            if existing.device_id != LOCAL_HOST_DEVICE_ID {
                next_endpoints.push(existing.clone());
                continue;
            }
            if let Some(updated) = remaining.remove(&existing.endpoint_id) {
                next_endpoints.push(updated);
            } else if referenced_ids.contains(existing.endpoint_id.as_str()) {
                // Keep unplugged local endpoints referenced by saved layouts so geometry stays valid.
                next_endpoints.push(existing.clone());
            }
        }
        for (_, added) in remaining {
            if next_endpoints.len() >= MAX_ENDPOINTS {
                break;
            }
            next_endpoints.push(added);
        }

        state.local_online_endpoints = online_ids;
        if next_endpoints == state.document.endpoints {
            return Ok(false);
        }

        if state.document.revision >= WALL_MAX_REVISION {
            return Err(WallStoreError::conflict("wall revision exhausted"));
        }
        let mut next = state.document.clone();
        next.revision += 1;
        let mut changed_ids = BTreeSet::new();
        for endpoint in &next_endpoints {
            if endpoint.device_id == LOCAL_HOST_DEVICE_ID
                && state
                    .document
                    .endpoints
                    .iter()
                    .find(|old| old.endpoint_id == endpoint.endpoint_id)
                    != Some(endpoint)
            {
                changed_ids.insert(endpoint.endpoint_id.clone());
            }
        }
        next.endpoints = next_endpoints;
        for layout in &mut next.layouts {
            if layout
                .tiles
                .iter()
                .any(|tile| changed_ids.contains(&tile.endpoint_id))
            {
                layout.revision = next.revision;
            }
        }
        self.commit(&mut state, next)?;
        Ok(true)
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn enumerate_local_displays() -> Vec<LocalDisplayOutput> {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::{LPARAM, RECT};

    type WinBool = i32;
    type Hdc = *mut c_void;
    type Hmonitor = *mut c_void;
    type DpiAwarenessContext = *mut c_void;

    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: DpiAwarenessContext =
        -4isize as DpiAwarenessContext;
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;

    #[repr(C)]
    struct MonitorInfoExW {
        cb_size: u32,
        rc_monitor: RECT,
        rc_work: RECT,
        dw_flags: u32,
        sz_device: [u16; 32],
    }

    #[repr(C)]
    struct DisplayDeviceW {
        cb: u32,
        device_name: [u16; 32],
        device_string: [u16; 128],
        state_flags: u32,
        device_id: [u16; 128],
        device_key: [u16; 128],
    }

    type MonitorEnumProc =
        Option<unsafe extern "system" fn(Hmonitor, Hdc, *mut RECT, LPARAM) -> WinBool>;

    #[link(name = "user32")]
    extern "system" {
        fn SetThreadDpiAwarenessContext(dpi_context: DpiAwarenessContext) -> DpiAwarenessContext;
        fn EnumDisplayMonitors(
            hdc: Hdc,
            lprc_clip: *const RECT,
            lpfn_enum: MonitorEnumProc,
            dw_data: LPARAM,
        ) -> WinBool;
        fn GetMonitorInfoW(hmonitor: Hmonitor, lpmi: *mut MonitorInfoExW) -> WinBool;
        fn EnumDisplayDevicesW(
            lp_device: *const u16,
            i_dev_num: u32,
            lp_display_device: *mut DisplayDeviceW,
            dw_flags: u32,
        ) -> WinBool;
    }

    struct DpiScope(DpiAwarenessContext);
    impl Drop for DpiScope {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    let prior = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _dpi = DpiScope(prior);

    fn wide_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    unsafe extern "system" fn visit_monitor(
        monitor: Hmonitor,
        _hdc: Hdc,
        _clip: *mut RECT,
        data: LPARAM,
    ) -> WinBool {
        let outputs = &mut *(data as *mut Vec<LocalDisplayOutput>);
        if outputs.len() >= 64 {
            return 0;
        }
        let mut info: MonitorInfoExW = zeroed();
        info.cb_size = size_of::<MonitorInfoExW>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return 1;
        }
        let width = info.rc_monitor.right.saturating_sub(info.rc_monitor.left);
        let height = info.rc_monitor.bottom.saturating_sub(info.rc_monitor.top);
        if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
            return 1;
        }
        let sz_device = wide_to_string(&info.sz_device);
        let mut device: DisplayDeviceW = zeroed();
        device.cb = size_of::<DisplayDeviceW>() as u32;
        let has_monitor_dev = EnumDisplayDevicesW(
            info.sz_device.as_ptr(),
            0,
            &mut device,
            EDD_GET_DEVICE_INTERFACE_NAME,
        ) != 0;

        let interface = if has_monitor_dev {
            wide_to_string(&device.device_id)
        } else {
            String::new()
        };
        let identity_seed = if !interface.trim().is_empty() {
            interface.as_str()
        } else if !sz_device.trim().is_empty() {
            sz_device.as_str()
        } else {
            return 1;
        };
        let monitor_desc = if has_monitor_dev {
            wide_to_string(&device.device_string)
        } else {
            String::new()
        };
        outputs.push(LocalDisplayOutput {
            output_id: output_identity(identity_seed),
            name: format_display_label(&sz_device, &monitor_desc),
            x: info.rc_monitor.left,
            y: info.rc_monitor.top,
            width: width as u32,
            height: height as u32,
            is_primary: (info.dw_flags & 1) != 0,
        });
        1
    }

    let mut outputs: Vec<LocalDisplayOutput> = Vec::new();
    let ok = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(visit_monitor),
            &mut outputs as *mut Vec<LocalDisplayOutput> as LPARAM,
        )
    };
    if ok == 0 {
        return Vec::new();
    }
    outputs.sort_by(|a, b| a.output_id.cmp(&b.output_id));
    outputs.dedup_by(|a, b| a.output_id == b.output_id);
    outputs
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn enumerate_local_displays() -> Vec<LocalDisplayOutput> {
    Vec::new()
}

#[cfg(test)]
mod local_display_tests {
    use super::*;
    use loom_protocol::wall::{TileRotation, WallLayout, WallRect, WallTile};

    #[test]
    fn output_and_endpoint_identities_are_deterministic_and_strip_win32_prefix() {
        let out_a = output_identity(r"\\?\DISPLAY#DELA1B2#instance1");
        let out_b = output_identity(r"\\?\display#dela1b2#INSTANCE1");
        assert_eq!(out_a, out_b);
        assert!(out_a.starts_with("monitor-"));
        assert_eq!(out_a.len(), 72);

        let ep = local_endpoint_id("device-000-local", &out_a);
        assert!(ep.starts_with("tile-"));
        assert_eq!(ep.len(), 69);
        assert_eq!(
            format_display_label(r"\\.\DISPLAY1", "DELL U2723QE"),
            "DISPLAY1 · DELL U2723QE"
        );
        assert_eq!(format_display_label(r"\\.\DISPLAY2", ""), "DISPLAY2");
    }

    #[test]
    fn sync_local_host_displays_is_idempotent_and_preserves_layout_referenced_outputs() {
        let dir =
            std::env::temp_dir().join(format!("loom-wall-local-disp-{}", uuid::Uuid::new_v4()));
        let store = WallStore::open(&dir).expect("open store");
        let out1 = LocalDisplayOutput {
            output_id: output_identity("disp-1"),
            name: "DISPLAY1".to_owned(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            is_primary: true,
        };
        let out2 = LocalDisplayOutput {
            output_id: output_identity("disp-2"),
            name: "DISPLAY2".to_owned(),
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
            is_primary: false,
        };

        assert!(store
            .sync_local_host_displays(&[out1.clone(), out2.clone()])
            .unwrap());
        let snap1 = store.snapshot(None).unwrap();
        assert_eq!(snap1.revision, 1);
        assert_eq!(snap1.endpoints.len(), 2);
        assert!(snap1.endpoints.iter().all(|ep| ep.online));

        // Unchanged second probe performs no commit or revision bump.
        assert!(!store
            .sync_local_host_displays(&[out1.clone(), out2.clone()])
            .unwrap());
        assert_eq!(store.snapshot(None).unwrap().revision, 1);

        // Reference out1 in a saved layout, then unplug both out1 and out2.
        let ep1_id = local_endpoint_id(LOCAL_HOST_DEVICE_ID, &out1.output_id);
        let layout = WallLayout {
            protocol_version: WALL_PROTOCOL_VERSION.to_owned(),
            wall_id: "vhw-1".to_owned(),
            name: Some("Screen 1".to_owned()),
            color: Some("#f59e0b".to_owned()),
            revision: 2,
            bounds: WallRect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            tiles: vec![WallTile {
                tile_id: "t1".to_owned(),
                endpoint_id: ep1_id.clone(),
                rect: WallRect {
                    x: 0.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1080.0,
                },
                crop: None,
                rotation: TileRotation::Deg0,
            }],
            placements: Vec::new(),
        };
        store.put_layout(1, layout).unwrap();

        assert!(store.sync_local_host_displays(&[]).unwrap());
        let snap2 = store.snapshot(None).unwrap();
        // Unused out2 was pruned; layout-referenced out1 remains persisted with online == false.
        assert_eq!(snap2.endpoints.len(), 1);
        assert_eq!(snap2.endpoints[0].endpoint.endpoint_id, ep1_id);
        assert!(!snap2.endpoints[0].online);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_display_enumeration_preserves_thread_dpi_context() {
        use std::ffi::c_void;
        #[link(name = "user32")]
        extern "system" {
            fn GetThreadDpiAwarenessContext() -> *mut c_void;
            fn AreDpiAwarenessContextsEqual(a: *mut c_void, b: *mut c_void) -> i32;
        }
        let before = unsafe { GetThreadDpiAwarenessContext() };
        let _ = enumerate_local_displays();
        let after = unsafe { GetThreadDpiAwarenessContext() };
        assert_ne!(unsafe { AreDpiAwarenessContextsEqual(before, after) }, 0);
    }
}
