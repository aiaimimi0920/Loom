"""Classify Git diffs into skip / slim / full CI test tiers for Loom."""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

RELEASE_TAG_RE = re.compile(r"^V(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")

BASE_SLIM_CLAUSES = [
    "package(loom_core)",
    "package(loom_protocol)",
    "package(loom_security)",
    "package(loom_plugin_security)",
]

# Start with executable leaves and UI sources; do not infer safety from a directory's
# existing test filter. Shared libraries and non-source inputs keep workspace builds.
SCOPED_SLIM_SOURCES = (
    ("apps/art-store/src/", {".rs"}),
    ("apps/cli/src/", {".rs"}),
    ("apps/desktop/src/", {".ts", ".tsx", ".css"}),
)
SLIM_PACKAGE_CLAUSE = re.compile(r"package\(([a-zA-Z0-9_-]+)\)")
SLIM_FILTERED_PACKAGE_CLAUSE = re.compile(r"\(package\(([a-zA-Z0-9_-]+)\) & test\(/[^/]+/\)\)")
SLIM_BINARY_OWNERS = {"binary(daemon_cli_contract)": "loom-daemon"}

# Paths whose edits stay inside documentation/prose and are fully covered by fast static contracts.
DOC_EXACT = {"README.md", "CONTRIBUTING.md", "AGENTS.md"}
RELEASE_DOCS = {
    "docs/GITHUB_RELEASE_BODY.md", "docs/plugin-development.md",
    "docs/plugin-security.md", "docs/release-provenance.md",
}

# Shared or build/CI/security paths that always escalate to the full 100% workspace suite.
FULL_PREFIXES = (
    ".github/",
    ".config/",
    "scripts/",
    "protocol/",
    "security/",
    "sdk/",
    "capability-packages/",
    "art-packages/",
    "mcp-server-packages/",
    "resources/",
    "crates/loom_core/",
    "crates/loom_protocol/",
    "crates/loom_security/",
    "crates/loom_plugin_security/",
    "crates/loom_local_channel/",
)
FULL_EXACT = {"Cargo.toml", "Cargo.lock", "Dockerfile", ".dockerignore"}

LEAF_CRATE_CLAUSES = {
    "apps/cli/": ["package(loom-cli)", "binary(daemon_cli_contract)"],
    "apps/art-store/": ["package(loom-art-store)"],
    "apps/plugin-cli/": ["package(loom-plugin-cli)", "package(loom_tool_registry)"],
    "crates/loom_durable/": ["package(loom_durable)", "package(loom-daemon) & test(/run|durable/)"],
    "crates/loom_embedded_ui/": ["package(loom_embedded_ui)", "package(loom-daemon) & test(/management_ui/)"],
    "crates/loom_gateway/": ["package(loom_gateway)", "package(loom-daemon) & test(/ai_gateway|gateway|ai_models::images/)"],
    "crates/loom_local_data/": ["package(loom_local_data)", "package(loom-daemon) & test(/connection_profile|local_data/)"],
    "crates/loom_configuration/": ["package(loom_configuration)", "package(loom-daemon) & test(/companion|configuration/)"],
    "crates/loom_mcp/": ["package(loom_mcp)", "package(loom_tool_registry)", "package(loom-daemon) & test(/mcp/)"],
    "crates/loom_workflow_store/": ["package(loom_workflow_store)", "package(loom_workflow_runtime)"],
    "crates/loom_workflow_runtime/": ["package(loom_workflow_runtime)", "package(loom-daemon) & test(/workflow|relay/)"],
    "crates/loom_tool_registry/": ["package(loom_tool_registry)", "package(loom-plugin-cli)"],
    "crates/loom_otter_bridge/": ["package(loom_otter_bridge)", "package(loom-daemon) & test(/otter|bridge/)"],
    "crates/loom_native_image/": ["package(loom_native_image)", "package(loom_image_io)"],
    "crates/loom_shared_image/": ["package(loom_shared_image)", "package(loom-daemon) & test(/shared_image|otter/)"],
    "crates/loom_image_io/": ["package(loom_image_io)", "package(loom_native_image)"],
    "crates/loom_projection/": ["package(loom_projection)", "package(loom-daemon) & test(/projection/)"],
    "crates/loom_process/": ["package(loom_process)", "package(loom_tool_registry)", "package(loom_mcp)"],
    "crates/loom_perf/": ["package(loom_perf)"],
    "crates/loom_capability_runtime/": [
        "package(loom_capability_runtime)",
        "package(loom-daemon) & test(/capability/)",
    ],
}

