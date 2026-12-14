#!/usr/bin/env python3
"""Refuse a change to the page's design files made here instead of at the design source.

crates/workroom/web/design holds copies of the design system's tokens.css and the shared app shell (shell.css),
exported by the design source with DESIGN-SOURCE beside them: the source commit, the system, the kernel version and one
sha256 per file. Each copy must still hash to its pin. Exit 0: every pinned file is as exported. Exit 1: one was
changed here or is missing. Whether a newer export exists is checked at the design source, not here."""
import hashlib
import pathlib
import sys

DESIGN = pathlib.Path(__file__).resolve().parent.parent / "crates/workroom/web/design"


def problems(folder):
    folder = pathlib.Path(folder)
    pin = folder / "DESIGN-SOURCE"
    if not pin.is_file():
        return ["DESIGN-SOURCE: missing"]
    pinned = {}
    for line in pin.read_text(encoding="utf-8").splitlines():
        key, _, rest = line.partition(" ")
        if key == "sha256":
            digest, _, name = rest.partition("  ")
            pinned[name] = digest
    if not pinned:
        return ["DESIGN-SOURCE: pins no files"]
    out = []
    for name, digest in pinned.items():
        copy = folder / name
        if not copy.is_file():
            out.append(f"{name}: missing")
        elif hashlib.sha256(copy.read_bytes()).hexdigest() != digest:
            out.append(f"{name}: changed here; change it at the design source and export again")
    return out


def main():
    found = problems(DESIGN)
    for p in found:
        print(f"FAIL {p}")
    print(f"check_design_copy: {len(found)} problem(s)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
