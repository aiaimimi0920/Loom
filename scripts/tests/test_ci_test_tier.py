"""Unit tests for scripts/ci_test_tier.py."""

import sys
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

    def test_release_body_or_shared_inputs_escalate_to_full(self):
        for path in [
            "docs/GITHUB_RELEASE_BODY.md",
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

    def test_empty_diff_or_force_full_escalates_to_full(self):
        self.assertEqual(mod.classify_paths([])["tier"], "full")
        forced = mod.classify_paths(["README.md"], force_full=True)
        self.assertEqual(forced["tier"], "full")
        self.assertEqual(forced["reason"], "manual-force-full")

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
