"""Tests for scripts/check_licences.py: which licence expressions pass."""
import importlib.util
import pathlib
import subprocess
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("check_licences", ROOT / "scripts" / "check_licences.py")
cl = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cl)


class TestAllowed(unittest.TestCase):
    def test_expressions(self):
        for expr in ("MIT", "MIT/Apache-2.0", "GPL-3.0 OR MIT", "(MIT OR Apache-2.0) AND Unicode-3.0", "BlueOak-1.0.0"):
            self.assertTrue(cl.allowed(expr), expr)
        for expr in ("", "AGPL-3.0", "AGPL-3.0-only", "LGPL-2.1", "MIT AND GPL-3.0"):
            self.assertFalse(cl.allowed(expr), expr)


class TestCargoMetadata(unittest.TestCase):
    OK = subprocess.CompletedProcess([], 0, stdout='{"packages": []}', stderr="")
    FAIL = subprocess.CompletedProcess([], 101, stdout="", stderr="not in the local cache")

    def test_offline_first(self):
        with mock.patch.object(cl.subprocess, "run", return_value=self.OK) as run:
            self.assertEqual(cl.cargo_metadata(), {"packages": []})
        self.assertEqual(run.call_count, 1)
        self.assertIn("--offline", run.call_args.args[0])

    def test_online_when_the_cache_lacks_something(self):
        with mock.patch.object(cl.subprocess, "run", side_effect=[self.FAIL, self.OK]) as run:
            self.assertEqual(cl.cargo_metadata(), {"packages": []})
        self.assertNotIn("--offline", run.call_args_list[1].args[0])

    def test_none_when_both_fail(self):
        with mock.patch.object(cl.subprocess, "run", side_effect=[self.FAIL, self.FAIL]):
            self.assertIsNone(cl.cargo_metadata())


if __name__ == "__main__":
    unittest.main()
