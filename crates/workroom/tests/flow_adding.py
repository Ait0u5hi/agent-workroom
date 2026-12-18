"""The flow check's `adding`, run by flow.py after its first walk, in the same Workroom. What the parts share is in flowlib.py."""
import os
import pathlib
from flowlib import check, git


def adding(h, base, home, repo):
    # Finding a project's folder without typing it, and making one: a scan, a listing, a clone, a new folder, and a
    # folder git does not track yet. Reads change nothing; each change is in the record.
    scan = h.ok("POST", "/api/projects/scan", {"root": str(base)})
    found = {f["path"]: f for f in scan["found"]}
    check(str(repo) in found and found[str(repo)]["project"] and found[str(repo)]["branch"] == "main" and not scan["cut"],
          "a scan finds the repository under a folder, with its branch, and knows it is a project", scan)
    listing = h.ok("POST", "/api/folders", {"path": str(base)})
    check(any(e["name"] == "repo" and e["git"] and e["project"] for e in listing["entries"]) and listing["parent"] == str(base.parent),
          "a listing of a folder marks git repositories and projects", listing)
    status, d = h.call("POST", "/api/folders", {"path": "relative/folder"})
    check(status == 400, "a listing takes an absolute folder only", d)
    for url in ["/etc", "file:///etc", "ext::sh -c id", "--upload-pack=id", "http://example.com/r.git", "git@host:-oProxyCommand=id"]:  # leak-gate: allow refused test address, no real host
        status, d = h.call("POST", "/api/projects/clone", {"url": url, "into": str(base)})
        check(status == 400 and "not a repository address" in d.get("error", ""), f"a clone of {url!r} is refused before git runs", d)
    status, d = h.call("POST", "/api/projects/clone", {"url": "https://example.com/team/repo.git", "into": str(base)})
    check(status == 409 and "there already" in d.get("error", ""), "a clone never goes into a folder that is there already", d)

    plain = base / "plain"
    plain.mkdir()
    (plain / "notes.md").write_text("words\n")
    (plain / "node_modules").mkdir()
    (plain / "node_modules" / "big.js").write_text("x\n")
    seen = h.ok("POST", "/api/projects/check", {"path": str(plain)})
    check(seen["ok"] and seen["track"] and seen["checks"][0]["status"] == "warn" and not (plain / ".git").exists(),
          "a folder git does not track passes the check, offered tracking, and checking changes nothing", seen)
    status, d = h.call("POST", "/api/projects", {"path": str(plain)})
    check(status == 400 and not (plain / ".git").exists(), "without start_tracking, such a folder is refused and left alone", d)
    p = h.ok("POST", "/api/projects", {"path": str(plain), "start_tracking": True})
    tracked = git(plain, "ls-files").split()
    check(p["base_branch"] == "main" and tracked == ["notes.md"], "with start_tracking it is tracked, its build output left out, and added", tracked)
    # A Rust project's folder is told about cargo's packages on this machine, which agents are not shown: a check has
    # no network. The offer is the exact setting, a read-only bind into the sandbox's home folder.
    rust = base / "rusty"
    rust.mkdir()
    (rust / "Cargo.toml").write_text("[package]\nname = \"rusty\"\n")
    cargo_home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
    seen = h.ok("POST", "/api/projects/check", {"path": str(rust)})
    tools = [c for c in seen["checks"] if c["name"] == "sandbox tools"]
    if (cargo_home / "registry").is_dir():
        fix = "\n".join(tools[0].get("fix", [])) if tools else ""
        check("cargo's downloaded packages" in (tools[0]["words"] if tools else "")
              and f"agent.extra_ro {(cargo_home / 'registry').resolve()}=/tmp/home/.cargo/registry" in fix
              and not any("Node.js" in c["words"] for c in tools),
              "a Rust project's folder is offered this machine's cargo packages, read-only, and nothing for Node.js", seen)
    else:
        print("  (this machine has no cargo packages: the offer is not looked for)")
    seen = h.ok("POST", "/api/projects/check", {"path": str(home)})
    check(not seen["ok"] and not seen["track"], "Workroom's own data folder is never offered tracking", seen)
    # A typed path is read as the folder pickers read one: from the home folder too.
    seen = h.ok("POST", "/api/projects/check", {"path": "~"})
    check(seen["path"] == str(pathlib.Path.home().resolve()) and not seen["track"],
          "a project's folder can be typed from the home folder (~), as the folder list takes it; the home folder itself is not offered tracking", seen)
    status, d = h.call("POST", "/api/projects/check", {"path": "relative/folder"})
    check(status == 400, "a relative path is not a project's folder", d)
    status, d = h.call("POST", "/api/projects", {"path": str(home), "start_tracking": True})
    check(status == 400 and "own data" in d.get("error", "") and not (home / ".git").exists(), "nor tracked when asked", d)
    status, d = h.call("POST", "/api/projects", {"path": str(base), "start_tracking": True})
    check(status == 400 and not (base / ".git").exists(), "nor is a folder that holds Workroom's data", d)

    made = h.ok("POST", "/api/projects/new-folder", {"parent": str(base), "name": "field notes"})
    check((pathlib.Path(made["path"]) / ".git").is_dir() and made["branch"] == "main", "a new folder is made and tracked from the start", made)
    for bad in ["../out", ".hidden", "a/b", ""]:
        status, d = h.call("POST", "/api/projects/new-folder", {"parent": str(base), "name": bad})
        check(status == 400, f"a new folder named {bad!r} is refused", d)
    status, d = h.call("POST", "/api/projects/new-folder", {"parent": str(repo), "name": "inner"})
    check(status == 400 and not (repo / "inner").exists(), "a new folder is not made inside a repository", d)
    status, d = h.call("POST", "/api/projects/new-folder", {"parent": str(home), "name": "x"})
    check(status == 400 and not (home / "x").exists(), "nor inside Workroom's own data", d)
    status, d = h.call("POST", "/api/projects/new-folder", {"parent": str(base), "name": "other"}, headers={"origin": "http://evil.example"})
    check(status == 403 and not (base / "other").exists(), "a new folder is made only from Workroom's own page", d)
    rec = (home / "record" / "ledger.ndjson").read_text()
    check('"project.track"' in rec and '"project.new_folder"' in rec, "starting to track and making a folder are in the record")
