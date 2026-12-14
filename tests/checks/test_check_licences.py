"""Tests for scripts/check_licences.py: which licence expressions pass."""
import importlib.util
import pathlib
import unittest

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


if __name__ == "__main__":
    unittest.main()