DAEMON_DOMAIN_PATTERNS = (
    (
        (
            "apps/daemon/src/otter_canvas/",
            "apps/daemon/src/runtime/otter_canvas",
            "apps/daemon/src/runtime/otter_live_",
            "apps/daemon/src/runtime/canvas_",
            "apps/daemon/src/tests/otter_canvas_",
            "apps/daemon/src/tests/otter_live_",
        ),
        "otter_canvas|otter_live|canvas|otter_chrome_wire_bitmap|partially_occluded_cyan_wire",
    ),
    (
        (
            "apps/daemon/src/otter_locale/",
            "apps/daemon/src/otter_shortcuts/",
            "apps/daemon/src/otter_sync",
            "apps/daemon/src/terminal_relay",
        ),
        "otter_locale|otter_shortcut|otter_sync|relay|m4_outbound_mcp",
    ),
    (
        (
            "apps/daemon/src/surface_",
            "apps/daemon/src/runtime/surface_",
        ),
        "surface",
    ),
    (
        (
            "apps/daemon/src/projection",
            "apps/daemon/src/offline_peers/",
            "apps/daemon/src/runtime/projection_",
            "apps/daemon/src/tests/projection_",
            "apps/daemon/src/tests/offline_",
        ),
        "projection|offline_|wall",
    ),
    (
        (
            "apps/daemon/src/wall_store/",
            "apps/daemon/src/runtime/wall_",
            "apps/daemon/src/lan_http_wall",
            "apps/daemon/src/tests/wall_",
            "apps/daemon/src/tests/tile_",
        ),
        "wall|tile_",
    ),
    (
        (
            "apps/daemon/src/runtime/live_",
            "apps/daemon/src/lan_http_live",
            "apps/daemon/src/tests/live_",
        ),
        "live_|tile_live",
    ),
    (
        (
            "apps/daemon/src/naccount/",
            "apps/daemon/src/account_login",
            "apps/daemon/src/connected_users",
            "apps/daemon/src/hosted_accounts/",
            "apps/daemon/src/cloud_relay",
            "apps/daemon/src/mcp_share",
            "apps/daemon/src/runtime/mcp_",
            "apps/daemon/src/runtime/settings_mcp_",
            "apps/daemon/src/asset_library/",
            "apps/daemon/src/runtime/asset_library_",
            "apps/daemon/src/runtime/unified_store_",
            "apps/daemon/src/runtime/art_store_",
            "apps/daemon/src/runtime/publisher_",
        ),
        "account_login|hosted_account|connected_user|asset_library|unified_store|cloud_|mcp|m4_outbound_mcp|publisher",
    ),
    (
        (
            "apps/daemon/src/ai_gateway",
            "apps/daemon/src/runtime/ai_gateway_",
        ),
        "ai_gateway|gateway|ai_models::images",
    ),
    (
        (
            "apps/daemon/src/runtime/management_ui_",
            "apps/daemon/src/tests/management_ui_",
        ),
        "management_ui",
    ),
    (
        (
            "apps/daemon/src/local_art/",
            "apps/daemon/src/runtime/otter_art_",
            "apps/daemon/src/tests/local_art_",
        ),
        "local_art|otter_bridge",
    ),
    (
        (
            "apps/daemon/src/lan_http",
            "apps/daemon/src/lan_listener",
            "apps/daemon/src/connection_discovery",
            "apps/daemon/src/connection_policy",
            "apps/daemon/src/runtime/device_",
            "apps/daemon/src/runtime/otter_connection",
        ),
        "device_|otter_connection|lan_|m4_outbound_mcp|live_media_device",
    ),
)


def normalize_path(raw):
    text = raw.lstrip("\ufeff").replace("\\", "/")
    while text.startswith("./"):
        text = text[2:]
    return text.lstrip("/")


def is_documentation(path):
    if path in DOC_EXACT:
        return True
    if path.startswith("docs/") and path.endswith(".md") and path not in RELEASE_DOCS:
        return True
    return False


def parse_semver_tag(tag):
    match = RELEASE_TAG_RE.fullmatch(tag.strip())
    if not match:
        return None
    return tuple(int(part) for part in match.groups())


def release_ordinal(tag, existing_tags):
    target = parse_semver_tag(tag)
    if target is None:
        raise ValueError(f"Invalid Loom release tag: {tag}")
    versions = {target}
    for item in existing_tags:
        parsed = parse_semver_tag(item)
        if parsed is not None:
            versions.add(parsed)
    ordered = sorted(versions)
    ordinal = ordered.index(target) + 1
    return ordinal, (ordinal % 5 == 0)


