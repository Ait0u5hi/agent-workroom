// The page's helpers that need no browser, judged here in Node: each file of web-app/src/lib named below is made
// JavaScript with the TypeScript the page is built with, then imported. A file named here imports packages only (from
// web-app/node_modules, where the JavaScript is written), not other files of the page.
//   node web-lib.mjs                       (after `npm ci` in crates/workroom/web-app)
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const app = fileURLToPath(new URL("../web-app/", import.meta.url));
const ts = createRequire(join(app, "package.json"))("typescript");
mkdirSync(join(app, "node_modules/.cache"), { recursive: true });
const out = mkdtempSync(join(app, "node_modules/.cache/web-lib-"));
// `stubs`: for a file that imports other files of the page, what each of them is here instead ({ "./appState":
// "export const getAppState = () => null;" }): the file is judged alone.
async function load(name, stubs = {}, dir = "src/lib") {
  const source = readFileSync(join(app, dir, `${name}.ts`), "utf8");
  let js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
  for (const [from, text] of Object.entries(stubs)) {
    const stub = `${name}-stub-${from.replace(/\W/g, "")}.mjs`;
    writeFileSync(join(out, stub), text);
    js = js.replaceAll(`from "${from}"`, `from "./${stub}"`);
  }
  const file = join(out, `${name}.mjs`);
  writeFileSync(file, js);
  return import(pathToFileURL(file).href);
}

let checks = 0;
const failed = [];
function check(what, fn) {
  checks++;
  try { fn(); console.log(`ok     ${what}`); } catch (e) { failed.push(what); console.log(`FAILED ${what}\n${e.message}`); }
}

