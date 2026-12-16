"""Tests for scripts/check_design_copy.py: a design file changed here, or missing, is refused; the pinned copy passes."""
import hashlib
import importlib.util
import pathlib
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("check_design_copy", ROOT / "scripts" / "check_design_copy.py")
cd = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cd)


def pinned(folder, files, pin="DESIGN-SOURCE"):
    folder = pathlib.Path(folder)
    lines = ["source 0123456789abcdef0123456789abcdef01234567 2026-12-14", "system helm", "kernel 0.2.0"]
    for name, text in files.items():
        (folder / name).write_text(text)
        lines.append(f"sha256 {hashlib.sha256(text.encode()).hexdigest()}  {name}")
    (folder / pin).write_text("\n".join(lines) + "\n")


class TestDesignCopy(unittest.TestCase):
    def test_the_committed_copy_matches_its_pin(self):
        self.assertEqual(cd.problems(ROOT / "crates" / "workroom" / "web" / "design"), [])

    def test_the_committed_kit_matches_its_pin(self):
        self.assertEqual(cd.problems(ROOT / "crates" / "workroom" / "web-app" / "src" / "components" / "workbench", "KIT-SOURCE"), [])

    def test_a_kit_file_changed_here_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            pinned(d, {"picker.tsx": "export {}\n"}, "KIT-SOURCE")
            self.assertEqual(cd.problems(d, "KIT-SOURCE"), [])
            pathlib.Path(d, "picker.tsx").write_text("export const x = 1\n")
            self.assertEqual(cd.problems(d, "KIT-SOURCE"), ["picker.tsx: changed here; change it at the design source and export again"])
            self.assertEqual(cd.problems(d), ["DESIGN-SOURCE: missing"])

    def test_a_copy_as_pinned_passes(self):
        with tempfile.TemporaryDirectory() as d:
            pinned(d, {"tokens.css": ":root{--ink:#000}\n", "shell.css": ".shell{}\n"})
            self.assertEqual(cd.problems(d), [])

    def test_a_file_changed_here_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            pinned(d, {"tokens.css": ":root{--ink:#000}\n"})
            pathlib.Path(d, "tokens.css").write_text(":root{--ink:#111}\n")
            self.assertEqual(cd.problems(d), ["tokens.css: changed here; change it at the design source and export again"])

    def test_a_missing_file_or_pin_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(cd.problems(d), ["DESIGN-SOURCE: missing"])
            pinned(d, {"shell.css": ".shell{}\n"})
            pathlib.Path(d, "shell.css").unlink()
            self.assertEqual(cd.problems(d), ["shell.css: missing"])

    def test_a_pin_with_no_files_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            pinned(d, {})
            self.assertEqual(cd.problems(d), ["DESIGN-SOURCE: pins no files"])


if __name__ == "__main__":
    unittest.main()
