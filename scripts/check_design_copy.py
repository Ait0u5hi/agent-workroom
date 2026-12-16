#!/usr/bin/env python3
"""Refuse a change to the page's design files made here instead of at the design source.

Two folders hold copies from the design source, each with a pin file beside it: the source commit and one sha256 per
file. crates/workroom/web/design holds the system's exported theme (theme.css, AI_RULES.md, registry-item.json), pinned
in DESIGN-SOURCE; web-app/src/components/workbench holds the shared React kit, pinned in KIT-SOURCE. Each copy must
still hash to its pin. Exit 0: every pinned file is as exported. Exit 1: one was changed here or is missing. Whether a
newer export exists is checked at the design source, not here."""
import hashlib
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Each copied folder and the name of its pin file.
COPIES = [(ROOT / "crates/workroom/web/design", "DESIGN-SOURCE"), (ROOT / "crates/workroom/web-app/src/components/workbench", "KIT-SOURCE")]


def problems(folder, pin_name="DESIGN-SOURCE"):
    folder = pathlib.Path(folder)
    pin = folder / pin_name
    if not pin.is_file():
        return [f"{pin_name}: missing"]
    pinned = {}
    for line in pin.read_text(encoding="utf-8").splitlines():
        key, _, rest = line.partition(" ")
        if key == "sha256":
            digest, _, name = rest.partition("  ")
            pinned[name] = digest
    if not pinned:
        return [f"{pin_name}: pins no files"]
    out = []
    for name, digest in pinned.items():
        copy = folder / name
        if not copy.is_file():
            out.append(f"{name}: missing")
        elif hashlib.sha256(copy.read_bytes()).hexdigest() != digest:
            out.append(f"{name}: changed here; change it at the design source and export again")
    return out


def main():
    found = [f"{folder.relative_to(ROOT)}/{p}" for folder, pin in COPIES for p in problems(folder, pin)]
    for p in found:
        print(f"FAIL {p}")
    print(f"check_design_copy: {len(found)} problem(s)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
