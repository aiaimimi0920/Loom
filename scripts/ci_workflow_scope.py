"""Classify optional Windows packaging and PR CodeQL work from a complete Git diff."""

import json
import os
from pathlib import PurePosixPath
import re
import subprocess
import sys


LANGUAGES = ("javascript-typescript", "rust", "actions")
ROOT_DOCS = {"README.md", "CONTRIBUTING.md", "AGENTS.md"}
RELEASE_DOCS = {
    "docs/GITHUB_RELEASE_BODY.md", "docs/plugin-development.md",
    "docs/plugin-security.md", "docs/release-provenance.md",
}
PLUGIN_INPUTS = (
    "framework-packages/", "crates/loom_mcp/", "crates/loom_process/",
    "crates/loom_local_channel/", "crates/loom_capability_runtime/",
    "crates/loom_plugin_security/", "crates/loom_tool_registry/",
    "apps/daemon/src/runtime/mcp", "apps/daemon/src/runtime/route_dispatch/mcp",
    "apps/daemon/src/runtime/art", "apps/daemon/src/runtime/surface",
    "protocol/", "sdk/", "capability-packages/", "art-packages/", "mcp-server-packages/",
)
CANDIDATE_INPUTS = (
    ".github/", ".config/", ".cargo/", "scripts/", "native/", "security/",
    "resources/", "apps/desktop/src-tauri/",
    # The managed model process is part of the installed daemon's native lifecycle.
    "apps/daemon/src/ai_models/process",
)
SHARED_INPUTS = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain"}
JS_SUFFIXES = {".js", ".cjs", ".mjs", ".ts", ".cts", ".mts", ".jsx", ".tsx"}


def is_docs(path):
    return path in ROOT_DOCS or (
        path.startswith("docs/") and path.endswith(".md") and path not in RELEASE_DOCS
    )


def codeql_languages(paths):
    if not paths:
        return LANGUAGES
    selected = set()
    for path in paths:
        if is_docs(path):
            continue
        suffix = PurePosixPath(path).suffix
        if path.startswith(("apps/", "crates/", "framework-packages/")) and suffix == ".rs":
            selected.add("rust")
        elif path.startswith("apps/desktop/") and suffix in JS_SUFFIXES:
            selected.add("javascript-typescript")
        else:
            # Manifests, workflows, scripts, renames into unrecognized paths, and
            # shared inputs may change more than one extractor's effective scope.
            return LANGUAGES
    return tuple(lang for lang in LANGUAGES if lang in selected)


def candidate_scope(paths):
    if not paths:
        return True, True
    candidate = False
    extended = False
    for path in paths:
        if is_docs(path):
            continue
        if path in SHARED_INPUTS or path.startswith(PLUGIN_INPUTS):
            candidate = extended = True
        elif path.startswith(CANDIDATE_INPUTS) or path in RELEASE_DOCS:
            candidate = True
            if path.startswith((".github/", ".cargo/", "scripts/")):
                # Scripts and workflow changes can affect transitively loaded fixtures.
                extended = True
        elif path.startswith(("apps/", "crates/")) and PurePosixPath(path).suffix in JS_SUFFIXES | {".rs", ".css"}:
            continue
        else:
            candidate = extended = True
    return candidate, extended


def changed_paths():
    event = os.environ.get("GITHUB_EVENT_NAME")
    head = os.environ.get("GITHUB_SHA", "")
    base = os.environ.get("BASE_SHA" if event == "pull_request" else "BEFORE_SHA", "")
    if event not in {"pull_request", "push"} or not all(
        re.fullmatch(r"[a-f0-9]{40}", sha) and sha != "0" * 40 for sha in (head, base)
    ):
        return []
    rev = f"{base}...{head}" if event == "pull_request" else f"{base}..{head}"
    data = subprocess.check_output(
        ["git", "--no-optional-locks", "diff", "--no-renames", "--name-only", "-z",
         "--end-of-options", rev, "--"]
    )
    return [entry.decode("utf-8") for entry in data.split(b"\0") if entry]


def main(mode):
    if mode not in {"codeql", "candidate"}:
        raise ValueError(f"Unknown workflow scope: {mode}")
    try:
        paths = changed_paths()
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"Workflow scope falling back to full: {error}", file=sys.stderr)
        paths = []
    if mode == "codeql":
        langs = codeql_languages(paths) if os.environ.get("GITHUB_EVENT_NAME") == "pull_request" else LANGUAGES
        outputs = {"languages": json.dumps(langs, separators=(",", ":"))}
    else:
        candidate, extended = candidate_scope(paths)
        outputs = {"candidate": str(candidate).lower(), "extended": str(extended).lower()}
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as handle:
        for key, value in outputs.items():
            print(f"{key}={value}")
            handle.write(f"{key}={value}\n")


if __name__ == "__main__":
    main(sys.argv[1])
