"""Offline checks for the LCD quota worker."""
import json
import os
from pathlib import Path
import runpy
import tempfile
import time
import unittest
from unittest.mock import patch


class QuotaTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.file = Path(directory.name) / "quota.json"
        env = patch.dict(os.environ, THERMALRIGHT_QUOTA_FILE=str(self.file),
                         THERMALRIGHT_PROVIDERS="", CLAUDE_CONFIG_DIR=directory.name)
        env.start()
        self.addCleanup(env.stop)
        self.sync = runpy.run_path(str(Path(__file__).with_name("sync-ai-quota.py")))

    def test_idle_does_not_open_file_or_query_providers(self):
        with patch.dict(self.sync["update_file"].__globals__, fetch=lambda _: self.fail("unexpected request")):
            self.assertFalse(self.sync["update_file"]())
        self.assertFalse(self.file.exists())

    def test_claude_only_preserves_other_sources(self):
        os.environ["THERMALRIGHT_PROVIDERS"] = "claude"
        self.file.write_text('{"chatgpt_remaining_pct":17}')
        config = self.file.with_name(".claude.json")
        config.write_text(json.dumps({"cachedUsageUtilization": {
            "fetchedAtMs": time.time() * 1000,
            "utilization": {"five_hour": {"utilization": 30}, "seven_day": {"utilization": 80}}
        }}))
        with patch.dict(self.sync["update_file"].__globals__,
                        chatgpt=lambda: self.fail("GPT"), antigravity=lambda: self.fail("AG")):
            self.assertTrue(self.sync["update_file"]())
        data = json.loads(self.file.read_text())
        self.assertEqual(list(data["_sync"]), ["claude"])
        self.assertEqual(data["chatgpt_remaining_pct"], 17)
        self.assertEqual(data["claude_remaining_pct"], 70)
        self.assertEqual(data["claude_weekly_pct"], 20)

    def test_antigravity_keeps_groups_separate(self):
        groups = [{"buckets": [
            {"bucketId": "gemini-5h", "remainingFraction": 0.08, "resetTime": "2030-01-01T00:00:00Z"},
            {"bucketId": "3p-5h", "remainingFraction": 1},
            {"id": "3p-weekly", "remaining_fraction": 0},
        ]}]
        self.assertEqual(self.sync["parse_groups"](groups), {
            "short": (8, 1893456000), "claude_gpt_short": (100, None), "claude_gpt_weekly": (0, None)
        })

    def test_failed_attempt_does_not_replace_or_refresh_last_good_values(self):
        save = self.sync["save_results"]
        with patch("time.time", return_value=1000):
            save({"chatgpt": ({"short": (17, 2000), "weekly": (42, 3000)}, None),
                  "antigravity": ({"short": (80, None)}, None)})
        with patch("time.time", return_value=1005):
            save({"chatgpt": ({}, "TimeoutError")})
        data = json.loads(self.file.read_text())
        self.assertEqual(data["chatgpt_remaining_pct"], 17)
        self.assertEqual(data["chatgpt_reset_at_unix"], 2000)
        self.assertEqual(data["_sync"]["chatgpt"], {
            "checked_at": 1000, "last_attempt_at": 1005, "error": "TimeoutError",
            "short": True, "short_timer": True, "weekly": True, "weekly_timer": True
        })
        self.assertEqual(data["_sync"]["antigravity"]["last_attempt_at"], 1000)
        with patch("time.time", return_value=1006):
            save({"chatgpt": ({"short": (16, 2000)}, None)})
        data = json.loads(self.file.read_text())
        self.assertEqual(data["chatgpt_remaining_pct"], 16)
        self.assertEqual(data["_sync"]["chatgpt"], {
            "checked_at": 1006, "last_attempt_at": 1006, "error": None,
            "short": True, "short_timer": True
        })

    def test_invalid_quota_file_can_recover_on_next_attempt(self):
        self.file.write_text("{", encoding="utf-8")
        self.sync["save_results"]({"chatgpt": ({}, "TimeoutError")})
        data = json.loads(self.file.read_text())
        self.assertEqual(data["_sync"]["chatgpt"]["checked_at"], 0)
        self.assertNotIn("chatgpt_remaining_pct", data)


if __name__ == "__main__":
    unittest.main()
