"""Verify the build and execution commands used by both hosted slim lanes."""

import subprocess
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ci_run_slim as mod  # noqa: E402


class SlimCommandTests(unittest.TestCase):
    def test_check_and_nextest_share_scope_without_changing_test_filter(self):
        expression = "package(loom_core) | (package(loom-daemon) & test(/management_ui/))"
        scope = ["-p", "loom-daemon", "-p", "loom_core"]
        (_, check), (_, nextest) = mod.slim_commands("loom-daemon loom_core", expression)
        self.assertEqual(check, ["cargo", "check", "--locked", *scope, "--lib", "--bins"])
        self.assertEqual(nextest, [
            "cargo", "nextest", "run", "--locked", *scope, "--config-file", ".config/nextest.toml",
            "--profile", "ci", "--no-tests=fail", "-E", expression,
        ])

    def test_unscoped_slim_checks_and_tests_full_workspace(self):
        for _, command in mod.slim_commands("", "package(loom_core)"):
            self.assertIn("--workspace", command)
            self.assertNotIn("-p", command)

    @patch.object(mod.subprocess, "run")
    def test_local_scope_keeps_default_profile_and_cargo_exit_code(self, run):
        expression = "package(loom_core) | (package(loom-daemon) & test(/management_ui/))"
        for packages, scope in [("loom-daemon loom_core", ["-p", "loom-daemon", "-p", "loom_core"]),
                                ("", ["--workspace"])]:
            with self.subTest(packages=packages):
                run.reset_mock()
                run.return_value = subprocess.CompletedProcess("cargo nextest", 100)
                self.assertEqual(mod.run_slim(packages, expression, local=True), 100)
                run.assert_called_once_with([
                    "cargo", "nextest", "run", "--locked", *scope, "--config-file",
                    ".config/nextest.toml", "--no-tests=fail", "-E", expression,
                ], check=False)
        run.reset_mock()
        with self.assertRaises(ValueError):
            mod.run_slim("--workspace", expression, local=True)
        run.assert_not_called()

    def test_rejects_empty_filter_and_cli_flags_in_package_selection(self):
        with self.assertRaisesRegex(ValueError, "non-empty Nextest filter"):
            mod.slim_commands("loom_core", " ")
        with self.assertRaisesRegex(ValueError, "Invalid Cargo package"):
            mod.slim_commands("loom_core --features", "package(loom_core)")

    @patch.object(mod.subprocess, "run")
    def test_stops_on_production_compile_failure_and_preserves_test_failure(self, run):
        run.return_value = subprocess.CompletedProcess("cargo check", 101)
        self.assertEqual(mod.run_slim("loom_core", "package(loom_core)"), 101)
        run.assert_called_once()
        run.reset_mock()
        run.side_effect = [subprocess.CompletedProcess("cargo check", 0),
                           subprocess.CompletedProcess("cargo nextest", 100)]
        self.assertEqual(mod.run_slim("loom_core", "package(loom_core)"), 100)
        self.assertEqual(run.call_count, 2)


if __name__ == "__main__":
    unittest.main()
