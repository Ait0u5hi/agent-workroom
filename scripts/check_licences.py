#!/usr/bin/env python3
"""Refuse a dependency whose licence is not on the allowed list (no GPL, AGPL or LGPL; none without a licence).

Reads `cargo metadata` for the Rust program and the npm lock file of the page's React program (crates/workroom/web-app), build
tools included. Exit 0: every dependency is allowed. Exit 1: one is not, or cargo failed."""
import json
import pathlib
import re
import subprocess
import sys

NPM_LOCK = pathlib.Path(__file__).resolve().parent.parent / "crates/workroom/web-app/package-lock.json"

ALLOWED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "Unicode-3.0", "0BSD",
           "CC0-1.0", "BSL-1.0", "MPL-2.0", "BlueOak-1.0.0"}


def allowed(expr):
    """Every AND part must offer at least one allowed OR choice."""
    parts = re.split(r"\s+AND\s+", expr.replace("/", " OR ").replace("(", " ").replace(")", " "))
    return all(any(c.strip() in ALLOWED for c in re.split(r"\s+OR\s+", p.strip())) for p in parts)


def cargo_metadata():
    """The workspace's `cargo metadata`, read offline first, so the check runs where there is no network (a sandbox
    with the registry bound read-only) and never fetches what it already has; asked online only when the local cache
    lacks something. None when both fail (cargo's words are printed)."""
    base = ["cargo", "metadata", "--format-version", "1", "--locked"]
    p = subprocess.run(base + ["--offline"], capture_output=True, text=True)
    if p.returncode != 0:
        p = subprocess.run(base, capture_output=True, text=True)
    if p.returncode != 0:
        print(p.stderr, file=sys.stderr)
        return None
    return json.loads(p.stdout)


def main():
    meta = cargo_metadata()
    if meta is None:
        return 1
    deps = [d for d in meta["packages"] if d["id"] not in set(meta["workspace_members"])]
    bad = [d for d in deps if not allowed(d.get("license") or "")]
    for d in bad:
        print(f"FAIL {d['name']} {d['version']}: {d.get('license') or 'no licence stated'}")
    print(f"check_licences: {len(deps)} Rust dependencies, {len(bad)} refused")
    npm = npm_packages()
    npm_bad = [(n, v, lic) for n, v, lic in npm if not allowed(lic)]
    for n, v, lic in npm_bad:
        print(f"FAIL {n} {v} (npm): {lic or 'no licence stated'}")
    print(f"check_licences: {len(npm)} npm packages, {len(npm_bad)} refused")
    return 1 if bad or npm_bad else 0


def npm_packages():
    """Every package in the page program's lock file: name, version, licence."""
    if not NPM_LOCK.exists():
        return []
    lock = json.loads(NPM_LOCK.read_text())
    out = []
    for where, p in lock.get("packages", {}).items():
        if not where:
            continue
        lic = p.get("license") or ""
        out.append((where.rsplit("node_modules/", 1)[-1], p.get("version", "?"), lic if isinstance(lic, str) else lic.get("type", "")))
    return out


if __name__ == "__main__":
    sys.exit(main())
