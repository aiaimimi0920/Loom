"""Unit tests for scripts/ci_previous_failures.py."""

import io
import json
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ci_previous_failures as mod  # noqa: E402


class CiPreviousFailuresTests(unittest.TestCase):
    def test_extracts_ansi_colored_and_plain_nextest_failures(self):
        log = "\n".join(
            [
                "2026-11-30T03:00:01.123Z \x1b[31mFAIL\x1b[0m [   0.421s] ( 1/12) loom-daemon::loom_daemon tests::device_hierarchy_preserves_identities",
                "TIMEOUT [  45.001s] ( 2/12) loom_process::loom_process tests::reaps_hung_tree",
                "PASS [   0.010s] ( 3/12) loom_core::loom_core tests::valid_id",
            ]
        )
        expr = mod.filter_for(log)
        self.assertEqual(
            expr,
            "(binary_id(=loom-daemon::loom_daemon) & test(=tests::device_hierarchy_preserves_identities)) | "
            "(binary_id(=loom_process::loom_process) & test(=tests::reaps_hung_tree))",
        )

    def test_rejects_shell_injection_lines_and_oversized_filters(self):
        malicious = "2026-11-30T03:00:01Z FAIL [ 0.1s] (1/1) loom-daemon $( calc.exe )"
        self.assertEqual(mod.filter_for(malicious), "")
        huge = "\n".join(
            f"FAIL [ 0.1s] (1/1) loom-daemon tests::case_{index:04d}_{'x' * 60}"
            for index in range(250)
        )
        self.assertEqual(mod.filter_for(huge), "")

    def test_previous_collects_failed_windows_and_linux_jobs_only(self):
        sha = "a" * 40

        def fake_read(path):
            if path.startswith("workflows/ci.yml/runs"):
                return json.dumps(
                    {
                        "workflow_runs": [
                            {
                                "id": 101,
                                "conclusion": "failure",
                                "head_sha": sha,
                                "head_branch": "main",
                                "event": "push",
                            }
                        ]
                    }
                ).encode("utf-8")
            if path == "runs/101/jobs?filter=latest":
                return json.dumps(
                    {
                        "jobs": [
                            {"id": 201, "name": "Windows full validation", "conclusion": "failure"},
                            {"id": 202, "name": "Linux Rust validation", "conclusion": "failure"},
                            {"id": 203, "name": "Windows full validation", "conclusion": "success"},
                            {"id": 204, "name": "Unrelated job", "conclusion": "failure"},
                        ]
                    }
                ).encode("utf-8")
            if path == "jobs/201/logs":
                return b"FAIL [ 0.2s] (1/3) loom_mcp::loom_mcp mcp::tests::rejects_invalid_frame\n"
            if path == "jobs/202/logs":
                return b"TIMEOUT [ 1.0s] (1/1) loom_process::loom_process tests::reaps_hung_tree\n"
            raise AssertionError(f"unexpected path: {path}")

        self.assertEqual(
            mod.previous(sha, read=fake_read),
            "(binary_id(=loom_mcp::loom_mcp) & test(=mcp::tests::rejects_invalid_frame)) | "
            "(binary_id(=loom_process::loom_process) & test(=tests::reaps_hung_tree))",
        )
        self.assertEqual(mod.previous("0" * 40, read=fake_read), "")
        self.assertEqual(mod.previous("not-a-sha", read=fake_read), "")

    def test_redirect_strips_authorization_and_rejects_plaintext_http(self):
        handler = mod.SafeRedirect()
        req = mod.urllib.request.Request(
            "https://api.github.com/repos/aiaimimi0920/Loom/actions/jobs/1/logs",
            headers={"Authorization": "Bearer secret-token"},
        )
        redirected = handler.redirect_request(
            req, io.BytesIO(), 302, "Found", {}, "https://results-receiver.actions.githubusercontent.com/log.txt"
        )
        self.assertIsNotNone(redirected)
        self.assertFalse(redirected.has_header("Authorization"))
        with self.assertRaises(ValueError):
            handler.redirect_request(req, io.BytesIO(), 302, "Found", {}, "http://example.com/log.txt")


if __name__ == "__main__":
    unittest.main()
