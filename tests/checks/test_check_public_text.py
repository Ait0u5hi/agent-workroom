"""Tests for scripts/check_public_text.py: each rule refuses a planted example, and clean text passes."""
import importlib.util
import os
import pathlib
import subprocess
import tempfile
import unittest

# CI sets the real list for the check itself. The tests bring lists of their own, which it would override.
os.environ.pop("PRIVATE_NAMES", None)
# These tests make throwaway repositories of their own, so git's variables that name a repository are not passed on:
# inside Workroom's sandbox GIT_DIR points nowhere, and a git hook sets GIT_DIR and GIT_INDEX_FILE for its own.
for _name in subprocess.run(["git", "rev-parse", "--local-env-vars"], capture_output=True, text=True,
                            check=True).stdout.split():
    os.environ.pop(_name, None)

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("check_public_text", ROOT / "scripts" / "check_public_text.py")
cpt = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cpt)


def git(repo, *args):
    subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.invalid",
                    *args], check=True, capture_output=True)


class Repo:
    """A throwaway git repo with an origin/main ref at its first commit."""

    def __init__(self, files):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.tmp.name)
        git(self.root, "init", "-q")
        self.write(files)
        git(self.root, "add", "-A")
        git(self.root, "commit", "-q", "-m", "base")
        git(self.root, "update-ref", "refs/remotes/origin/main", "HEAD")

    def write(self, files):
        for rel, text in files.items():
            p = self.root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text, encoding="utf-8")

    def commit(self, files, message):
        self.write(files)
        git(self.root, "add", "-A")
        git(self.root, "commit", "-q", "-m", message)

    def findings(self):
        return cpt.check(self.root)[0]

    def close(self):
        self.tmp.cleanup()


CLEAN = {"README.md": "# demo\n\nA tool for teams.\n", "docs/guide.md": "How to use it.\n"}
OWNER = "the " + "owner"
CARD = "9a18cf" + "20f0ba"
LIB = "cl-" + "nhwrczsc"


class TestRules(unittest.TestCase):
    def run_case(self, files, message=None):
        r = Repo(CLEAN)
        try:
            if message is None:
                r.write(files)
                git(r.root, "add", "-A")
            else:
                r.commit(files, message)
            return r.findings()
        finally:
            r.close()

    def test_clean_passes(self):
        self.assertEqual(self.run_case({}), [])

    def test_phrase(self):
        f = self.run_case({"docs/a.md": f"Decided by {OWNER.title()} on a day.\n"})
        self.assertTrue(any("docs/a.md:1: [phrase]" in x for x in f), f)

    def test_each_phrase_is_caught(self):
        for p in cpt.PHRASES:
            with self.subTest(p=p):
                self.assertTrue(cpt.text_findings(f"x {p} y", str), p)

    def test_phrase_needs_whole_words(self):
        self.assertEqual(cpt.text_findings("the owners-guide and theowner", str), [])

    def test_library_id(self):
        f = self.run_case({"docs/a.md": f"see {LIB} for this\n"})
        self.assertTrue(any("[library-id]" in x for x in f), f)

    def test_card_id(self):
        f = self.run_case({"docs/a.md": f"done in {CARD}\n"})
        self.assertTrue(any("[card-id]" in x for x in f), f)

    def test_card_id_shape_in_url_and_fence_is_left(self):
        text = f"see https://example.org/x/{CARD}/y\n```\n{CARD}\n```\n"
        self.assertEqual(self.run_case({"docs/a.md": text}), [])

    def test_hex_without_a_letter_or_digit_is_left(self):
        self.assertEqual(cpt.text_findings("123456789012 and abcdefabcdef", str), [])

    def test_file_outside_allowlist(self):
        f = self.run_case({".github/public-text-files.txt": "README.md\ndocs/*\n.github/*\n", "notes/x.txt": "ok\n"})
        self.assertTrue(any(x.startswith("notes/x.txt: [file]") for x in f), f)

    def test_allow_marker_lets_one_line_only(self):
        text = f"{OWNER} here <!-- {cpt.ALLOW_MARKER} -->\n{OWNER} again\n"
        f = self.run_case({"docs/a.md": text})
        self.assertEqual(len(f), 1, f)
        self.assertIn("docs/a.md:2:", f[0])

    def test_commit_message(self):
        f = self.run_case({"docs/b.md": "fine\n"}, message=f"Fix it\n\nAs {OWNER} asked in {CARD}.")
        self.assertTrue(any("[commit phrase]" in x for x in f), f)
        self.assertTrue(any("[commit card-id]" in x for x in f), f)

    def test_no_origin_main_skips_commit_messages(self):
        r = Repo(CLEAN)
        try:
            git(r.root, "update-ref", "-d", "refs/remotes/origin/main")
            r.commit({"docs/b.md": "fine\n"}, f"As {OWNER} asked")
            findings, has_base = cpt.check(r.root)
            self.assertEqual((findings, has_base), ([], False))
        finally:
            r.close()

    def test_main_exit_codes(self):
        r = Repo(CLEAN)
        try:
            git(r.root, "config", "publictext.names", "none")
            self.assertEqual(cpt.main([str(r.root)]), 0)
            r.write({"docs/a.md": f"{OWNER}\n"})
            git(r.root, "add", "-A")
            self.assertEqual(cpt.main([str(r.root)]), 1)
            with self.assertRaises(SystemExit) as bad:   # two roots: usage error
                cpt.main(["a", "b"])
            self.assertEqual(bad.exception.code, 2)
        finally:
            r.close()


