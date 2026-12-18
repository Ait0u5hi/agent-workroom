// What the page checks share leaves nothing behind when a check cannot start: a program that never says where it is,
// and one whose calls are refused, are each stopped, and their folders in /var/tmp removed, however the check ends.
// It needs no browser: each case is a Node process that boots a stand-in program, as a pages-*.mjs file would (its
// argv[2], so the eval gets a word before it).
//   node pages-kit.mjs WORKROOM
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const kit = path.join(import.meta.dirname, "kitpage.mjs");
const scratch = fs.mkdtempSync("/var/tmp/workroom-kit-check-");
let checks = 0, bad = 0;
const ok = (c, what, detail = "") => { checks++; console.log(`${c ? "ok    " : "FAILED"} ${what} ${c ? "" : `[${detail}]`}`); if (!c) bad++; };
// A stand-in for the program: a shell script that sleeps a number of seconds no other process here sleeps, so it can
// be found afterwards, after printing `says` (or nothing).
const standIn = (name, says, secs) => {
  const file = path.join(scratch, name);
  fs.writeFileSync(file, `#!/bin/sh\n${says ? `echo "${says}"\n` : ""}exec sleep ${secs}\n`, { mode: 0o755 });
  return file;
};
const left = (name) => fs.readdirSync("/var/tmp").filter((d) => d.startsWith(`workroom-${name}-`));
const running = (secs) => spawnSync("pgrep", ["-f", `^sleep ${secs}$`]).stdout.toString().trim();

try {
  for (const [name, says, secs, what] of [
    ["kit-silent", "", 7341, "a program that never says where it is"],
    ["kit-refused", "Workroom is at http://127.0.0.1:9/", 7342, "a program whose first call is refused"],
  ]) {
    const program = standIn(name, says, secs);
    const before = left(name);
    const run = spawnSync(process.execPath, ["--input-type=module", "-e",
      `const { bootWorkroom } = await import(${JSON.stringify(kit)}); await bootWorkroom(${JSON.stringify(name)});`, "kit", program], { encoding: "utf8", timeout: 60000 });
    // The stopped program ends a moment after the check does.
    for (const end = Date.now() + 5000; running(secs) && Date.now() < end;) await new Promise((r) => setTimeout(r, 50));
    const after = left(name).filter((d) => !before.includes(d));
    ok(run.status !== 0 && after.length === 0 && running(secs) === "",
      `${what}: the check ends failed, with the program stopped and its folder removed`,
      `exit ${run.status}, left ${JSON.stringify(after)}, still running ${running(secs)} ${(run.stdout + run.stderr).slice(-300)}`);
    if (running(secs)) execFileSync("pkill", ["-f", `^sleep ${secs}$`]);
    for (const d of after) fs.rmSync(path.join("/var/tmp", d), { recursive: true, force: true });
  }
} finally {
  fs.rmSync(scratch, { recursive: true, force: true });
}
console.log(`pages-kit: ${checks - bad} of ${checks} checks held`);
process.exit(bad ? 1 : 0);
