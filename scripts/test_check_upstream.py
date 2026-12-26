#!/usr/bin/env python3
"""Unit tests for scripts/check-upstream.py (SpeedControl)."""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from unittest import mock

SCRIPT_PATH = Path(__file__).resolve().parent / "check-upstream.py"
SPEC = importlib.util.spec_from_file_location("check_upstream_speedcontrol", SCRIPT_PATH)
assert SPEC and SPEC.loader
MOD = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = MOD
SPEC.loader.exec_module(MOD)


class PumpkinUpstreamWatchTests(unittest.TestCase):
    def test_is_prerelease_respects_semver_build_metadata(self) -> None:
        # Build metadata after '+' is NOT a prerelease!
        self.assertFalse(MOD.is_prerelease("0.3.0+26.4-26.70"))
        self.assertFalse(MOD.is_prerelease("0.3.1+26.4.1-26.70"))
        self.assertTrue(MOD.is_prerelease("0.1.0-dev+26.2-26.45"))
        self.assertTrue(MOD.is_prerelease("0.4.0-rc.1+26.5-26.80"))
        self.assertTrue(MOD.is_prerelease("nightly"))
        self.assertTrue(MOD.is_prerelease("canary"))

    def test_crate_ignores_yanked_and_prerelease_and_detects_new_full(self) -> None:
        rows = [
            {"vers": "0.1.0-dev+26.2-26.45", "yanked": False},
            {"vers": "0.3.0+26.4-26.70", "yanked": False},
            {"vers": "0.4.0-beta.1+26.5-26.80", "yanked": False},
            {"vers": "0.4.0+26.5-26.80", "yanked": True},
        ]
        f_none, latest = MOD.evaluate_crate("0.3.0+26.4-26.70", rows)
        self.assertIsNone(f_none)
        self.assertEqual(latest, "0.3.0+26.4-26.70")

        rows.append({"vers": "0.4.0+26.5-26.80", "yanked": False})
        f_new, latest2 = MOD.evaluate_crate("0.3.0+26.4-26.70", rows, wit_ver="0.3.0", wit_path="crates/pumpkin-plugin-wit/v0.3/plugin.wit")
        self.assertEqual(latest2, "0.4.0+26.5-26.80")
        assert f_new is not None
        self.assertEqual(f_new.dedup_key, "pumpkin-api:0.4.0+26.5-26.80")
        self.assertEqual(f_new.labels, ("upstream-release", "upstream:pumpkin-api"))
        self.assertIn("<!-- speedcontrol-upstream-watch: pumpkin-api:0.4.0+26.5-26.80 -->", f_new.body)

    def test_host_ignores_nightly_canary_and_prereleases(self) -> None:
        releases = [
            {"tag_name": "nightly", "draft": False, "prerelease": True, "html_url": "u", "published_at": "t"},
            {"tag_name": "canary", "draft": False, "prerelease": True, "html_url": "u", "published_at": "t"},
            {"tag_name": "0.3.2-rc.1+26.4.1-26.71", "draft": False, "prerelease": False, "html_url": "u", "published_at": "t"},
            {"tag_name": "0.3.2+26.4.1-26.71", "draft": True, "prerelease": False, "html_url": "u", "published_at": "t"},
            {"tag_name": "0.3.1+26.4.1-26.70", "draft": False, "prerelease": False, "html_url": "u", "published_at": "t"},
        ]
        f_none, latest = MOD.evaluate_host("0.3.1+26.4.1-26.70", releases)
        self.assertIsNone(f_none)
        self.assertEqual(latest, "0.3.1+26.4.1-26.70")

        releases.append(
            {"tag_name": "0.3.2+26.4.1-26.71", "draft": False, "prerelease": False, "html_url": "https://example/0.3.2", "published_at": "2026-12-26T00:00:00Z"}
        )
        f_new, latest2 = MOD.evaluate_host("0.3.1+26.4.1-26.70", releases)
        self.assertEqual(latest2, "0.3.2+26.4.1-26.71")
        assert f_new is not None
        self.assertEqual(f_new.dedup_key, "pumpkin:0.3.2+26.4.1-26.71")
        self.assertEqual(f_new.labels, ("upstream-release", "upstream:pumpkin"))

    def test_issue_exists_uses_marker_search(self) -> None:
        finding = MOD.Finding("pumpkin:0.3.2+26.4.1-26.71", "T", "B", ("upstream-release", "upstream:pumpkin"))
        with mock.patch.object(MOD, "http_json", return_value=(200, {"total_count": 1})) as m_req:
            self.assertTrue(MOD.issue_exists("owner/repo", "tok", finding))
            self.assertIn("/search/issues", m_req.call_args[0][0])


if __name__ == "__main__":
    unittest.main()