try {
  const wf = await load("workflowText");
  const long = "Read every change the agent made and say what it broke";
  check("a new id from a long name is at most 40 characters, as the program takes ids", () => {
    const first = wf.newId(long, []);
    assert.ok(first.length <= wf.MAX_WORD, first);
    let taken = [first];
    for (let i = 0; i < 12; i++) {
      const next = wf.newId(long, taken);
      assert.ok(next.length <= wf.MAX_WORD && /^[a-z][a-z0-9-]*[a-z0-9]$/.test(next) && !taken.includes(next), next);
      taken = [...taken, next];
    }
  });
  check("a numbered id keeps the name's start and its number", () => {
    assert.equal(wf.newId("New step", ["new-step"]), "new-step-2");
    assert.equal(wf.newId("New step", ["new-step", "new-step-2"]), "new-step-3");
    assert.equal(wf.numbered("a".repeat(40), 12), `${"a".repeat(37)}-12`);
    assert.equal(wf.numbered(`${"a".repeat(37)}-bc`, 2), `${"a".repeat(37)}-2`, "a dash left at the cut is not kept");
  });
  check("an id from a name with no letters, or none at all, is a word still", () => {
    assert.equal(wf.newId("123 !!", []), "step");
    assert.equal(wf.newId("", ["step"]), "step-2");
  });
  check("a step whose id its old name gave follows a new name until it is saved, a long name's too", () => {
    const id = wf.newId(long, [wf.newId(long, [])]);
    assert.equal(wf.renamable({ id }, long, []), true);
    assert.equal(wf.renamable({ id }, long, [id]), false);
    assert.equal(wf.renamable({ id: "something-else" }, long, []), false);
    assert.equal(wf.renamable({ id: "new-step-2" }, "New step", []), true);
  });
  check("a workflow is never given the id default, nor a free word past 40 characters", () => {
    assert.equal(wf.workflowId("Default", []), "default-2");
    assert.ok(wf.freeWord(["x".repeat(40)], "x".repeat(40)).length <= wf.MAX_WORD);
  });
  check("the example's check field starts from a project's check command only when it is one line, tabs and all", () => {
    assert.equal(wf.checkPrefill("  make test \n"), "make test");
    assert.equal(wf.checkPrefill("make\ttest"), "make\ttest");
    assert.equal(wf.checkPrefill("npm ci\nnpm test"), "");
    assert.equal(wf.checkPrefill("a\r\nb"), "");
    assert.equal(wf.checkPrefill(undefined), "");
  });
  check("a copy comments out the whole schedules block: indented, a list at column 0, or a flow list over lines", () => {
    const head = "schema: 1\nid: a\nname: A\nstart: todo\n\n";
    const steps = "steps:\n  - id: todo\n    name: To do\n    category: backlog\n";
    for (const block of [
      "schedules:\n  - id: morning\n    cron: \"0 9 * * *\"\n",
      "schedules:\n- id: morning\n  cron: \"0 9 * * *\"\n\n- id: evening   # late\n  cron: \"0 18 * * *\"\n",
      "schedules: [\n  {id: morning, cron: \"0 9 * * *\"},\n  {id: \"a]b\", cron: \"0 18 * * *\"}  # ] in a comment\n]\n",
      "schedules: [{id: morning, cron: \"0 9 * * *\"}]\n",
    ]) {
      const out = wf.copyText(head + block + "\n" + steps, "b", "B").split("\n");
      const at = out.findIndex((l) => l.startsWith("# schedules:"));
      const end = out.indexOf("steps:");
      assert.ok(at > 0 && end > at, out.join("\n"));
      for (const l of out.slice(at, end)) assert.ok(l === "" || l.startsWith("# "), `${JSON.stringify(l)} in\n${out.join("\n")}`);
      assert.equal(out.slice(end).join("\n"), steps, out.join("\n"));
      assert.ok(out.includes("id: b") && out.includes("name: B"), out.join("\n"));
    }
  });
  const time = await load("time");
  const now = 1_800_000_000;
  check("a short age is said in the fewest letters, and a missing time says nothing", () => {
    assert.deepEqual([0, 59, 60, 3599, 3600, 86399, 86400 * 3].map((d) => time.ago(now - d, now)), ["0s", "59s", "1m", "59m", "1h", "23h", "3d"]);
    assert.equal(time.ago(now + 30, now), "0s", "a time still to come");
    assert.equal(time.ago(undefined, now), "");
    assert.equal(time.ago(0, now), "");
  });
  check("how far a time is, in words, either way", () => {
    assert.equal(time.rel(now - 30, now), "just now");
    assert.equal(time.rel(now + 30, now), "in under a minute");
    assert.equal(time.rel(now - 300, now), "5 min ago");
    assert.equal(time.rel(now + 3 * 3600 + 20 * 60, now), "in 3 h 20 min");
    assert.equal(time.rel(now - 3 * 86400, now), "3 days ago");
  });
  const words = await load("words", { "./appState": "export const getAppState = () => null;", "./time": "export const restEnds = () => '';" });
  check("an item merged or discarded by hand after its workflow flagged it, or asked, no longer waits on the person", () => {
    const flagged = JSON.stringify({ waiting: "flagged", why: "the step's agent did not start" });
    assert.equal(words.stageOf({ state: "idle", flow: flagged }), "yours", "open and flagged, it waits on the person");
    assert.equal(words.stageOf({ state: "new", flow: JSON.stringify({ waiting: "asked" }) }), "yours", "asked before its first turn too");
    assert.equal(words.stageOf({ state: "merged", flow: flagged }), "finished");
    assert.equal(words.stageOf({ state: "discarded", flow: JSON.stringify({ waiting: "asked" }) }), "other");
  });
  // The theme's role classes the page's source uses are built into ui.css: a class with no rule draws nothing (a
  // status pill with no fill) and nothing else says so.
  check("every class of a theme role the page uses (bg-wb-s-green-bg and the like) has a rule in the built ui.css", () => {
    const css = readFileSync(fileURLToPath(new URL("../web/ui.css", import.meta.url)), "utf8");
    const used = new Set();
    const walk = (dir) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const f = join(dir, e.name);
        if (e.isDirectory()) walk(f);
        else if (/\.(tsx|ts)$/.test(e.name)) for (const m of readFileSync(f, "utf8").matchAll(/(?<![\w-])(?:[a-z-]+:)*(?:bg|text|border|ring|fill|stroke|outline)-wb-[a-z-]+(?:\/\d+)?(?![\w-])/g)) used.add(m[0]);
      }
    };
    walk(join(app, "src"));
    const esc = (c) => c.replace(/[:/]/g, (x) => `\\${x}`);
    const missing = [...used].filter((c) => !css.includes(`.${esc(c)}`));
    assert.ok(used.size > 10, `only ${used.size} found`);
    assert.deepEqual(missing, []);
  });
  const wbId = await load("id", {}, "src/components/workbench");
  check("newId returns unique ids even when crypto.randomUUID is absent (plain-HTTP LAN origins)", () => {
    const prev = globalThis.crypto?.randomUUID;
    const desc = Object.getOwnPropertyDescriptor(globalThis.crypto, "randomUUID");
    try {
      Object.defineProperty(globalThis.crypto, "randomUUID", { value: undefined, configurable: true });
      const a = wbId.newId();
      const b = wbId.newId();
      assert.ok(a && b && a !== b, `${a} vs ${b}`);
    } finally {
      if (desc) Object.defineProperty(globalThis.crypto, "randomUUID", desc);
      else if (prev) Object.defineProperty(globalThis.crypto, "randomUUID", { value: prev, configurable: true });
    }
  });
} finally {
  rmSync(out, { recursive: true, force: true });
}
console.log(`web-lib: ${checks - failed.length} of ${checks} checks held${failed.length ? `; FAILED: ${failed.join("; ")}` : ""}`);
process.exit(failed.length ? 1 : 0);
