"""`make ci` runs every target CI runs, and no other: CI splits them in jobs, so a target left out of one or the other
would be checked in only one place."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]


def ci_targets_of_the_makefile():
    text = (ROOT / "Makefile").read_text()
    block = re.search(r"^ci:(.*)\n((?:\t.*\n)+)", text, re.M)
    names = block.group(1).split()
    for line in block.group(2).splitlines():
        if "$(MAKE)" in line:
            names += [w for w in line.split("$(MAKE)", 1)[1].split() if not w.startswith("-")]
    return names


class TestMakeCi(unittest.TestCase):
    def test_make_ci_runs_what_ci_runs(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        in_ci = [w for line in re.findall(r"^\s*run: make (.*)$", workflow, re.M) for w in line.split()]
        local = ci_targets_of_the_makefile()
        self.assertEqual(sorted(local), sorted(set(local)), "a target is run twice")
        self.assertEqual(sorted(local), sorted(in_ci))

    def test_the_quick_checks_run_before_the_long_ones(self):
        local = ci_targets_of_the_makefile()
        self.assertLess(local.index("public"), local.index("rust"))
        self.assertLess(local.index("licences"), local.index("rust"))


if __name__ == "__main__":
    unittest.main()
