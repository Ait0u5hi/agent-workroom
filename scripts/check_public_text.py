#!/usr/bin/env python3
"""Check that the repository reads as an open project: text written for an outside reader.

This repository is public. The leak gate run before publishing looks for private names, paths and
secrets; this check looks for text written for insiders, which is not secret but is not written
for a reader of an open project either. It refuses (exit 1), naming file:line and the rule:

  phrase      internal-voice phrases: "the owner", "owner's", "our private", "our tools",
              "our fleet", "private while" (any letter case, whole words). A phrase is found
              across a line break (also when each line starts with a comment or quote marker:
              #, //, --, ;, *, >), extra, no-break or zero-width spaces, soft hyphens, HTML
              entities and tags, inline code marks, Markdown links (inline or reference), a
              table-cell bar, a backslash, or a hyphen or dash between its words, with a
              typographic or full-width apostrophe, and when a hyphen follows it (the owner-led).
              In code files (anything but .md, .mdx, .txt, .rst and suffix-less files such as
              LICENSE) an underscore is part of a name, so snake_case names such as our_tools
              pass; in prose and commit messages it is an emphasis mark and does not.
              The finding names the phrase's first line;
  library-id  ids of a private research library: cl-/q-/an-/src- followed by 8 letters or
              digits, in any letter case;
  card-id     a 12-character hex token with at least one letter and one digit (the shape of an
              internal work-card id), outside fenced code blocks and outside URLs;
  home-path   a path inside a named person's home folder (/home/NAME/, /Users/NAME/);
  private-ip  an address from the private ranges 10/8, 172.16/12 and 192.168/16;
  session-id  an id or link of an agent session or chat (session_..., cse_..., cmsg_..., chan_...,
              claude.ai/code/ and claude.ai/chat/ links);
  name        a name from the maintainer's private list (see "Private names"). The name itself is
              never printed, because build logs of a public repository are public too;
  file        a tracked file outside the public allowlist (ALLOWED below);
  commit      any of the text rules above in a commit message of the change, and in the files
              each of those commits changes (as they are in that commit, so text added by one
              commit and removed by the next is still found): by default the commits of
              origin/main..HEAD when origin/main exists; with --range, the commits
              `git log <range...>` lists (the pre-push hook passes the commits being pushed).

Private names. The names to keep out (machines, private repositories, people) cannot be listed in
a public repository, since the list would publish them. They come from outside it: the environment
variable PRIVATE_NAMES (the list itself, for CI) or the file named by the git config key
publictext.names. One name per line, "#" starts a comment, whole words, any letter case. The config
value "none" says this clone has no list, which is right for an outside contributor. With neither
set the check refuses to run (exit 2), so a forgotten setup is never read as "clean".

To let one line through, end it with the marker `public-text: allow` (in Markdown, inside an HTML
comment: <!-- public-text: allow -->). The marker lets exactly that line through, never the next. It never lets a private name through.

Every tracked file that is text is scanned, whatever its suffix: UTF-16 with a byte-order mark,
otherwise anything with no NUL byte (UTF-8, or Latin-1 when it is not valid UTF-8). Binary files
are only held to the allowlist. With --rev, the files of that commit are checked instead of the
working tree (the pre-push hook passes each pushed commit). This file and its tests name the phrases they
look for, so only the private-name and file rules apply to them.

With --staged, the staged files are checked (the pre-commit hook). With --text FILE ("-" for standard
input), only that text is: a commit message, or a pull request's title and body.

Usage: check_public_text.py [repo-root] [--staged | --text FILE | --rev REV] [--range REV...]   Exit 0 clean, 1 findings, 2 usage or git error.
"""
import fnmatch
import html
import os
import pathlib
import re
import subprocess
import sys

ALLOWED = (
    "README.md", "LICENSE", "NOTICE", "SECURITY.md", "CONTRIBUTING.md", "CHANGELOG.md",
    "CODE_OF_CONDUCT.md", "AGENTS.md", "Makefile", ".gitignore", ".gitattributes", ".github/*", ".githooks/*",
    "docs/*", "scripts/*", "tests/*", "crates/*", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
    "deny.toml",
)
SELF = ("scripts/check_public_text.py", "tests/checks/test_check_public_text.py")
ALLOW_MARKER = "public-text: allow"