class TestBypassesFromReview(unittest.TestCase):
    """Each way the first review got insider text past the check."""

    def assert_caught(self, text, rule="[phrase]"):
        f = cpt.text_findings(text, lambda n: f"x:{n}")
        self.assertTrue(any(rule in x for x in f), (text, f))
        return f

    def test_phrase_across_a_line_break_names_its_first_line(self):
        f = self.assert_caught("intro\ndecided by the\nowner.\n")
        self.assertTrue(any(x.startswith("x:2:") for x in f), f)

    def test_typographic_apostrophe(self):
        self.assert_caught("by owner\u2019s rule")
        self.assert_caught("by owner\u2018s rule")
        self.assert_caught("by owner\u02bcs rule")

    def test_spacing(self):
        self.assert_caught("the  owner")
        self.assert_caught("the\u00a0owner")
        self.assert_caught("our \t private repository")

    def test_markdown_emphasis(self):
        self.assert_caught("the **owner**")
        self.assert_caught("the _owner_")
        self.assert_caught("**our private** repository")

    def test_uppercase_library_id(self):
        self.assert_caught("see " + "CL-" + "NHWRCZSC", "[library-id]")

    def test_commit_body_wrapped_inside_a_phrase(self):
        r = Repo(CLEAN)
        try:
            r.commit({"docs/b.md": "fine\n"}, "Fix it\n\nAs decided by the\nowner yesterday.")
            self.assertTrue(any("[commit phrase]" in x for x in r.findings()))
        finally:
            r.close()

    def test_any_text_file_is_scanned_whatever_its_suffix(self):
        r = Repo(CLEAN)
        try:
            r.write({"docs/x.svg": f"<svg><text>{OWNER}</text></svg>\n"})
            git(r.root, "add", "-A")
            self.assertTrue(any(x.startswith("docs/x.svg:1: [phrase]") for x in r.findings()))
        finally:
            r.close()

    def test_binary_file_is_not_scanned(self):
        r = Repo(CLEAN)
        try:
            (r.root / "docs").mkdir(exist_ok=True)
            (r.root / "docs" / "x.png").write_bytes(b"\x89PNG\0" + OWNER.encode())
            git(r.root, "add", "-A")
            self.assertEqual(r.findings(), [])
        finally:
            r.close()

    def test_words_that_only_contain_a_phrase_stay_clean(self):
        self.assertEqual(cpt.text_findings("the owners and theowner and our privateer", str), [])


