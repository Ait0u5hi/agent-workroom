"""The flow check's `backups` part, in a Workroom of its own: `flow.py WORKROOM --only backups` runs it alone.
What the parts share is in flowlib.py."""
import os, signal, sqlite3, stat, subprocess, time
from flowlib import check, new_repo, until, Workroom, WORKROOM


def backups(base, others):
    """Workroom backs up its own data once a day: a whole data folder of its own that checks out, readable by its
    owner only, the newest `backup.keep` kept; 0 makes none."""
    try:
        cfg_dir = base / "backup-settings"
        cfg_dir.mkdir()
        cfg = cfg_dir / "config.toml"
        cfg.write_text('# mine\n')
        (cfg_dir / "big.bin").write_bytes(b"x" * (17 << 20))
        clock_file = base / "backup-clock"
        clock_file.write_text("0")
        home, repo = base / "h-backup", new_repo(base / "repo-backup")
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock_file)}).start(); others.append(h)
        h.ok("POST", "/api/projects", {"path": str(repo)})

        made = lambda: [e["detail"] for e in h.entries("workroom.backup")]
        made_at_least = lambda n: until(lambda: [got for got in [made()] if len(got) >= n], f"backup {n} in the record", 30, 0.3)[0]

        got = made_at_least(1)
        first = got[0] if got else {}
        folder = home / "backups" / first.get("name", "?")
        r = subprocess.run([WORKROOM, "record", "verify", "--home", str(folder)], capture_output=True, text=True)
        con = sqlite3.connect(folder / "workroom.db")
        ok_db = con.execute("PRAGMA integrity_check").fetchone()[0]
        tables = {t for (t,) in con.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}
        con.close()
        check(first.get("bytes", 0) > 0 and r.returncode == 0 and "RESULT: INTACT" in r.stdout and ok_db == "ok" and {"tasks", "projects", "ledger_index"} <= tables,
              "soon after the start Workroom backs up its data: a data folder of its own whose record checks out against its database",
              str(first) + r.stdout[-300:])
        check(not (folder / "keys").exists() and not (folder / "hooks").exists() and (folder / "settings" / "config.toml").read_text() == "# mine\n" and not (folder / "settings" / "big.bin").exists()
              and (folder / "README.txt").exists() and not list((home / "backups").glob(".partial-*")),
              "it holds the settings folder (without a file far too large for one) and no key, and says how to go back to it")
        check(first.get("left_out") == ["settings/big.bin: larger than 16 MiB"],
              "the record says what was left out of the backup, and why", str(first.get("left_out")))
        modes = {stat.S_IMODE(os.stat(p).st_mode) for p in [folder, folder / "workroom.db", folder / "record", folder / "settings" / "config.toml"]}
        check(modes <= {0o700, 0o600}, "a backup is readable by its owner only", str(sorted(oct(m) for m in modes)))

        recent = h.ok("GET", "/api/health")["checks"]["backup:recent"][0]
        check(recent["status"] == "pass" and recent["observedValue"] is not None, "the health answer says the newest backup is recent", str(recent))
        h.ok("POST", "/api/settings", {"key": "backup.keep", "value": "2"})
        for day in (1, 2):
            clock_file.write_text(str(day * 24 * 3600 + 60))
            got = made_at_least(day + 1)
        names = sorted(p.name for p in (home / "backups").iterdir())
        check(len(got) == 3 and names == sorted([got[1]["name"], got[2]["name"]]) and got[2]["removed"] == [first.get("name")],
              "a backup is made each day, and the newest `backup.keep` are kept", f"{names} {got}")
        status, said = h.call("POST", "/api/settings", {"key": "backup.keep", "value": "many"})
        check(status == 400 and "whole number" in said.get("error", ""), "backup.keep takes a whole number", str(said))
        h.ok("POST", "/api/settings", {"key": "backup.keep", "value": "0"})
        clock_file.write_text(str(4 * 24 * 3600))
        time.sleep(5)  # several looks of the clock (one a second here) go by: no backup may come of them
        check(len(made()) == 3, "with backup.keep 0, none is made")
        h.kill(signal.SIGTERM)

        # A backup dated later than now (made while the clock was ahead) neither stops the next nor counts as recent.
        home = base / "h-backup-ahead"
        (home / "backups" / "20991231-000000").mkdir(parents=True)
        os.chmod(home, 0o700)
        h = Workroom(home).start(); others.append(h)
        got = until(lambda: [e["detail"] for e in h.entries("workroom.backup")], "a backup despite one dated 2099", 30, 0.3)
        recent = h.ok("GET", "/api/health")["checks"]["backup:recent"][0]
        check(got[0].get("name", "2099") < "2099" and (home / "backups" / got[0]["name"]).is_dir()
              and recent["status"] == "pass" and 0 <= recent["observedValue"] < 3600,
              "a backup dated in the future does not stop the next one, and its age is not taken for recent", f"{got} {recent}")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the backup checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
