#!/usr/bin/env python3
"""Write expected.jsonl from events.jsonl with Python's own json and hashlib, so the Rust code is judged by another
implementation. Run it only when events.jsonl changes."""
import hashlib
import json
import pathlib

here = pathlib.Path(__file__).parent


def canonical(entry):
    return json.dumps(entry, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


prev, out = "genesis", []
for line in (here / "events.jsonl").read_text(encoding="utf-8").splitlines():
    entry = json.loads(line)
    entry["prev_hash"] = prev
    prev = hashlib.sha256(canonical(entry).encode()).hexdigest()
    entry["hash"] = prev
    out.append(canonical(entry) + "\n")
(here / "expected.jsonl").write_text("".join(out), encoding="utf-8")