def scoped_slim_packages(paths, clauses):
    sources = [path for path in paths if not is_documentation(path)]
    if not sources or not all(
        any(path.startswith(prefix) and Path(path).suffix in extensions
            for prefix, extensions in SCOPED_SLIM_SOURCES)
        for path in sources
    ):
        return []

    packages = set()
    for clause in clauses:
        owner = SLIM_BINARY_OWNERS.get(clause)
        match = SLIM_PACKAGE_CLAUSE.fullmatch(clause) or SLIM_FILTERED_PACKAGE_CLAUSE.fullmatch(clause)
        if owner is None and match is None:
            return []  # A new filter shape must not silently drop a test target.
        packages.add(owner if owner is not None else match[1])
    return sorted(packages)


def classify_paths(raw_paths, force_full=False, release_tag="", existing_tags=()):
    paths = [normalize_path(p) for p in raw_paths if normalize_path(p)]
    milestone = False
    ordinal = None
    if release_tag:
        ordinal, milestone = release_ordinal(release_tag, existing_tags)
    if force_full:
        return full_plan("manual-force-full", ordinal, milestone)
    if milestone:
        return full_plan(f"fifth-release-milestone(#{ordinal})", ordinal, milestone)
    if not paths:
        return full_plan("empty-or-unbounded-diff", ordinal, milestone)
    if all(is_documentation(p) for p in paths):
        return {
            "tier": "skip",
            "reason": "documentation-only",
            "filter": "",
            "slim_packages": [],
            "run_rust_workspace": False,
            "run_desktop_ui": False,
            "run_tauri": False,
            "run_runtime_host": False,
            "run_plugin_security": False,
            "run_plugin_sdk": False,
            "run_linux": False,
            "releaseOrdinal": ordinal,
            "milestoneRelease": milestone,
        }

    clauses = list(BASE_SLIM_CLAUSES)
    run_rust_workspace = False
    run_desktop_ui = False
    run_tauri = False
    run_runtime_host = False
    run_plugin_security = False
    run_plugin_sdk = False
    run_linux = False

    for path in paths:
        if is_documentation(path):
            continue
        if path in FULL_EXACT or path.startswith(FULL_PREFIXES):
            return full_plan(f"shared-or-build-input:{path}", ordinal, milestone)
        if path.startswith("apps/desktop/src-tauri/"):
            run_desktop_ui = True
            run_tauri = True
            run_rust_workspace = True
            clauses.append("package(loom_local_data)")
            continue
        if path.startswith("apps/desktop/"):
            run_desktop_ui = True
            run_rust_workspace = True
            clauses.extend(["package(loom_embedded_ui)", "(package(loom-daemon) & test(/management_ui/))"])
            continue
        if path.startswith("framework-packages/"):
            run_runtime_host = True
            run_rust_workspace = True
            run_plugin_security = True
            run_linux = True
            clauses.extend(["package(loom_mcp)", "package(loom_process)", "package(loom_tool_registry)"])
            continue
        matched_leaf = False
        for prefix, extra in LEAF_CRATE_CLAUSES.items():
            if path.startswith(prefix):
                matched_leaf = True
                run_rust_workspace = True
                run_linux = True
                clauses.extend(f"({item})" if "&" in item else item for item in extra)
                if prefix in {"crates/loom_tool_registry/", "crates/loom_process/", "crates/loom_mcp/", "apps/plugin-cli/"}:
                    run_plugin_security = True
                if prefix in {"crates/loom_process/", "crates/loom_mcp/"}:
                    run_runtime_host = True
                if prefix in {"apps/plugin-cli/", "crates/loom_capability_runtime/"}:
                    run_plugin_sdk = True
                break
        if matched_leaf:
            continue
        if path.startswith("apps/daemon/"):
            run_rust_workspace = True
            run_linux = True
            matched_domain = False
            for prefixes, regex in DAEMON_DOMAIN_PATTERNS:
                if path.startswith(prefixes):
                    matched_domain = True
                    clauses.append(f"(package(loom-daemon) & test(/{regex}/))")
                    break
            if not matched_domain:
                # Shared daemon routing/config/tests edited: run the entire loom-daemon package,
                # while still avoiding unrelated Tauri/clean-host VMs if untouched.
                clauses.extend(["package(loom-daemon)", "binary(daemon_cli_contract)"])
                run_plugin_sdk = True
            continue
        return full_plan(f"unclassified-path:{path}", ordinal, milestone)

    deduped = list(dict.fromkeys(clauses))
    return {
        "tier": "slim",
        "reason": "diff-scoped-slim",
        "filter": " | ".join(deduped) if run_rust_workspace else "",
        "slim_packages": scoped_slim_packages(paths, deduped) if run_rust_workspace else [],
        "run_rust_workspace": run_rust_workspace,
        "run_desktop_ui": run_desktop_ui,
        "run_tauri": run_tauri,
        "run_runtime_host": run_runtime_host,
        "run_plugin_security": run_plugin_security,
        "run_plugin_sdk": run_plugin_sdk,
        "run_linux": run_linux,
        "releaseOrdinal": ordinal,
        "milestoneRelease": milestone,
    }