class TestBypassesFromSecondReview(unittest.TestCase):
    """Ways the second review got insider text past the check."""

    def caught(self, text, rule="[phrase]"):
        f = cpt.text_findings(text, lambda n: f"x:{n}")
        return any(rule in x for x in f)

    def test_phrase_wrapped_across_comment_lines(self):
        for prefix in ("# ", "## ", "// ", "-- ", "; ", " * ", "> ", ">> "):
            with self.subTest(prefix=prefix):
                self.assertTrue(self.caught(f"{prefix}decided by the\n{prefix}owner\n"), prefix)

    def test_comment_markers_do_not_create_phrases_out_of_code(self):
        self.assertEqual(cpt.text_findings("x = 1  # the\ny = 2  # values\n", str), [])

    def test_zero_width_and_entities(self):
        for gap in ("\u200b ", " \u200b", "&nbsp;", "&#160;", "&#xa0;"):
            with self.subTest(gap=gap):
                self.assertTrue(self.caught(f"the{gap}owner"), gap)
        self.assertTrue(self.caught("by owner&rsquo;s rule"))
        self.assertTrue(self.caught("by owner&#8217;s rule"))

    def test_link_around_a_word(self):
        self.assertTrue(self.caught("the [owner](https://example.org)"))
        self.assertTrue(self.caught("[our private](x) repository"))

    def test_table_cells_and_hyphens(self):
        self.assertTrue(self.caught("| the | owner |"))
        self.assertTrue(self.caught("the-owner"))

    def test_text_that_is_not_utf8(self):
        r = Repo(CLEAN)
        try:
            (r.root / "docs").mkdir(exist_ok=True)
            (r.root / "docs" / "latin1.txt").write_bytes(f"caf\xe9 {OWNER}\n".encode("latin-1"))
            (r.root / "docs" / "utf16.txt").write_bytes(f"{OWNER}\n".encode("utf-16"))
            git(r.root, "add", "-A")
            f = r.findings()
            self.assertTrue(any(x.startswith("docs/latin1.txt:1:") for x in f), f)
            self.assertTrue(any(x.startswith("docs/utf16.txt:1:") for x in f), f)
        finally:
            r.close()

    def test_rev_mode_checks_a_commit_not_the_working_tree(self):
        r = Repo(CLEAN)
        try:
            git(r.root, "checkout", "-q", "-b", "side")
            r.commit({"docs/p.md": f"{OWNER}\n"}, "Side page")
            side = subprocess.run(["git", "-C", str(r.root), "rev-parse", "HEAD"], capture_output=True,
                                  text=True, check=True).stdout.strip()
            git(r.root, "checkout", "-q", "-")
            self.assertEqual(r.findings(), [])
            findings, _ = cpt.check(r.root, rev=side)
            self.assertTrue(any(x.startswith("docs/p.md:1: [phrase]") for x in findings), findings)
        finally:
            r.close()


class TestFollowUps(unittest.TestCase):
    """Edge cases of the phrase rule: names in code, emphasis, links and other markup."""

    def caught(self, text, prose=True):
        return any("[phrase]" in x for x in cpt.text_findings(text, str, prose=prose))

    def test_snake_case_names_in_code_pass(self):
        r = Repo(CLEAN)
        try:
            r.write({"scripts/x.py": "get_the_owner = 1\nour_tools = []\nthe_owner_id = 2\n"})
            git(r.root, "add", "-A")
            self.assertEqual(r.findings(), [])
        finally:
            r.close()

    def test_emphasis_in_prose_still_fails(self):
        self.assertTrue(self.caught("the _owner_"))
        self.assertTrue(self.caught("the __owner__"))

    def test_more_shapes_between_words(self):
        for text in ("the `owner`", "the [owner][1]", "the <b>owner</b>", "the\u2013owner",
                     "the\u2014owner", "the\u2011owner", "by owner\uff07s rule", "the\\ owner",
                     "the owner-approved plan", "ow\u00adner of the \u00adowner"):
            with self.subTest(text=text):
                self.assertTrue(self.caught(text), text)

    def test_a_range_checks_the_files_of_every_commit(self):
        r = Repo(CLEAN)
        try:
            r.commit({"docs/p.md": f"{OWNER}\n"}, "Add a page")
            r.commit({"docs/p.md": "fine\n"}, "Reword the page")
            findings, _ = cpt.check(r.root, rev_range=["origin/main..HEAD"])
            self.assertTrue(any("docs/p.md:1: [phrase]" in x and "commit " in x for x in findings), findings)
        finally:
            r.close()


