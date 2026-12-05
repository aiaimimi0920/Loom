import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_workflow_scope import LANGUAGES, candidate_scope, changed_paths, codeql_languages


class CodeQLScopeTests(unittest.TestCase):
    def test_selects_only_relevant_extractors_for_known_source_paths(self):
        self.assertEqual(codeql_languages(["crates/loom_core/src/lib.rs", "docs/DEV.md"]), ("rust",))
        self.assertEqual(codeql_languages(["apps/desktop/src/main.tsx"]), ("javascript-typescript",))
        self.assertEqual(codeql_languages(["apps/desktop/src/main.tsx", "apps/daemon/src/main.rs"]), LANGUAGES[:2])
        self.assertEqual(codeql_languages(["docs/DEV.md", "README.md"]), ())

    def test_shared_unknown_and_unbounded_ranges_require_all_languages(self):
        for paths in ([], ["Cargo.lock"], ["scripts/check.py"], [".github/workflows/ci.yml"],
                      ["apps/desktop/package-lock.json"], ["docs/plugin-security.md"], ["unknown"]):
            with self.subTest(paths=paths):
                self.assertEqual(codeql_languages(paths), LANGUAGES)


class CandidateScopeTests(unittest.TestCase):
    def test_plain_source_does_not_require_candidate(self):
        self.assertEqual(candidate_scope(["apps/desktop/src/main.tsx", "docs/DEV.md"]), (False, False))
        self.assertEqual(candidate_scope(["apps/daemon/src/tests/ordinary.rs"]), (False, False))

    def test_native_and_release_metadata_keep_core_smoke(self):
        self.assertEqual(candidate_scope(["native/libaria2/bridge.cpp"]), (True, False))
        self.assertEqual(candidate_scope(["docs/release-provenance.md"]), (True, False))
        self.assertEqual(candidate_scope(["apps/daemon/src/ai_models/process.rs"]), (True, False))

    def test_boundary_inputs_and_ambiguity_keep_full_smoke(self):
        for paths in ([], ["Cargo.lock"], ["scripts/verify-release.ps1"], ["framework-packages/host/Cargo.toml"],
                      ["apps/daemon/src/runtime/route_dispatch/mcp_art.rs"], ["crates/loom_process/src/lib.rs"],
                      ["new-unknown-directory/source.dat"]):
            with self.subTest(paths=paths):
                self.assertEqual(candidate_scope(paths), (True, True))


class ChangedPathsTests(unittest.TestCase):
    def test_reads_both_rename_paths_and_handles_newlines(self):
        for event, separator in (("pull_request", "..."), ("push", "..")):
            with self.subTest(event=event), patch.dict(os.environ, {
                "GITHUB_EVENT_NAME": event, "GITHUB_SHA": "b" * 40,
                "BASE_SHA": "a" * 40, "BEFORE_SHA": "a" * 40,
            }, clear=True), patch.object(subprocess, "check_output") as run:
                run.return_value = b"crates/loom_core/src/old.rs\0docs/new\nfile.md\0"
                self.assertEqual(changed_paths(), ["crates/loom_core/src/old.rs", "docs/new\nfile.md"])
                self.assertIn("--no-renames", run.call_args.args[0])
                self.assertIn(("a" * 40) + separator + ("b" * 40), run.call_args.args[0])

    def test_missing_push_base_and_manual_event_do_not_request_git_range(self):
        for event in ("push", "workflow_dispatch", "schedule"):
            with self.subTest(event=event), patch.dict(os.environ, {
                "GITHUB_EVENT_NAME": event, "GITHUB_SHA": "b" * 40, "BEFORE_SHA": "0" * 40,
            }, clear=True), patch.object(subprocess, "check_output") as run:
                self.assertEqual(changed_paths(), [])
                run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
