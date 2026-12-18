"""Tests for scripts/changelog.py: changelog notes one file per change, folded into CHANGELOG.md before a release."""
import importlib.util
import io
import pathlib
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("changelog", ROOT / "scripts" / "changelog.py")
cl = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cl)

LOG = "# Changelog\n\nIntro.\n\n## Unreleased\n\n- Older note,\n  wrapped.\n\n## 0.1.0\n\n- First.\n"


def git(root, *args, when="2026-01-01T00:00:00Z"):
    subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True,
                   env={"PATH": "/usr/bin:/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null",
                        "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t",
                        "GIT_COMMITTER_EMAIL": "t@example.invalid", "GIT_COMMITTER_DATE": when})


class TestNotes(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.tmp.name)
        (self.root / "docs" / "changes").mkdir(parents=True)
        (self.root / "docs" / "changes" / "README.md").write_text("# not a note\n")
        (self.root / "CHANGELOG.md").write_text(LOG)

    def tearDown(self):
        self.tmp.cleanup()

    def quiet(self, fn):
        with redirect_stderr(io.StringIO()) as err, redirect_stdout(io.StringIO()):
            return fn(self.root), err.getvalue()

    def test_the_repositorys_own_notes_pass(self):
        with redirect_stderr(io.StringIO()) as err:
            code = cl.check(ROOT)
        self.assertEqual(code, 0, err.getvalue())

    def test_a_note_that_is_not_one_list_item_is_refused(self):
        for name, text, said in (("empty.md", "\n", "is empty"),
                                 ("plain.md", "Just words.\n", 'does not start with "- "'),
                                 ("flat.md", "- One,\nnot indented.\n", "line 2 is not indented"),
                                 ("two.md", "- One.\n\n- Two.\n", "line 2 is empty")):
            with self.subTest(name):
                (self.root / "docs" / "changes" / name).write_text(text)
                code, err = self.quiet(cl.check)
                self.assertEqual(code, 1)
                self.assertIn(f"{name}: {said}", err)
                (self.root / "docs" / "changes" / name).unlink()
        code, err = self.quiet(cl.check)
        self.assertEqual((code, err), (0, ""), "README.md is not a note")

    def test_fold_puts_notes_newest_first_above_the_older_ones_and_removes_them(self):
        git(self.root, "init", "-q")
        (self.root / "docs" / "changes" / "b-first.md").write_text("- First added,\n  wrapped.\n")
        git(self.root, "add", "-A"); git(self.root, "commit", "-q", "-m", "one")
        (self.root / "docs" / "changes" / "a-second.md").write_text("- Added second.\n")
        git(self.root, "add", "-A"); git(self.root, "commit", "-q", "-m", "two", when="2026-02-01T00:00:00Z")
        (self.root / "docs" / "changes" / "c-not-committed.md").write_text("- Not committed yet.\n")
        code, _ = self.quiet(cl.fold)
        self.assertEqual(code, 0)
        self.assertEqual((self.root / "CHANGELOG.md").read_text(), LOG.replace(
            "## Unreleased\n\n",
            "## Unreleased\n\n- Not committed yet.\n- Added second.\n- First added,\n  wrapped.\n"))
        self.assertEqual(sorted(p.name for p in (self.root / "docs" / "changes").iterdir()), ["README.md"])

    def test_fold_with_no_notes_changes_nothing(self):
        code, _ = self.quiet(cl.fold)
        self.assertEqual(code, 0)
        self.assertEqual((self.root / "CHANGELOG.md").read_text(), LOG)

    def test_fold_refuses_a_bad_note_and_changes_nothing(self):
        (self.root / "docs" / "changes" / "bad.md").write_text("no dash\n")
        code, _ = self.quiet(cl.fold)
        self.assertEqual(code, 1)
        self.assertEqual((self.root / "CHANGELOG.md").read_text(), LOG)
        self.assertTrue((self.root / "docs" / "changes" / "bad.md").exists())


if __name__ == "__main__":
    unittest.main()