class TestPrePushHook(unittest.TestCase):
    """.githooks/pre-push refuses a push whose tree or pushed commit messages fail the check."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = pathlib.Path(self.tmp.name)
        self.remote, self.work, self.gate_log = t / "remote.git", t / "work", t / "gate.log"
        (t / "names").write_text("zanzibox\n", encoding="utf-8")
        gate = t / "gate.sh"
        gate.write_text(f"#!/bin/sh\necho \"$@\" >> '{self.gate_log}'\nexit 0\n", encoding="utf-8")
        gate.chmod(0o755)
        subprocess.run(["git", "init", "-q", "--bare", str(self.remote)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.work)], check=True)
        for rel in ("scripts/check_public_text.py", ".githooks/pre-push"):
            dst = self.work / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes((ROOT / rel).read_bytes())
            dst.chmod(0o755)
        (self.work / "README.md").write_text("# demo\n", encoding="utf-8")
        for k, v in (("core.hooksPath", ".githooks"), ("leakgate.path", str(gate)),
                     ("publictext.names", str(t / "names"))):
            git(self.work, "config", k, v)
        git(self.work, "remote", "add", "origin", str(self.remote))
        git(self.work, "add", "-A")
        git(self.work, "commit", "-q", "-m", "Start")

    def tearDown(self):
        self.tmp.cleanup()

    def push(self):
        return subprocess.run(["git", "-C", str(self.work), "push", "-q", "origin", "main"],
                              capture_output=True, text=True)

    def test_clean_push_passes_and_runs_the_leak_gate(self):
        r = self.push()
        self.assertEqual(r.returncode, 0, r.stderr)
        calls = self.gate_log.read_text()
        self.assertIn("--tree", calls)
        self.assertIn("--range", calls)

    def test_insider_text_in_the_tree_is_refused(self):
        self.assertEqual(self.push().returncode, 0)
        (self.work / "README.md").write_text(f"# demo\nBy {OWNER}.\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-am", "Edit")
        r = self.push()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("[phrase]", r.stdout + r.stderr)

    def test_insider_text_in_a_pushed_commit_message_is_refused(self):
        self.assertEqual(self.push().returncode, 0)
        (self.work / "docs").mkdir()
        (self.work / "docs" / "a.md").write_text("fine\n", encoding="utf-8")
        git(self.work, "add", "-A")
        git(self.work, "commit", "-q", "-m", "Add a page\n\nAs decided by the\nowner.")
        r = self.push()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("[commit phrase]", r.stdout + r.stderr)


    def test_pushing_a_branch_that_is_not_checked_out_checks_that_branch(self):
        self.assertEqual(self.push().returncode, 0)
        git(self.work, "checkout", "-q", "-b", "side")
        (self.work / "README.md").write_text(f"# demo\nBy {OWNER}.\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-am", "Edit")
        git(self.work, "checkout", "-q", "main")
        r = subprocess.run(["git", "-C", str(self.work), "push", "-q", "origin", "side"],
                           capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0, r.stderr)
        self.assertIn("[phrase]", r.stdout + r.stderr)

    def test_text_added_then_removed_inside_a_push_is_refused(self):
        self.assertEqual(self.push().returncode, 0)
        (self.work / "README.md").write_text(f"# demo\nBy {OWNER}.\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-am", "Edit")
        (self.work / "README.md").write_text("# demo\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-am", "Undo")
        r = self.push()
        self.assertNotEqual(r.returncode, 0, r.stderr)
        self.assertIn("[phrase]", r.stdout + r.stderr)

    def git_out(self, *args):
        return subprocess.run(["git", "-C", str(self.work), *args], check=True, capture_output=True,
                              text=True).stdout.strip()

    def push_ref(self, *args):
        return subprocess.run(["git", "-C", str(self.work), "push", "-q", "origin", *args],
                              capture_output=True, text=True)

    def commit(self, name, text, message="Edit"):
        (self.work / name).write_text(text, encoding="utf-8")
        git(self.work, "add", "-A")
        git(self.work, "commit", "-q", "-m", message)

    def branch_behind_a_main_with_an_old_finding(self, branch):
        """`branch` is on the remote; main there has since gained a commit that the check refuses today (pushed before
        a rule existed) and one that mends it. Both are on the remote, so neither is news."""
        self.assertEqual(self.push().returncode, 0)
        git(self.work, "checkout", "-q", "-b", branch)
        self.commit("a.md", "one\n")
        self.assertEqual(self.push_ref(branch).returncode, 0)
        git(self.work, "checkout", "-q", "main")
        self.commit("old.md", f"By {OWNER}.\n")
        self.commit("old.md", "fine\n")
        git(self.work, "push", "-q", "--no-verify", "origin", "main")
        git(self.work, "checkout", "-q", branch)

    def test_a_branch_updated_from_main_is_not_refused_for_commits_the_remote_has(self):
        self.branch_behind_a_main_with_an_old_finding("side")
        git(self.work, "merge", "-q", "-m", "Merge main", "main")
        self.gate_log.write_text("")
        r = self.push_ref("side")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        # The leak gate gets the same range: the merge is new, main's two commits are not.
        ranges = [ln.split()[1:] for ln in self.gate_log.read_text().splitlines() if ln.startswith("--range")]
        self.assertEqual(len(ranges), 1, ranges)
        self.assertIn("--remotes=origin", ranges[0])

    def test_a_new_commit_on_an_updated_branch_is_still_checked(self):
        self.branch_behind_a_main_with_an_old_finding("side")
        git(self.work, "merge", "-q", "-m", "Merge main", "main")
        self.commit("b.md", f"By {OWNER}.\n")
        self.commit("b.md", "fine\n")
        r = self.push_ref("side")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("b.md:1: [phrase]", r.stdout + r.stderr)
        self.assertNotIn("old.md", r.stdout + r.stderr)

    def test_a_secret_in_a_new_commit_of_an_updated_branch_is_refused(self):
        """The leak gate here looks for a planted key in what each commit of its range adds, as the real one does."""
        secret = "ghp_" + "x7Kq9ZbT2mVw4RnY8sLd1HfJ6cPa3GuE5oXi"  # made up
        gate = self.work.parent / "gate.sh"
        gate.write_text("#!/bin/sh\n[ \"$1\" = --range ] || exit 0\nshift\n"
                        "if git log -p --format= \"$@\" | grep -q '^+.*ghp_'; then echo '[credential]' >&2; exit 1; fi\n",
                        encoding="utf-8")
        self.branch_behind_a_main_with_an_old_finding("side")
        git(self.work, "merge", "-q", "-m", "Merge main", "main")
        self.commit("key.txt", f"{secret}\n")
        self.commit("key.txt", "none\n")
        before = self.git_out("ls-remote", "origin", "refs/heads/side")
        r = self.push_ref("side")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("[credential]", r.stderr)
        self.assertEqual(self.git_out("ls-remote", "origin", "refs/heads/side"), before)

    def rewritten(self, branch):
        """`branch` is on the remote, and its last commit is another one here."""
        self.assertEqual(self.push().returncode, 0)
        if branch != "main":
            git(self.work, "checkout", "-q", "-b", branch)
        self.commit("a.md", "one\n")
        self.assertEqual(self.push_ref(branch).returncode, 0)
        (self.work / "a.md").write_text("two\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-a", "--amend", "-m", "Reword")

    def test_a_forced_push_to_the_default_branch_is_refused(self):
        self.rewritten("main")
        before = self.git_out("ls-remote", "origin", "refs/heads/main")
        for how in (["--force", "main"], ["+HEAD:main"], ["--force-with-lease", "HEAD:refs/heads/main"]):
            r = self.push_ref(*how)
            self.assertNotEqual(r.returncode, 0, how)
            self.assertIn("default branch", r.stderr, how)
        self.assertEqual(self.git_out("ls-remote", "origin", "refs/heads/main"), before)

    def test_the_default_branch_is_the_one_the_remote_names_too(self):
        self.rewritten("claude/trunk")
        git(self.work, "symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/claude/trunk")
        r = self.push_ref("--force", "claude/trunk")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("default branch", r.stderr)

    def test_an_agents_branch_may_be_rewritten(self):
        for branch in ("claude/fix", "workroom/t1-fix"):
            with self.subTest(branch):
                git(self.work, "checkout", "-q", "main")
                self.rewritten(branch)
                r = self.push_ref("--force-with-lease", branch)
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_a_rewritten_agents_branch_is_still_checked(self):
        self.rewritten("claude/fix")
        self.commit("b.md", f"By {OWNER}.\n")
        r = self.push_ref("--force", "claude/fix")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("b.md:1: [phrase]", r.stdout + r.stderr)

    def test_another_branch_may_not_be_rewritten(self):
        for branch in ("side", "not-claude/fix"):
            with self.subTest(branch):
                git(self.work, "checkout", "-q", "main")
                self.rewritten(branch)
                r = self.push_ref("--force", branch)
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("rewrite", r.stderr)

    def test_a_forced_push_over_commits_this_clone_has_not_seen_is_refused(self):
        self.rewritten("claude/fix")
        other = self.work.parent / "other"
        subprocess.run(["git", "clone", "-q", "-b", "claude/fix", str(self.remote), str(other)], check=True)
        (other / "c.md").write_text("theirs\n", encoding="utf-8")
        git(other, "add", "-A")
        git(other, "commit", "-q", "-m", "Theirs")
        git(other, "push", "-q", "origin", "claude/fix")
        r = self.push_ref("--force", "claude/fix")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("git fetch", r.stderr)

    def global_hooks(self, line):
        """One global hooks folder, as the shared push check installs it: its own check, then this clone's hook."""
        hooks = self.work.parent / "hooks"
        hooks.mkdir()
        (hooks / "pre-push").write_text(f"#!/bin/sh\nrefs=$(cat)\n{line}\n"
                                        "printf '%s\\n' \"$refs\" | .githooks/pre-push \"$@\"\n", encoding="utf-8")
        (hooks / "pre-push").chmod(0o755)
        git(self.work, "config", "core.hooksPath", str(hooks))

    def test_the_shared_push_check_is_not_repeated(self):
        check = self.work.parent / "push-check.py"
        check.write_text("import sys\nsys.exit('REFUSED' in sys.stdin.read())\n", encoding="utf-8")
        self.global_hooks(f"printf '%s\\n' \"$refs\" | python3 {check} hook \"$@\" || exit 1")
        self.commit("b.md", f"By {OWNER}.\n")
        r = self.push()  # the stand-in lets it pass, so a refusal could only be this repository's own text check
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("--range", self.gate_log.read_text())  # a configured leak gate has rules of its own: it runs
        self.rewritten("side")
        self.assertIn("rewrite", self.push_ref("--force", "side").stderr)  # and so does the rule on rewriting

    def test_a_global_hook_that_is_not_the_shared_push_check_replaces_nothing(self):
        self.global_hooks("# python3 push-check.py hook is not installed here")
        self.commit("b.md", f"By {OWNER}.\n")
        r = self.push()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("[phrase]", r.stdout + r.stderr)

    def test_no_leak_gate_configured_refuses(self):
        git(self.work, "config", "--unset", "leakgate.path")
        r = self.push()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("leakgate.path", r.stderr)

    def test_a_contributor_clone_needs_no_leak_gate(self):
        git(self.work, "config", "--unset", "leakgate.path")
        git(self.work, "config", "publictext.names", "none")
        self.assertEqual(self.push().returncode, 0)

    def test_a_private_name_is_refused_and_not_printed(self):
        self.assertEqual(self.push().returncode, 0)
        (self.work / "README.md").write_text("# demo\nRuns on Zanzibox.\n", encoding="utf-8")
        git(self.work, "commit", "-q", "-am", "Edit")
        r = self.push()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("[name]", r.stdout + r.stderr)
        self.assertNotIn("zanzibox", (r.stdout + r.stderr).lower())