PHRASES = ("the owner", "owner's", "our private", "our tools", "our fleet", "private while")
# Between words: any run of whitespace (a line break, a no-break space) and Markdown emphasis marks.
# Between words: whitespace (a line break, a no-break space), emphasis and inline-code marks, a
# table-cell bar, a backslash, a hyphen or dash. An underscore joins only in prose (see below).
_GAP_CODE = r"(?:[\s\u00a0*~`|\\\-\u2010\u2011\u2012\u2013\u2014\u2015])+"
_GAP_PROSE = r"(?:[\s\u00a0*_~`|\\\-\u2010\u2011\u2012\u2013\u2014\u2015])+"
_APOS = "['\u2018\u2019\u02bc\uff07]"


def _phrase_re(gap, edge):
    alt = "|".join(gap.join(re.escape(w).replace("'", _APOS) for w in p.split(" ")) for p in PHRASES)
    return re.compile(r"(?i)(?<!" + edge + r")(?:" + alt + r")(?!" + edge + r")")


# Word edges: a letter or digit always continues a word; in code an underscore does too.
PHRASE_RE = _phrase_re(_GAP_PROSE, r"[A-Za-z0-9]")
PHRASE_RE_CODE = _phrase_re(_GAP_CODE, r"[A-Za-z0-9_]")
PROSE_SUFFIXES = {".md", ".mdx", ".txt", ".rst", ""}
LIBRARY_RE = re.compile(r"(?i)(?<![\w-])(?:cl|q|an|src)-[a-z0-9]{8}(?![\w-])")
CARD_RE = re.compile(r"(?i)(?<![0-9a-z])(?=[0-9a-f]{0,11}[a-f])(?=[0-9a-f]{0,11}[0-9])[0-9a-f]{12}(?![0-9a-z])")
HOME_RE = re.compile(r"(?<![\w.])/(?:home|Users)/[A-Za-z_][\w.-]*(?=/|\b)")
IP_RE = re.compile(r"(?<![\d.])(?:10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])|192\.168)\.\d{1,3}\.\d{1,3}(?![\d.]*\d)")
SESSION_RE = re.compile(r"(?<![A-Za-z0-9])(?:session|cse|cmsg|chan)_[A-Za-z0-9]{16,}|claude\.ai/(?:code|chat)/[\w/-]+")
LINE_RULES = (("home-path", HOME_RE), ("private-ip", IP_RE), ("session-id", SESSION_RE))
NAMES_RE = None  # set by load_names()
URL_RE = re.compile(r"https?://\S+")
FENCE_RE = re.compile(r"^\s*(```|~~~)")
ZERO_WIDTH_RE = re.compile("[\u200b\u200c\u200d\u2060\ufeff\u00ad]")
LINK_RE = re.compile(r"\[([^\]]*)\](?:\([^)]*\)|\[[^\]]*\])")
TAG_RE = re.compile(r"</?[A-Za-z][^>]*>")
# A comment or quote marker at the start of a line: #, //, --, ;, a block-comment *, > (nested).
PREFIX_RE = re.compile(r"^\s*(?:#+|//+|--|;+|\*+(?!\*)|>(?:\s*>)*)[ \t]?")


def load_names(root):
    """Set NAMES_RE from PRIVATE_NAMES or the file in git config publictext.names. Returns a note for
    the result line. Raises RuntimeError when neither is set, or when the list is missing or empty."""
    global NAMES_RE
    text = os.environ.get("PRIVATE_NAMES", "")
    if not text.strip():
        p = subprocess.run(["git", "-C", str(root), "config", "--get", "publictext.names"],
                           capture_output=True, text=True)
        value = p.stdout.strip()
        if value == "none":
            NAMES_RE = None
            return " (no private-name list)"
        if not value:
            raise RuntimeError("publictext.names is not set: run `make setup` (see CONTRIBUTING.md)")
        try:
            text = pathlib.Path(value).expanduser().read_text(encoding="utf-8")
        except OSError as e:
            raise RuntimeError(f"cannot read the private-name list: {e.strerror}") from None
    names = [n for n in (ln.split("#", 1)[0].strip() for ln in text.splitlines()) if n]
    if not names:
        raise RuntimeError("the private-name list is empty")
    NAMES_RE = re.compile(r"(?i)(?<![A-Za-z0-9])(?:" + "|".join(map(re.escape, names)) + r")(?![A-Za-z0-9])")
    return f" ({len(names)} private names)"


