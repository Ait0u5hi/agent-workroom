"""Tests for the Makefile's page targets: `npm ci` runs again only when the lock file or Node changed, and test-web builds
again only when what the build reads or wrote changed; in CI both always run. Stand-ins for npm, npx and node write
down each call."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]

NPM = """#!/bin/sh
echo "npm $*" >> "$CALLS"
case "$1" in
  ci) rm -rf node_modules; mkdir node_modules ;;
  run) cat src/*.ts > ../web/ui.js; echo css > ../web/ui.css; echo licences > ../web/ui-licences.txt ;;
esac
"""
NPX = '#!/bin/sh\necho "npx $*" >> "$CALLS"\n'
NODE = '#!/bin/sh\nif [ "$1" = --version ]; then echo "$NODE_VERSION"; fi\n'


class TestMakeWeb(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = pathlib.Path(self.tmp.name)
        self.dir, self.calls, stubs = t / "repo", t / "calls", t / "bin"
        stubs.mkdir()
        for name, text in (("npm", NPM), ("npx", NPX), ("node", NODE)):
            (stubs / name).write_text(text)
            (stubs / name).chmod(0o755)
        self.web = self.dir / "crates/workroom/web-app"
        (self.web / "src").mkdir(parents=True)
        (self.dir / "crates/workroom/web/design").mkdir(parents=True)
        (self.dir / "crates/workroom/tests").mkdir(parents=True)
        shutil.copy(ROOT / "Makefile", self.dir / "Makefile")
        (self.web / "package-lock.json").write_text("{}\n")
        (self.web / "src/main.ts").write_text("one\n")
        (self.dir / "crates/workroom/web/design/theme.css").write_text("theme\n")
        for name, text in (("ui.js", "one\n"), ("ui.css", "css\n"), ("ui-licences.txt", "licences\n")):
            (self.dir / "crates/workroom/web" / name).write_text(text)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") and k not in ("CI", "MAKEFLAGS")}
        self.env.update(PATH=f"{stubs}:{os.environ['PATH']}", CALLS=str(self.calls), NODE_VERSION="v22.0.0",
                        GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        for args in (["init", "-q"], ["add", "-A"],
                     ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "base"]):
            subprocess.run(["git", *args], cwd=self.dir, env=self.env, check=True, capture_output=True)

    def tearDown(self):
        self.tmp.cleanup()

    def make(self, target, **more):
        self.calls.write_text("")
        r = subprocess.run(["make", "-s", "--no-print-directory", target], cwd=self.dir,
                           env=dict(self.env, **more), capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return self.calls.read_text().splitlines()

    def test_npm_ci_runs_again_only_when_the_lock_file_or_node_changed(self):
        self.assertIn("npm ci --no-audit --no-fund", self.make("web-deps"))
        self.assertEqual(self.make("web-deps"), [])
        (self.web / "package-lock.json").write_text('{"changed": true}\n')
        self.assertIn("npm ci --no-audit --no-fund", self.make("web-deps"))
        self.assertEqual(self.make("web-deps"), [])
        self.assertIn("npm ci --no-audit --no-fund", self.make("web-deps", NODE_VERSION="v24.0.0"))

    def test_ci_always_runs_npm_ci(self):
        self.make("web-deps")
        self.assertIn("npm ci --no-audit --no-fund", self.make("web-deps", CI="true"))

    def test_make_web_always_builds(self):
        self.make("web")
        self.assertIn("npm run build", self.make("web"))

    def test_test_web_builds_again_only_when_what_the_build_reads_or_wrote_changed(self):
        self.assertIn("npm run build", self.make("test-web"))
        self.assertEqual(self.make("test-web"), [])
        # The design's theme is read by the build too.
        (self.dir / "crates/workroom/web/design/theme.css").write_text("theme two\n")
        self.assertIn("npm run build", self.make("test-web"))
        self.assertEqual(self.make("test-web"), [])
        # A built file changed by hand is built again, and the difference from the commit is still refused.
        (self.dir / "crates/workroom/web/ui.css").write_text("by hand\n")
        self.assertIn("npm run build", self.make("test-web"))
        (self.web / "src/main.ts").write_text("two\n")
        r = subprocess.run(["make", "-s", "--no-print-directory", "test-web"], cwd=self.dir, env=self.env,
                           capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("is not what", r.stderr)

    def test_ci_always_builds(self):
        self.make("test-web")
        self.assertIn("npm run build", self.make("test-web", CI="true"))


if __name__ == "__main__":
    unittest.main()
