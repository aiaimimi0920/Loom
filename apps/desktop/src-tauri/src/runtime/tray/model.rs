//! Platform-agnostic tray menu model, localization, DPI scaling, and work-area geometry.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayLanguage {
    English,
    SimplifiedChinese,
}

impl TrayLanguage {
    pub(crate) fn from_persisted(raw: Option<&str>) -> Self {
        let Some(trimmed) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::English;
        };
        if trimmed == "zh-Hans" {
            return Self::SimplifiedChinese;
        }
        if trimmed == "en" {
            return Self::English;
        }
        let normalized = trimmed.replace('_', "-").to_ascii_lowercase();
        if normalized == "zh" || normalized == "zh-cn" || normalized.starts_with("zh-hans") {
            Self::SimplifiedChinese
        } else {
            Self::English
        }
    }

    pub(crate) const fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::SimplifiedChinese,
            _ => Self::English,
        }
    }

    pub(crate) const fn as_u8(self) -> u8 {
        match self {
            Self::English => 0,
            Self::SimplifiedChinese => 1,
        }
    }

    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::SimplifiedChinese => "zh-Hans",
        }
    }

    pub(crate) const fn autonym(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::SimplifiedChinese => "简体中文",
        }
    }

    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::English => "Loom · Click to restore",
            Self::SimplifiedChinese => "Loom · 点击恢复",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayAction {
    OpenLoom,
    NavigateSection(&'static str),
    SetLanguage(TrayLanguage),
    Exit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrayMenuItem {
    pub label: &'static str,
    pub enabled: bool,
    pub checked: bool,
    pub radio: bool,
    pub action: Option<TrayAction>,
    pub children: Option<Vec<TrayMenuItem>>,
}

impl TrayMenuItem {
    const fn action(label: &'static str, action: TrayAction) -> Self {
        Self {
            label,
            enabled: true,
            checked: false,
            radio: false,
            action: Some(action),
            children: None,
        }
    }
}

pub(crate) fn build_tray_menu(language: TrayLanguage) -> Vec<TrayMenuItem> {
    let language_children = [TrayLanguage::English, TrayLanguage::SimplifiedChinese]
        .into_iter()
        .map(|candidate| TrayMenuItem {
            label: candidate.autonym(),
            enabled: true,
            checked: candidate == language,
            radio: candidate == language,
            action: Some(TrayAction::SetLanguage(candidate)),
            children: None,
        })
        .collect();

    let (open_label, otter_sync_label, devices_label, language_label, settings_label, exit_label) =
        match language {
            TrayLanguage::English => (
                "Open Loom",
                "Otter Sync",
                "Devices",
                "Language",
                "Settings",
                "Exit",
            ),
            TrayLanguage::SimplifiedChinese => {
                ("打开 Loom", "Otter 同步", "设备", "语言", "设置", "退出")
            }
        };

    vec![
        TrayMenuItem::action(open_label, TrayAction::OpenLoom),
        TrayMenuItem::action("MCP", TrayAction::NavigateSection("mcp")),
        TrayMenuItem::action("Art", TrayAction::NavigateSection("registry")),
        TrayMenuItem::action(
            otter_sync_label,
            TrayAction::NavigateSection("otter-bridge"),
        ),
        TrayMenuItem::action(devices_label, TrayAction::NavigateSection("devices")),
        TrayMenuItem {
            label: language_label,
            enabled: true,
            checked: false,
            radio: false,
            action: None,
            children: Some(language_children),
        },
        TrayMenuItem::action(settings_label, TrayAction::NavigateSection("settings")),
        TrayMenuItem::action(exit_label, TrayAction::Exit),
    ]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub(crate) const fn width(self) -> i32 {
        self.right - self.left
    }

    pub(crate) const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub(crate) const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowColumns {
    pub mark: PixelRect,
    pub label: PixelRect,
    pub arrow: PixelRect,
}

pub(crate) fn scaled(value: i32, dpi: u32) -> i32 {
    ((i64::from(value) * i64::from(dpi.clamp(48, 768)) + 48) / 96) as i32
}

pub(crate) fn row_height_for_dpi(dpi: u32) -> i32 {
    scaled(28, dpi).max(1)
}

pub(crate) fn row_columns(row: PixelRect, dpi: u32) -> RowColumns {
    let padding = scaled(8, dpi).min((row.right - row.left).max(0) / 2);
    let left = row.left + padding;
    let right = row.right - padding;
    let mark = PixelRect {
        left,
        right: (left + scaled(22, dpi)).min(right),
        ..row
    };
    let arrow = PixelRect {
        left: (right - scaled(18, dpi)).max(mark.right),
        right,
        ..row
    };
    let label = PixelRect {
        left: mark.right,
        right: arrow.left.max(mark.right),
        ..row
    };
    RowColumns { mark, label, arrow }
}

pub(crate) fn hit_test_row(
    bounds: PixelRect,
    row_height: i32,
    count: usize,
    screen_x: i32,
    screen_y: i32,
) -> Option<usize> {
    if row_height <= 0 || !bounds.contains(screen_x, screen_y) {
        return None;
    }
    let index = ((screen_y - bounds.top) / row_height) as usize;
    (index < count).then_some(index)
}

pub(crate) fn place_tray_root_popup(
    anchor_x: i32,
    anchor_y: i32,
    width: i32,
    height: i32,
    work: PixelRect,
) -> PixelRect {
    let clamped_w = width.max(1).min((work.right - work.left).max(1));
    let clamped_h = height.max(1).min((work.bottom - work.top).max(1));
    let raw_left = if i64::from(anchor_x) + i64::from(clamped_w) <= i64::from(work.right) {
        i64::from(anchor_x)
    } else {
        i64::from(anchor_x) - i64::from(clamped_w)
    };
    let raw_top = if i64::from(anchor_y) - i64::from(clamped_h) >= i64::from(work.top) {
        i64::from(anchor_y) - i64::from(clamped_h)
    } else {
        i64::from(anchor_y)
    };
    let max_left = i64::from(work.right) - i64::from(clamped_w);
    let max_top = i64::from(work.bottom) - i64::from(clamped_h);
    let left = raw_left.clamp(i64::from(work.left), max_left.max(i64::from(work.left))) as i32;
    let top = raw_top.clamp(i64::from(work.top), max_top.max(i64::from(work.top))) as i32;
    PixelRect {
        left,
        top,
        right: left + clamped_w,
        bottom: top + clamped_h,
    }
}

pub(crate) fn place_submenu_popup(
    parent_row: PixelRect,
    width: i32,
    height: i32,
    work: PixelRect,
) -> PixelRect {
    let clamped_w = width.max(1).min((work.right - work.left).max(1));
    let clamped_h = height.max(1).min((work.bottom - work.top).max(1));
    let raw_left = if i64::from(parent_row.right) + i64::from(clamped_w) <= i64::from(work.right) {
        i64::from(parent_row.right)
    } else {
        i64::from(parent_row.left) - i64::from(clamped_w)
    };
    let max_left = i64::from(work.right) - i64::from(clamped_w);
    let max_top = i64::from(work.bottom) - i64::from(clamped_h);
    let left = raw_left.clamp(i64::from(work.left), max_left.max(i64::from(work.left))) as i32;
    let top = i64::from(parent_row.top).clamp(i64::from(work.top), max_top.max(i64::from(work.top)))
        as i32;
    PixelRect {
        left,
        top,
        right: left + clamped_w,
        bottom: top + clamped_h,
    }
}