def phrase_line(line):
    """The line as phrase matching sees it: entities decoded, zero-width characters and link
    syntax removed, and a leading comment or quote marker dropped, so that a phrase wrapped over
    two comment lines reads as one."""
    line = TAG_RE.sub("", line)
    line = ZERO_WIDTH_RE.sub("", html.unescape(line))
    line = LINK_RE.sub(r"\1", line)
    return PREFIX_RE.sub("", line, count=1)


def text_findings(text, where, code_aware=True, prose=True):
    """Findings for one text. `where(n)` names line n (1-based). Phrases are matched over the whole
    text, so one split across lines is found; ids are matched line by line."""
    out, fenced, kept = [], False, []
    for n, line in enumerate(text.splitlines(), 1):
        if NAMES_RE and NAMES_RE.search(ZERO_WIDTH_RE.sub("", line)):
            out.append((n, f"{where(n)}: [name] a private name (not shown)"))
        if ALLOW_MARKER not in line:
            for rule, rx in LINE_RULES:
                out += [(n, f"{where(n)}: [{rule}] {m.group(0)!r}") for m in rx.finditer(line)]
        if code_aware and FENCE_RE.match(line):
            fenced = not fenced
            kept.append("")
            continue
        if ALLOW_MARKER in line:
            kept.append("")
            continue
        kept.append(phrase_line(line))
        for m in LIBRARY_RE.finditer(line):
            out.append((n, f"{where(n)}: [library-id] {m.group(0)!r}"))
        if not fenced:
            bare = URL_RE.sub(" ", line)
            for m in CARD_RE.finditer(bare):
                out.append((n, f"{where(n)}: [card-id] {m.group(0)!r}"))
    joined = "\n".join(kept)
    for m in (PHRASE_RE if prose else PHRASE_RE_CODE).finditer(joined):
        n = joined.count("\n", 0, m.start()) + 1
        shown = re.sub(r"\s+", " ", m.group(0))
        out.append((n, f"{where(n)}: [phrase] {shown!r}"))
    return [f for _, f in sorted(out, key=lambda x: x[0])]


def git(root, *args):
    p = subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)}: {p.stderr.strip()}")
    return p.stdout


def decode(data):
    """The text of a file's bytes, or None when it is binary."""
    if data[:2] in (b"\xff\xfe", b"\xfe\xff"):
        try:
            return data.decode("utf-16")
        except UnicodeDecodeError:
            return None
    if b"\0" in data:
        return None
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return data.decode("latin-1")


def git_bytes(root, *args):
    p = subprocess.run(["git", "-C", str(root), *args], capture_output=True)
    if p.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)}: {p.stderr.decode('utf-8', 'replace').strip()}")
    return p.stdout


def staged(root):
    """(path, bytes or None) for every staged added, copied, modified or renamed file."""
    for rel in git(root, "diff", "--cached", "--name-only", "-z", "--diff-filter=ACMR").split("\0"):
        if rel:
            mode = git(root, "ls-files", "-s", "--", rel).split(" ", 1)[0]
            yield rel, (git_bytes(root, "show", f":{rel}") if mode.startswith("100") else None)


def tracked(root, rev):
    """(path, bytes or None) for every tracked file: the working tree, or the commit `rev`.
    None marks a file that is not read (a symlink or a submodule)."""
    if rev is None:
        for rel in git(root, "ls-files", "-z").split("\0"):
            if rel:
                path = pathlib.Path(root) / rel
                ok = path.is_file() and not path.is_symlink()
                yield rel, (path.read_bytes() if ok else None)
        return
    for entry in git_bytes(root, "ls-tree", "-r", "-z", rev).split(b"\0"):
        if not entry:
            continue
        meta, _, rel = entry.partition(b"\t")
        mode, kind, sha = meta.split()
        data = git_bytes(root, "cat-file", "blob", sha.decode()) if kind == b"blob" and mode != b"120000" else None
        yield rel.decode("utf-8", "surrogateescape"), data


def file_findings(rel, text, label=None):
    if rel in SELF:  # names its own rules' phrases; private names are still refused
        return [f"{label or ''}{rel}:{n}: [name] a private name (not shown)"
                for n, line in enumerate(text.splitlines(), 1) if NAMES_RE and NAMES_RE.search(line)]
    suffix = pathlib.PurePosixPath(rel).suffix
    return text_findings(text, lambda n: f"{label or ''}{rel}:{n}", code_aware=suffix in {".md", ".mdx"},
                         prose=suffix in PROSE_SUFFIXES)


