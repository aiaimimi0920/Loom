"""Unit tests for scripts/ci_test_tier.py."""

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ci_test_tier as mod  # noqa: E402


class CiTestTierTests(unittest.TestCase):
    def test_docs_only_selects_skip_and_disables_heavy_lanes(self):
        plan = mod.classify_paths(["README.md", "docs/ARCHITECTURE.md", "docs/OTTER_INTEGRATION.md"])
        self.assertEqual(plan["tier"], "skip")
        self.assertFalse(plan["run_rust_workspace"])
        self.assertFalse(plan["run_desktop_ui"])
        self.assertFalse(plan["run_linux"])
        self.assertFalse(plan["run_plugin_security"])
        self.assertEqual(plan["slim_packages"], [])

    def test_release_body_or_shared_inputs_escalate_to_full(self):
        for path in [
            "docs/GITHUB_RELEASE_BODY.md",
            *mod.RELEASE_DOCS,
            "LICENSE-APACHE",
            "Cargo.toml",
            "Cargo.lock",
            ".github/workflows/ci.yml",
            "scripts/build-release.ps1",
            "protocol/schemas/extension.v1.schema.json",
            "crates/loom_core/src/lib.rs",
            "crates/loom_security/src/lib.rs",
            "unknown/new_file.txt",
        ]:
            plan = mod.classify_paths([path])
            self.assertEqual(plan["tier"], "full", f"expected full tier for {path}")
            if path == ".github/workflows/ci.yml":
                self.assertEqual(plan["reason"], "shared-or-build-input:.github/workflows/ci.yml")
            self.assertTrue(plan["run_rust_workspace"])
            self.assertTrue(plan["run_plugin_security"])
            self.assertTrue(plan["run_linux"])
            self.assertEqual(plan["slim_packages"], [])

    def test_empty_diff_or_force_full_escalates_to_full(self):
        self.assertEqual(mod.classify_paths([])["tier"], "full")
        forced = mod.classify_paths(["README.md"], force_full=True)
        self.assertEqual(forced["tier"], "full")
        self.assertEqual(forced["reason"], "manual-force-full")

    def test_otter_wire_filter_admits_the_actual_flattened_daemon_tests(self):
        path = "apps/daemon/src/tests/otter_live_chrome_curves.rs"
        source = (Path(__file__).resolve().parents[2] / path).read_text(encoding="utf-8")
        names = re.findall(r"#\[test\]\s*fn (\w+)", source)
        self.assertGreaterEqual(len(names), 2)
        for changed in [path, "apps/daemon/src/runtime/otter_live_chrome_curves.rs"]:
            filters = re.findall(r"package\(loom-daemon\) & test\(/([^/]+)/\)", mod.classify_paths([changed])["filter"])
            for name in names:
                self.assertTrue(any(re.search(f, "tests::" + name) for f in filters), name)

    def test_git_rename_to_documentation_keeps_both_paths_for_local_and_range(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                subprocess.run(["git", "-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid",
                                "-c", "commit.gpgsign=false", *args], cwd=root, check=True, capture_output=True)
            git("init")
            old, new = "旧 source.rs", "docs/新 文档.md"
            (root / old).write_text("fixture", encoding="utf-8")
            git("add", "--", old)
            git("commit", "-m", "source")
            (root / "docs").mkdir()
            git("mv", "--", old, new)
            self.assertCountEqual(mod.git_changed_paths(root, local_diff=True), [old, new])
            git("commit", "-m", "move")
            changed = mod.git_changed_paths(root, "HEAD^..HEAD")
            self.assertCountEqual(changed, [old, new])
            self.assertNotEqual(mod.classify_paths(changed)["tier"], "skip")

    def test_desktop_frontend_only_runs_ui_and_embedded_smoke_without_linux_or_plugin_matrix(self):
        plan = mod.classify_paths(["apps/desktop/src/App.tsx", "apps/desktop/src/locales/en/common.ts"])
        self.assertEqual(plan["tier"], "slim")
        self.assertTrue(plan["run_desktop_ui"])
        self.assertTrue(plan["run_rust_workspace"])
        self.assertFalse(plan["run_tauri"])
        self.assertFalse(plan["run_runtime_host"])
        self.assertFalse(plan["run_plugin_security"])
        self.assertFalse(plan["run_plugin_sdk"])
        self.assertFalse(plan["run_linux"])
        self.assertIn("package(loom_embedded_ui)", plan["filter"])
        self.assertEqual(plan["slim_packages"], [
            "loom-daemon", "loom_core", "loom_embedded_ui", "loom_plugin_security", "loom_protocol", "loom_security",
        ])

    def test_scoped_slim_uses_union_and_keeps_daemon_cli_integration_owner(self):
        plan = mod.classify_paths(["apps/cli/src/main.rs", "apps/art-store/src/main.rs", "docs/ARCHITECTURE.md"])
        self.assertIn("binary(daemon_cli_contract)", plan["filter"])
        self.assertEqual(plan["slim_packages"], [
            "loom-art-store", "loom-cli", "loom-daemon", "loom_core", "loom_plugin_security",
            "loom_protocol", "loom_security",
        ])

    def test_scoped_slim_falls_back_for_shared_other_inputs_and_new_filter_shapes(self):
        cli = "apps/cli/src/main.rs"
        for path in [
            "apps/cli/Cargo.toml",
            "apps/cli/build.rs",
            "apps/desktop/src-tauri/src/lib.rs",
            "apps/desktop/package-lock.json",
            "apps/desktop/src/images/logo.png",
            "crates/loom_perf/src/lib.rs",
            "apps/daemon/src/lan_http_wall.rs",
            "unknown.file",
        ]:
            with self.subTest(path=path):
                self.assertEqual(mod.classify_paths([cli, path])["slim_packages"], [])
        self.assertEqual(mod.scoped_slim_packages([cli], ["binary(unmapped)"]), [])
        self.assertEqual(mod.scoped_slim_packages([cli], ["all()"]), [])

    def test_daemon_domain_change_scopes_filter_and_skips_desktop_ui_and_tauri(self):
        plan = mod.classify_paths(["\ufeffapps\\daemon\\src\\otter_locale\\routes.rs"])
        self.assertEqual(plan["tier"], "slim")
        self.assertTrue(plan["run_rust_workspace"])
        self.assertTrue(plan["run_linux"])
        self.assertFalse(plan["run_desktop_ui"])
        self.assertFalse(plan["run_tauri"])
        self.assertFalse(plan["run_plugin_security"])
        self.assertIn("package(loom_core)", plan["filter"])
        self.assertIn("otter_locale", plan["filter"])

    def test_newly_mapped_daemon_domains_stay_in_slim_without_plugin_sdk_vm(self):
        cases = [
            ("apps/daemon/src/runtime/otter_live_chrome_links.rs", "otter_live"),
            ("apps/daemon/src/wall_store/layout.rs", "wall|tile_"),
            ("apps/daemon/src/runtime/live_session_routes.rs", "live_|tile_live"),
            ("apps/daemon/src/hosted_accounts/routes.rs", "hosted_account"),
            ("apps/daemon/src/asset_library/install.rs", "asset_library"),
            ("apps/daemon/src/runtime/management_ui_routes.rs", "management_ui"),
        ]
        for path, expected_token in cases:
            with self.subTest(path=path):
                plan = mod.classify_paths([path])
                self.assertEqual(plan["tier"], "slim")
                self.assertTrue(plan["run_rust_workspace"])
                self.assertFalse(plan["run_desktop_ui"])
                self.assertFalse(plan["run_tauri"])
                self.assertFalse(plan["run_plugin_sdk"])
                self.assertIn(expected_token, plan["filter"])

    def test_fifth_release_milestone_forces_full_suite(self):
        tags = ["V0.1.0", "V0.1.1", "V0.2.0", "V0.2.1"]
        plan_fourth = mod.classify_paths(["apps/cli/src/main.rs"], release_tag="V0.2.1", existing_tags=tags)
        self.assertEqual(plan_fourth["tier"], "slim")
        self.assertFalse(plan_fourth["milestoneRelease"])
        plan_fifth = mod.classify_paths(["apps/cli/src/main.rs"], release_tag="V0.2.2", existing_tags=tags)
        self.assertEqual(plan_fifth["tier"], "full")
        self.assertTrue(plan_fifth["milestoneRelease"])
        self.assertEqual(plan_fifth["releaseOrdinal"], 5)


if __name__ == "__main__":
    unittest.main()
