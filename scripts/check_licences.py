#!/usr/bin/env python3
"""Refuse a dependency whose licence is not on the allowed list (no GPL, AGPL or LGPL; none without a licence).

Reads `cargo metadata`. Exit 0: every dependency is allowed. Exit 1: one is not, or cargo failed."""
import json
import re
import subprocess
import sys

ALLOWED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "Unicode-3.0", "0BSD",
           "CC0-1.0", "BSL-1.0", "MPL-2.0"}


def allowed(expr):
    """Every AND part must offer at least one allowed OR choice."""
    parts = re.split(r"\s+AND\s+", expr.replace("/", " OR ").replace("(", " ").replace(")", " "))
    return all(any(c.strip() in ALLOWED for c in re.split(r"\s+OR\s+", p.strip())) for p in parts)


def main():
    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], capture_output=True, text=True)
    if p.returncode != 0:
        print(p.stderr, file=sys.stderr)
        return 1
    meta = json.loads(p.stdout)
    deps = [d for d in meta["packages"] if d["id"] not in set(meta["workspace_members"])]
    bad = [d for d in deps if not allowed(d.get("license") or "")]
    for d in bad:
        print(f"FAIL {d['name']} {d['version']}: {d.get('license') or 'no licence stated'}")
    print(f"check_licences: {len(deps)} dependencies, {len(bad)} refused")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
