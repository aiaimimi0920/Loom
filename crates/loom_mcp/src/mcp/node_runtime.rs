//! The JavaScript entry convention is shared by package verification and process launch.
use std::path::{Path, PathBuf};

pub(crate) fn is_javascript_entry(script: &Path) -> bool {
    script
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["js", "mjs", "cjs"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

pub(crate) fn bundled_candidates(script: &Path, windows: bool) -> Vec<PathBuf> {
    let Some(parent) = script.parent() else {
        return vec![];
    };
    if windows {
        vec![parent.join("node/node.exe")]
    } else {
        vec![parent.join("node/bin/node"), parent.join("node/node")]
    }
}

pub(super) fn program(script: &Path, packaged: bool, verified_node: Option<&Path>) -> String {
    let windows = cfg!(windows);
    if let Some(node) = verified_node {
        return node.display().to_string();
    }
    if !packaged {
        if let Some(node) = bundled_candidates(script, windows)
            .into_iter()
            .find(|candidate| candidate.is_file())
        {
            return node.display().to_string();
        }
    }
    if windows { "node.exe" } else { "node" }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_candidates_are_platform_specific() {
        let script = Path::new("runtime").join("server.mjs");
        let node = script.parent().unwrap().join("node");
        assert_eq!(bundled_candidates(&script, true), [node.join("node.exe")]);
        assert_eq!(
            bundled_candidates(&script, false),
            [node.join("bin").join("node"), node.join("node")]
        );
    }
}
