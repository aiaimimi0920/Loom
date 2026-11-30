//! Unit tests for Loom's Otter-aligned tray menu model, geometry, and GDI resources.

use super::model::{
    build_tray_menu, hit_test_row, place_submenu_popup, place_tray_root_popup, row_columns,
    row_height_for_dpi, scaled, PixelRect, TrayAction, TrayLanguage,
};
use super::{current_tray_language, read_loom_persisted_tray_language, store_tray_language};

#[test]
fn tray_language_normalizes_persisted_and_regional_tags() {
    for (input, expected) in [
        (None, TrayLanguage::English),
        (Some(""), TrayLanguage::English),
        (Some("en"), TrayLanguage::English),
        (Some("en-US"), TrayLanguage::English),
        (Some("zh-Hans"), TrayLanguage::SimplifiedChinese),
        (Some("zh-CN"), TrayLanguage::SimplifiedChinese),
        (Some("zh_cn"), TrayLanguage::SimplifiedChinese),
        (Some("zh"), TrayLanguage::SimplifiedChinese),
        (Some("fr"), TrayLanguage::English),
    ] {
        assert_eq!(TrayLanguage::from_persisted(input), expected);
    }
}

#[test]
fn tray_menu_matches_otter_separatorless_structure_and_radio_autonyms() {
    for language in [TrayLanguage::English, TrayLanguage::SimplifiedChinese] {
        let tree = build_tray_menu(language);
        assert_eq!(tree.len(), 8);
        assert!(tree.iter().all(|item| item.enabled));
        assert_eq!(tree[0].action, Some(TrayAction::OpenLoom));
        assert_eq!(tree[1].action, Some(TrayAction::NavigateSection("mcp")));
        assert_eq!(
            tree[2].action,
            Some(TrayAction::NavigateSection("registry"))
        );
        assert_eq!(
            tree[3].action,
            Some(TrayAction::NavigateSection("otter-bridge"))
        );
        assert_eq!(tree[4].action, Some(TrayAction::NavigateSection("devices")));
        assert_eq!(tree[5].action, None);
        assert_eq!(
            tree[6].action,
            Some(TrayAction::NavigateSection("settings"))
        );
        assert_eq!(tree[7].action, Some(TrayAction::Exit));

        let children = tree[5].children.as_ref().expect("language submenu");
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].label, "English");
        assert_eq!(children[1].label, "简体中文");
        assert_eq!(children[0].checked, language == TrayLanguage::English);
        assert_eq!(children[0].radio, language == TrayLanguage::English);
        assert_eq!(
            children[1].checked,
            language == TrayLanguage::SimplifiedChinese
        );
        assert_eq!(
            children[1].radio,
            language == TrayLanguage::SimplifiedChinese
        );
    }
    assert_eq!(TrayLanguage::English.tooltip(), "Loom · Click to restore");
    assert_eq!(TrayLanguage::SimplifiedChinese.tooltip(), "Loom · 点击恢复");
}

#[test]
fn row_columns_stay_ordered_and_bounded_across_scales_and_narrow_widths() {
    for dpi in [96, 120, 144, 192, 288] {
        let height = row_height_for_dpi(dpi);
        assert_eq!(height, scaled(28, dpi));
        for width in [1, 10, 40, 120, 220, 320, 640] {
            let row = PixelRect {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            let cols = row_columns(row, dpi);
            for segment in [cols.mark, cols.label, cols.arrow] {
                assert!(segment.left >= 0);
                assert!(segment.left <= segment.right);
                assert!(segment.right <= width);
            }
            assert!(cols.mark.right <= cols.label.left);
            assert!(cols.label.right <= cols.arrow.left);
        }
    }
}

#[test]
fn popup_placement_clamps_to_work_area_and_flips_on_right_or_top_edges() {
    let work = PixelRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };
    // Bottom-right system tray: opens upward and flips left when near right edge.
    let root = place_tray_root_popup(1880, 1032, 220, 224, work);
    assert_eq!(
        root,
        PixelRect {
            left: 1660,
            top: 808,
            right: 1880,
            bottom: 1032
        }
    );

    // Top-docked taskbar: opens downward inside work area.
    let top_work = PixelRect {
        left: 0,
        top: 48,
        right: 1920,
        bottom: 1080,
    };
    let top_root = place_tray_root_popup(1500, 48, 220, 224, top_work);
    assert_eq!(top_root.top, 48);
    assert_eq!(top_root.left, 1500);

    // Submenu flips to left side of parent when right edge overflows, including negative monitors.
    let left_monitor = PixelRect {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    let parent_row = PixelRect {
        left: -240,
        top: 880,
        right: -20,
        bottom: 908,
    };
    let sub = place_submenu_popup(parent_row, 164, 56, left_monitor);
    assert_eq!(sub.right, -240);
    assert_eq!(sub.left, -404);
    assert_eq!(sub.top, 880);
    assert_eq!(hit_test_row(sub, 28, 2, -300, 890), Some(0));
    assert_eq!(hit_test_row(sub, 28, 2, -300, 920), Some(1));
    assert_eq!(hit_test_row(sub, 28, 2, -10, 890), None);
}

#[test]
fn persisted_tray_language_reads_daemon_settings_and_syncs_atomic_state() {
    let _guard = crate::runtime::tests::ENV_LOCK.lock().expect("env lock");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("loom-tray-language-{}-{nanos}", std::process::id()));
    let settings_dir = root.join("settings");
    std::fs::create_dir_all(&settings_dir).expect("settings dir");
    std::fs::write(
        settings_dir.join("settings.json"),
        br#"{"general":{"language":"zh-Hans","minimize_to_tray":true}}"#,
    )
    .expect("write settings");
    let previous = std::env::var("LOOM_CONTROL_PLANE_ROOT").ok();
    std::env::set_var("LOOM_CONTROL_PLANE_ROOT", &root);

    assert_eq!(
        read_loom_persisted_tray_language(),
        TrayLanguage::SimplifiedChinese
    );
    store_tray_language(Some("zh-Hans"));
    assert_eq!(current_tray_language(), TrayLanguage::SimplifiedChinese);
    store_tray_language(Some("en"));
    assert_eq!(current_tray_language(), TrayLanguage::English);

    match previous {
        Some(value) => std::env::set_var("LOOM_CONTROL_PLANE_ROOT", value),
        None => std::env::remove_var("LOOM_CONTROL_PLANE_ROOT"),
    }
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(target_os = "windows")]
#[test]
fn owned_font_follows_dpi_and_releases_gdi_handle_on_drop() {
    use super::win32_paint::OwnedFont;
    use windows_sys::Win32::Graphics::Gdi::{GetObjectW, LOGFONTW};

    for dpi in [96, 144, 192] {
        let font = OwnedFont::new(dpi).expect("create tray font");
        let handle = font.raw();
        let mut descriptor: LOGFONTW = unsafe { std::mem::zeroed() };
        let read = unsafe {
            GetObjectW(
                handle,
                std::mem::size_of::<LOGFONTW>() as i32,
                (&mut descriptor as *mut LOGFONTW).cast(),
            )
        };
        assert!(read > 0);
        assert_eq!(descriptor.lfHeight, -scaled(13, dpi));
        drop(font);
        let after_drop = unsafe {
            GetObjectW(
                handle,
                std::mem::size_of::<LOGFONTW>() as i32,
                (&mut descriptor as *mut LOGFONTW).cast(),
            )
        };
        assert_eq!(after_drop, 0);
    }
}