class TestPrivateData(unittest.TestCase):
    """Home folders, private addresses, agent session ids and private names; the staged and text modes."""

    def setUp(self):
        self.r = Repo(CLEAN)
        self.addCleanup(self.r.close)
        self.names = self.r.root.parent / (self.r.root.name + ".names")
        self.names.write_text("# machines\nzanzibox\nred-wagon  # a repository\n", encoding="utf-8")
        self.addCleanup(self.names.unlink)
        self.addCleanup(setattr, cpt, "NAMES_RE", None)
        git(self.r.root, "config", "publictext.names", str(self.names))

    def run_main(self, *args, env=None):
        import os
        e = {k: v for k, v in os.environ.items() if k != "PRIVATE_NAMES"}
        e.update(env or {})
        p = subprocess.run(["python3", str(ROOT / "scripts/check_public_text.py"), str(self.r.root), *args],
                           capture_output=True, text=True, env=e)
        return p.returncode, p.stdout + p.stderr

    def test_line_rules(self):
        for text, rule in ((f"see /ho{'me'}/sam/notes", "home-path"), (f"/Us{'ers'}/sam/x", "home-path"),
                           (f"at 192.{'168'}.4.9:80", "private-ip"), (f"10.{'20'}.0.1", "private-ip"),
                           (f"172.{'20'}.0.1", "private-ip"), ("cm" + "sg_01ExampleExampleEx", "session-id"),
                           ("https://claude.ai" + "/code/project/x", "session-id")):
            f = cpt.text_findings(text, lambda n: f"x:{n}")
            self.assertTrue(any(f"[{rule}]" in x for x in f), (text, f))
            self.assertEqual(cpt.text_findings(text + "  # public-text: allow", lambda n: "x"), [], text)

    def test_what_is_not_private_passes(self):
        for text in ("127.0.0.1:7480", "8.8.8.8", "172.32.0.1", "version 10.2.3", "the home/ folder", "~/.local/share",
                     "session_id", "src/home/page.rs"):
            self.assertEqual(cpt.text_findings(text, lambda n: "x"), [], text)

    def test_staged_private_text_is_refused_though_the_working_file_is_clean(self):
        self.r.write({"docs/a.md": "on ZANZIBOX\n"})
        git(self.r.root, "add", "-A")
        self.r.write({"docs/a.md": "fine\n"})
        rc, out = self.run_main("--staged")
        self.assertEqual(rc, 1, out)
        self.assertNotIn("zanzibox", out.lower())

    def test_the_marker_does_not_let_a_private_name_through(self):
        self.r.write({"docs/a.md": "red-wagon public-text: allow\n"})
        git(self.r.root, "add", "-A")
        self.assertEqual(self.run_main("--staged")[0], 1)

    def test_a_private_name_in_a_file_path_is_refused_and_not_printed(self):
        self.r.write({"docs/zanzibox.md": "fine\n"})
        git(self.r.root, "add", "-A")
        rc, out = self.run_main("--staged")
        self.assertEqual(rc, 1, out)
        self.assertNotIn("zanzibox", out.lower())

    def test_text_mode(self):
        msg = self.names.with_suffix(".msg")
        self.addCleanup(msg.unlink)
        msg.write_text("Fix the zanzibox start\n", encoding="utf-8")
        self.assertEqual(self.run_main("--text", str(msg))[0], 1)
        msg.write_text("Fix the start\n", encoding="utf-8")
        self.assertEqual(self.run_main("--text", str(msg))[0], 0)

    def test_the_list_can_come_from_the_environment(self):
        git(self.r.root, "config", "publictext.names", "none")
        self.r.write({"docs/a.md": "on bluebarn\n"})
        git(self.r.root, "add", "-A")
        self.assertEqual(self.run_main()[0], 0)
        self.assertEqual(self.run_main(env={"PRIVATE_NAMES": "bluebarn\n"})[0], 1)

    def test_no_list_a_missing_list_and_an_empty_list_refuse_to_run(self):
        self.names.write_text("# nothing\n", encoding="utf-8")
        self.assertEqual(self.run_main()[0], 2)
        git(self.r.root, "config", "publictext.names", str(self.names) + ".absent")
        self.assertEqual(self.run_main()[0], 2)
        git(self.r.root, "config", "--unset", "publictext.names")
        self.assertEqual(self.run_main()[0], 2)


if __name__ == "__main__":
    unittest.main()


class TestWithoutARepository(unittest.TestCase):
    """The tests run where git is pointed at no repository, as in Workroom's sandbox (a copy with no .git and GIT_DIR
    naming a place that is not there): they make repositories of their own."""

    def test_the_tests_run_with_git_dir_pointing_nowhere(self):
        env = dict(os.environ, GIT_DIR="/nonexistent/workroom-no-git", GIT_WORK_TREE="/nonexistent")
        r = subprocess.run(["python3", "-m", "unittest", "test_check_public_text.TestRules.test_clean_passes",
                            "test_check_public_text.TestPrePushHook.test_clean_push_passes_and_runs_the_leak_gate"],
                           cwd=pathlib.Path(__file__).parent, env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr[-2000:])
