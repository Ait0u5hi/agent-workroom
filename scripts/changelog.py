#!/usr/bin/env python3
"""Changelog notes kept one file per change in docs/changes/ (see docs/changes/README.md), so pull requests never
conflict over the top of CHANGELOG.md.

usage: scripts/changelog.py check [ROOT]   say what is wrong with any note in ROOT/docs/changes (exit 1 if anything)
       scripts/changelog.py fold [ROOT]    move every note into CHANGELOG.md's "Unreleased" section, newest first
"""
import subprocess
import sys
from pathlib import Path

HEADING = "## Unreleased"


def notes(root):
    """The note files, newest first: by the time of the commit that added each (a file in no commit yet counts as
    newest), then by name."""
    found = sorted(p for p in (root / "docs" / "changes").glob("*.md") if p.name != "README.md")

    def added(p):
        try:
            out = subprocess.run(["git", "-C", str(root), "log", "--diff-filter=A", "--format=%ct", "-1", "--",
                                  str(p.relative_to(root))], capture_output=True, text=True, check=True).stdout.strip()
            return int(out) if out else float("inf")
        except (subprocess.CalledProcessError, FileNotFoundError, ValueError):
            return float("inf")

    return sorted(found, key=lambda p: (-added(p), p.name))


def problems(path):
    """What is wrong with one note: it must be one Markdown list item, its later lines indented under it."""
    text = path.read_text(encoding="utf-8")
    lines = text.rstrip("\n").split("\n")
    said = []
    if not text.strip():
        said.append("is empty")
    elif not lines[0].startswith("- "):
        said.append('does not start with "- " (one list item, as in CHANGELOG.md)')
    else:
        for n, line in enumerate(lines[1:], start=2):
            if line and not line.startswith("  "):
                said.append(f"line {n} is not indented under the item (start it with two spaces)")
                break
            if not line:
                said.append(f"line {n} is empty: a note is one list item")
                break
    return [f"{path.name}: {s}" for s in said]


def check(root):
    said = [s for p in notes(root) for s in problems(p)]
    for s in said:
        print(f"changelog: {s}", file=sys.stderr)
    return 1 if said else 0


def fold(root):
    found = notes(root)
    if check(root):
        return 1
    if not found:
        print("changelog: no notes in docs/changes/ to fold")
        return 0
    log = root / "CHANGELOG.md"
    lines = log.read_text(encoding="utf-8").split("\n")
    try:
        at = lines.index(HEADING)
    except ValueError:
        print(f'changelog: CHANGELOG.md has no "{HEADING}" heading', file=sys.stderr)
        return 1
    new = "\n".join(p.read_text(encoding="utf-8").rstrip("\n") for p in found).split("\n")
    if at + 1 < len(lines) and lines[at + 1] == "":
        lines[at + 2:at + 2] = new
    else:
        lines[at + 1:at + 1] = ["", *new]
    log.write_text("\n".join(lines), encoding="utf-8")
    for p in found:
        p.unlink()
    print(f"changelog: folded {len(found)} note(s) into CHANGELOG.md")
    return 0


def main(argv):
    if len(argv) < 2 or argv[1] not in ("check", "fold"):
        print(__doc__, file=sys.stderr)
        return 2
    root = Path(argv[2]) if len(argv) > 2 else Path(__file__).resolve().parent.parent
    return check(root) if argv[1] == "check" else fold(root)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
