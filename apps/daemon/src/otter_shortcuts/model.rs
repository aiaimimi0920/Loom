//! Canonical, bounded device policy; Loom stores only ephemeral reports and one-shot requests.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub const PROTOCOL: &str = "neuro.otter.shortcuts.v1";
pub const MAX: u64 = (1 << 53) - 1;
pub type Failure = (u16, &'static str);
pub type Checked<T> = Result<T, Failure>;
pub const INVALID: Failure = (400, "shortcut_input_invalid");
pub fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub bindings: Vec<Binding>,
    pub fullscreen: Fullscreen,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fullscreen {
    enabled: bool,
    scope: Scope,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Scope {
    GamesOnly,
    AllFullscreen,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    action: String,
    #[serde(deserialize_with = "Option::deserialize")]
    chord: Option<Chord>,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Ord, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct Chord {
    key: u8,
    modifiers: u8,
}
const GLOBAL: &[(&str, u8)] = &[
    ("capture.region", b'1'),
    ("capture.live", b'2'),
    ("capture.scroll", b'3'),
    ("capture.delay", 0),
    ("pin.restore-input", 0),
    ("shortcuts.toggle", 0),
    // The implicit Ctrl+Shift+1 yields to any explicit global override.
    // Explicit freeze bindings still use normal global conflict validation.
    ("capture.freeze", 0),
];
const CANVAS: &[(&str, u8)] = &[
    ("tool.pan", b'V'),
    ("tool.select", b'S'),
    ("tool.brush", b'B'),
    ("tool.line", b'L'),
    ("tool.bezier", b'K'),
    ("tool.paintbrush", b'J'),
    ("tool.text", b'X'),
    ("tool.serial", b'N'),
    ("tool.mosaic", b'M'),
    ("tool.blur", b'G'),
    ("tool.eraser", b'W'),
    ("tool.rectangle", b'R'),
    ("tool.ellipse", b'E'),
    ("tool.triangle", b'T'),
    ("tool.polygon", b'P'),
    ("tool.spot.rect", 0),
    ("tool.spot.round", 0),
    ("tool.spot.ellipse", 0),
    ("tool.magnifier", 0),
];
impl Policy {
    pub fn validate(&self) -> Checked<()> {
        if self.bindings.len() > GLOBAL.len() + CANVAS.len() {
            return Err(INVALID);
        }
        let mut seen = BTreeSet::new();
        for b in &self.bindings {
            let global = GLOBAL.iter().any(|(id, _)| *id == b.action);
            if !seen.insert(&b.action) || !global && !CANVAS.iter().any(|(id, _)| *id == b.action) {
                return Err(INVALID);
            }
            if let Some(Chord { key, modifiers: m }) = b.chord {
                let f = (0x70..=0x7a).contains(&key);
                if m > 7
                    || !(f || key.is_ascii_digit() || key.is_ascii_uppercase())
                    || (key == 0x73 && m & 1 != 0)
                    || (global && m & 3 == 0 && !f)
                    || (!global
                        && (m & 1 != 0
                            || key == 0x73
                            || (m == 4 && key == b'1')
                            || if m & 2 != 0 {
                                b"ACDEHOSVXYZ".contains(&key)
                            } else {
                                b"CDFOQ".contains(&key)
                            }))
                {
                    return Err(INVALID);
                }
            }
        }
        for (actions, modifiers) in [(GLOBAL, 2), (CANVAS, 0)] {
            let mut keys = BTreeSet::new();
            for (id, key) in actions {
                let chord = self.bindings.iter().find(|b| b.action == *id).map_or(
                    (*key != 0).then_some(Chord {
                        key: *key,
                        modifiers,
                    }),
                    |b| b.chord,
                );
                if chord.is_some_and(|c| !keys.insert(c)) {
                    return Err((409, "shortcut_conflict"));
                }
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Intent {
    pub request_id: String,
    pub receiver_generation: String,
    pub expected_revision: u64,
    pub policy: Policy,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Outcome {
    pub request_id: String,
    pub status: String,
    pub code: String,
    pub applied_revision: Option<u64>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    pub protocol: String,
    pub receiver_id: String,
    pub receiver_generation: Option<String>,
    pub revision: u64,
    pub policy: Policy,
    pub enabled: bool,
    pub suppressed: bool,
    pub registered: [bool; 6],
    pub result: Option<Outcome>,
}
