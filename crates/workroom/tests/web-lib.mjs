// The page's helpers that need no browser, judged here in Node: each file of web-app/src/lib named below is made
// JavaScript with the TypeScript the page is built with, then imported. A file named here imports nothing.
//   node web-lib.mjs                       (after `npm ci` in crates/workroom/web-app)
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const app = fileURLToPath(new URL("../web-app/", import.meta.url));
const ts = createRequire(join(app, "package.json"))("typescript");
const out = mkdtempSync(join(tmpdir(), "workroom-web-lib-"));
async function load(name) {
  const source = readFileSync(join(app, "src/lib", `${name}.ts`), "utf8");
  const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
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
} finally {
  rmSync(out, { recursive: true, force: true });
}
console.log(`web-lib: ${checks - failed.length} of ${checks} checks held${failed.length ? `; FAILED: ${failed.join("; ")}` : ""}`);
process.exit(failed.length ? 1 : 0);
