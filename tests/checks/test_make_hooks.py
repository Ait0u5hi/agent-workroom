"""Tests for the Makefile's `hooks` target: a clone without the hooks is refused with what to run, and a copy in no git
repository (a sandbox's copy of a task) is told it has nothing to check."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]


def env(**more):
    e = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") and k != "CI"}
    # No global git settings of the machine running the tests (a global hooks folder would change the answer).
    e["GIT_CONFIG_GLOBAL"] = os.devnull
    e["GIT_CONFIG_NOSYSTEM"] = "1"
    e.update(more)
    return e


class TestMakeHooks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        shutil.copy(ROOT / "Makefile", self.dir / "Makefile")

    def tearDown(self):
        self.tmp.cleanup()

    def hooks(self, **more):
        return subprocess.run(["make", "-s", "hooks"], cwd=self.dir, env=env(**more), capture_output=True, text=True)

    def test_a_copy_in_no_repository_is_not_run_and_says_so(self):
        r = self.hooks(GIT_DIR="/nonexistent/workroom-no-git")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("NOT RUN", r.stdout)

    def test_a_clone_without_the_hooks_is_refused_with_what_to_run(self):
        subprocess.run(["git", "init", "-q", str(self.dir)], check=True, env=env())
        r = self.hooks()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("make setup", r.stderr)
        self.assertIn("worktrees share it", r.stderr)

    def test_a_clone_with_the_hooks_passes(self):
        subprocess.run(["git", "init", "-q", str(self.dir)], check=True, env=env())
        subprocess.run(["git", "-C", str(self.dir), "config", "core.hooksPath", ".githooks"], check=True, env=env())
        r = self.hooks()
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_ci_has_no_hooks_to_run(self):
        r = self.hooks(CI="true", GIT_DIR="/nonexistent/workroom-no-git")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertNotIn("NOT RUN", r.stdout)


if __name__ == "__main__":
    unittest.main()