def full_plan(reason, ordinal=None, milestone=False):
    return {
        "tier": "full",
        "reason": reason,
        "filter": "",
        "slim_packages": [],
        "run_rust_workspace": True,
        "run_desktop_ui": True,
        "run_tauri": True,
        "run_runtime_host": True,
        "run_plugin_security": True,
        "run_plugin_sdk": True,
        "run_linux": True,
        "releaseOrdinal": ordinal,
        "milestoneRelease": milestone,
    }


def git_changed_paths(repo_root, git_range="", local_diff=False):
    def paths(args, prefix_bytes=0):
        data = subprocess.check_output(["git", "--no-optional-locks", *args], cwd=repo_root)
        return [entry[prefix_bytes:].decode("utf-8") for entry in data.split(b"\0") if entry]

    if local_diff:
        # Report both ends of a rename (including a move from code into docs).
        return paths(["status", "--porcelain=v1", "--no-renames", "-z", "--untracked-files=all", "--"], 3)
    if not git_range:
        event = os.environ.get("GITHUB_EVENT_NAME", "")
        base_ref = os.environ.get("GITHUB_BASE_REF", "")
        before = os.environ.get("BEFORE_SHA", "")
        head = os.environ.get("GITHUB_SHA", "HEAD")
        if event == "pull_request" and base_ref:
            git_range = f"origin/{base_ref}...{head}"
        elif event == "push" and re.fullmatch(r"[0-9a-f]{40}", before) and before != "0" * 40:
            git_range = f"{before}..{head}"
        else:
            return []
    return paths(["diff", "--name-only", "-z", "--no-renames", "--end-of-options", git_range, "--"])


def git_release_tags(repo_root):
    out = subprocess.check_output(["git", "tag", "-l", "V*"], cwd=repo_root, text=True, encoding="utf-8")
    return [line.strip() for line in out.splitlines() if RELEASE_TAG_RE.fullmatch(line.strip())]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--paths-stdin", action="store_true")
    parser.add_argument("--git-range", default="")
    parser.add_argument("--local-diff", action="store_true")
    parser.add_argument("--force-full", default="")
    parser.add_argument("--release-tag", default="")
    parser.add_argument("--output-file", default=".ci-test-tier.json", type=Path)
    args = parser.parse_args(argv)

    repo_root = Path.cwd()
    force = str(args.force_full).strip().lower() in {"true", "1", "yes"}
    try:
        paths = (
            [line.strip() for line in sys.stdin.read().splitlines() if line.strip()]
            if args.paths_stdin
            else git_changed_paths(repo_root, git_range=args.git_range, local_diff=args.local_diff)
        )
        tags = git_release_tags(repo_root) if args.release_tag else ()
        plan = classify_paths(paths, force_full=force, release_tag=args.release_tag, existing_tags=tags)
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        print(f"Diff classification fallback to full ({error})", file=sys.stderr)
        plan = full_plan("diff-discovery-fallback")

    if str(args.output_file) == "-":
        print(json.dumps(plan))
        return 0
    args.output_file.write_text(json.dumps(plan, indent=2) + "\n", encoding="utf-8")
    gh_out = os.environ.get("GITHUB_OUTPUT")
    if gh_out:
        with open(gh_out, "a", encoding="utf-8") as handle:
            for key in (
                "tier",
                "reason",
                "filter",
                "slim_packages",
                "run_rust_workspace",
                "run_desktop_ui",
                "run_tauri",
                "run_runtime_host",
                "run_plugin_security",
                "run_plugin_sdk",
                "run_linux",
            ):
                val = plan[key]
                if key == "slim_packages":
                    val = " ".join(val)
                rendered = str(val).lower() if isinstance(val, bool) else str(val)
                # Git permits newlines in filenames. Do not emit a second workflow output.
                rendered = rendered.replace("\r", "\\r").replace("\n", "\\n")
                handle.write(f"{key}={rendered}\n")
    print(f"Selected Loom CI tier: {plan['tier']} ({plan['reason']})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