def changed_files(root, sha):
    """(path, bytes) for each file the commit adds or modifies, as it is in that commit."""
    out = git_bytes(root, "diff-tree", "-r", "--root", "--no-commit-id", "-z", "--diff-filter=AM",
                    "--raw", sha)
    fields = out.split(b"\0")
    for meta, rel in zip(fields[0::2], fields[1::2]):
        if not meta:
            continue
        parts = meta.split()
        new_mode, new_sha = parts[1], parts[3]
        if new_mode in (b"120000", b"160000"):
            continue
        yield rel.decode("utf-8", "surrogateescape"), git_bytes(root, "cat-file", "blob", new_sha.decode())


def files_findings(files):
    findings = []
    for rel, data in files:
        if NAMES_RE and NAMES_RE.search(rel):
            findings.append("(a file path): [name] a private name (not shown)")
            continue
        if not any(fnmatch.fnmatchcase(rel, pat) for pat in ALLOWED):
            findings.append(f"{rel}: [file] not in the public allowlist (scripts/check_public_text.py ALLOWED)")
        text = None if data is None else decode(data)
        if text is not None:
            findings += file_findings(rel, text)
    return findings


def check(root, rev_range=None, rev=None):
    root = pathlib.Path(root)
    findings = files_findings(tracked(root, rev))
    if rev_range:
        has_base, log_args = True, list(rev_range)
    else:
        has_base = subprocess.run(["git", "-C", str(root), "rev-parse", "--verify", "-q", "origin/main"],
                                  capture_output=True).returncode == 0
        log_args = ["origin/main..HEAD"]
    if has_base:
        log = git(root, "log", "--format=%H%x00%B%x01", *log_args)
        for entry in log.split("\x01"):
            sha, _, msg = entry.strip("\n").partition("\x00")
            if not sha:
                continue
            findings += [f.replace(": [", ": [commit ", 1) for f in
                         text_findings(msg, lambda n, s=sha: f"commit {s[:12]} line {n}", code_aware=False)]
            for rel, data in changed_files(root, sha):
                if NAMES_RE and NAMES_RE.search(rel):
                    findings.append(f"commit {sha[:12]} (a file path): [name] a private name (not shown)")
                    continue
                text = decode(data)
                if text is not None:
                    findings += file_findings(rel, text, label=f"commit {sha[:12]} ")
    return findings, has_base


def main(argv):
    args = argv[1:]
    rev_range, rev = None, None
    only_staged = "--staged" in args
    args = [a for a in args if a != "--staged"]
    text_file = None
    if "--text" in args:
        i = args.index("--text")
        if i + 1 >= len(args):
            print("check_public_text: --text needs a file", file=sys.stderr)
            return 2
        text_file = args[i + 1]
        args = args[:i] + args[i + 2:]
    if "--rev" in args:
        i = args.index("--rev")
        if i + 1 >= len(args) or args[i + 1].startswith("--"):
            print("check_public_text: --rev needs a revision", file=sys.stderr)
            return 2
        rev = args[i + 1]
        args = args[:i] + args[i + 2:]
    if "--range" in args:
        i = args.index("--range")
        rev_range, args = args[i + 1:], args[:i]
        if not rev_range:
            print("check_public_text: --range needs at least one revision argument", file=sys.stderr)
            return 2
    if len(args) > 1:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    root = args[0] if args else "."
    try:
        names_note = load_names(root)
        if text_file is not None:
            text = sys.stdin.read() if text_file == "-" else pathlib.Path(text_file).read_text(encoding="utf-8")
            findings, has_base = text_findings(text, lambda n: f"text line {n}", code_aware=False), True
        elif only_staged:
            findings, has_base = files_findings(staged(root)), True
        else:
            findings, has_base = check(root, rev_range, rev)
    except (RuntimeError, OSError) as e:
        print(f"check_public_text: {e}", file=sys.stderr)
        return 2
    for f in findings:
        print(f"FAIL {f}")
    note = names_note + ("" if has_base else " (no origin/main: commit messages not checked)")
    if findings:
        print(f"check_public_text: {len(findings)} finding(s){note}")
        return 1
    print(f"check_public_text: clean{note}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
