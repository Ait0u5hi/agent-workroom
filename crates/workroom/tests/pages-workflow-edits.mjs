// The Workflows editor where its changes meet the program's rules, and the places the page writes in the address, a
// part for each case: each part says what it holds, and one that breaks does not stop the next.
//   node pages-workflow-edits.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-workflow-edits");
const { b, ok, get, post } = w;
const pid = w.project.id;
const node = (id) => `.react-flow__node[data-id="${id}"]`;
const view = (id, org = "default") => get(`/api/orgs/${org}/workflows/${id}`);
const hash = () => b.evaluate("location.hash");
const toast = () => b.evaluate("document.querySelector('#toast')?.hidden ? '' : document.querySelector('#toast')?.innerText ?? ''");
// A menu item, a dialog's button or any element by its words, clicked.
const press = async (css, words) => {
  await b.until(`[...document.querySelectorAll(${JSON.stringify(css)})].some((e) => e.innerText.trim() === ${JSON.stringify(words)})`, `${words} to be there`);
  await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(css)})].find((e) => e.innerText.trim() === ${JSON.stringify(words)}).click()`);
  await sleep(250);
};
// A field that is kept when it is left: typed, then Enter.
const fill = async (css, text) => { await b.type(css, text); await b.key("Enter"); await sleep(150); };
const saved = () => b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save");
// The page's requests whose body or address matches, answered `ms` later than the program answers them, `times` times.
const slow = (match, ms, times = 1) => b.evaluate(`(() => {
  const f = window.__fetch ?? window.fetch; window.__fetch = f; let left = ${times};
  window.fetch = async (u, o) => {
    const r = await f(u, o);
    if (left > 0 && (${match})(String(u), o?.method ?? "GET", String(o?.body ?? ""))) { left--; await new Promise((ok) => setTimeout(ok, ${ms})); }
    return r;
  };
})()`);
const head = (id, name) => `schema: 1\nid: ${id}\nname: ${name}\nstart: draft\n\nsteps:\n`;
const STEPS = `  - id: draft
    name: Draft
    category: active
    outcomes:
      next: check
  - id: check
    name: Check
    category: active
  - id: tidy
    name: Tidy
    category: active
    on:
      turn_end:
        - move_to: gone
  - id: gone
    name: Gone
    category: done
`;
// A workflow of the built-in organization, written through the API and opened on the page.
const fresh = async (id, text = head(id, id) + STEPS) => {
  await post("/api/orgs/default/workflows", { text });
  await b.goto(`${w.url}#workflows/default/${id}`);
  await b.wait(node("draft"), 20000);
  await sleep(300);
};
let org2 = "letters-desk";
// Each part on its own: one that breaks is counted, and the next still runs.
const part = async (what, fn) => { try { await fn(); } catch (e) { ok(false, `${what} ran to its end`, e.stack ?? String(e)); } };
try {
  await part("a late reading", async () => {
    // A late reading of an older text is dropped: it would put back the steps as they were before a later change, and the
    // next step added would take an id used already.
    await fresh("late-reading");
    await slow(`(u, m, body) => body.includes('"check":true')`, 2500);
    await b.click("#wf-add-step");
    await b.wait(node("new-step"));
    await sleep(700); // the check of this text is asked, and its answer held back
    await b.click("#wf-add-step");
    await b.wait(node("new-step-2"));
    await sleep(3200); // the held answer comes back, after the answer about the newer text
    ok(await b.visible(node("new-step-2")), "a reading of an older text that comes back late does not take away a step added since");
    await b.click("#wf-add-step");
    await b.wait(node("new-step-3"), 5000).catch(() => {});
    await b.click("#wf-save");
    await saved().catch(() => {});
    const late = await view("late-reading");
    ok(JSON.stringify(late.workflow?.steps.map((s) => s.id)) === JSON.stringify(["draft", "check", "tidy", "gone", "new-step", "new-step-2", "new-step-3"]),
      "the next step added takes a new id, and Save writes all three", late.text);
  });
  await part("outcome words", async () => {
    // An outcome word follows the program's rule: no underscore, at most 40 characters.
    await fresh("outcome-words");
    await b.evaluate(`document.querySelector(${JSON.stringify(node("draft"))}).click()`);
    await b.wait("#wf-word-next");
    await b.evaluate("document.querySelector('#toast').hidden = true");
    await fill("#wf-word-next", "go_on");
    await sleep(300);
    ok(!(await b.evaluate("!!document.querySelector('[data-outcome=go_on]')")) && /dashes/.test(await toast()),
      "an outcome word with an underscore is refused on the page, in the program's words", await toast());
    await fill("#wf-word-next", "a".repeat(41));
    await sleep(300);
    ok(!(await b.evaluate(`!!document.querySelector('[data-outcome=${"a".repeat(41)}]')`)) && (await b.evaluate("!!document.querySelector('[data-outcome=next]')")),
      "an outcome word longer than 40 is refused");
    await fill("#wf-word-next", "go-on");
    await b.wait("[data-outcome=go-on]", 5000);
    ok(true, "a word of letters and dashes is taken");
  });
  await part("a value before a comment", async () => {
    // A value written where a key had none but a comment: a space is kept between them, or both would be read as the value.
    await fresh("value-comment");
    await b.tap("#wf-tab-text");
    await b.wait("#wf-text");
    await b.type("#wf-text", (await view("value-comment")).text.replace("    name: Check\n", "    name:   # named later\n"));
    await sleep(600);
    await b.tap("#wf-tab-graph");
    await b.wait(node("check"));
    await b.evaluate(`document.querySelector(${JSON.stringify(node("check"))}).click()`);
    await b.wait("#wf-step-name");
    await fill("#wf-step-name", "Checking");
    await sleep(300);
    await b.click("#wf-save");
    await saved().catch(() => {});
    const vc = await view("value-comment");
    ok(vc.workflow?.steps.find((s) => s.id === "check")?.name === "Checking" && vc.text.includes("name:   Checking # named later"),
      "a name given in the panel to a key with only a comment keeps the comment apart", vc.text);
  });
  await part("a step removed", async () => {
    // A step removed that a step's only action moves to: the action goes, and the trigger left with none with it.
    await fresh("remove-target");
    await b.evaluate(`document.querySelector(${JSON.stringify(node("gone"))}).click()`);
    await press("#wf-panel button", "Remove step");
    await press("[role=alertdialog] button", "Remove");
    await b.gone(node("gone"));
    await b.click("#wf-save");
    await saved().catch(() => {});
    const rt = await view("remove-target");
    const tidy = rt.workflow?.steps.find((s) => s.id === "tidy");
    ok(rt.ok && rt.workflow.steps.length === 3 && tidy && !Object.keys(tidy.on ?? {}).length && !/^\s*(on|turn_end):/m.test(rt.text),
      "removing a step takes the move_to into it, and the trigger and on: it leaves empty, so the file saves", rt.text);
  });
  await part("a workflow named Default", async () => {
    // A new workflow named Default is not default.yaml, which every project naming no workflow would get.
    await w.open("workflows");
    await b.click("#wf-new");
    await b.wait("#wf-new-name");
    await b.type("#wf-new-name", "Default");
    await b.wait("#wf-new-default", 3000).catch(() => {});
    ok(/default-2\.yaml/.test(await b.text("[role=dialog]")) && await b.visible("#wf-new-default"), "the dialog says it is not default.yaml, and why", await b.text("[role=dialog]"));
    await b.click("#wf-new-make");
    await b.wait("#wf-graph .react-flow__node", 10000);
    const list = await get("/api/orgs/default/workflows");
    ok(list.default === "simple" && list.workflows.some((x) => x.id === "default-2") && !list.workflows.some((x) => x.id === "default"),
      "a workflow named Default is written as default-2.yaml, and new tasks still get the one they got", JSON.stringify([list.default, list.workflows.map((x) => x.id)]));
  });
  await part("a save over another", async () => {
    // Save is over the version the change was made from: when someone else saves while it is open, and the page reads
    // their version live, Save is refused instead of writing over it.
    await fresh("save-over");
    await b.evaluate(`document.querySelector(${JSON.stringify(node("draft"))}).click()`);
    await b.wait("#wf-step-name");
    await fill("#wf-step-name", "Drafting");
    await b.evaluate(`(() => { const f = window.fetch; window.__reads = 0; window.fetch = (u, o) => { if (String(u).endsWith('/workflows/save-over') && (o?.method ?? 'GET') === 'GET') window.__reads++; return f(u, o); }; })()`);
    const theirs = await view("save-over");
    await post("/api/orgs/default/workflows/save-over", { text: theirs.text.replace("name: save-over", "name: Theirs"), base_sha: theirs.sha });
    await b.until("window.__reads > 0", "the page to read their version");
    await sleep(300);
    await b.click("#wf-save");
    await sleep(1000);
    const after = await view("save-over");
    ok(after.name === "Theirs" && after.workflow.steps.find((s) => s.id === "draft").name === "Draft",
      "a change made from an older version is refused, not written over a save made meanwhile", after.text);
    ok(/changed|since/i.test(await toast()), "and the page says why", await toast());
  });
  await part("a copy with schedules", async () => {
    // A copy of a workflow with schedules: they are comments in the copy, or each would fire twice, and the dialog says so.
    const timed = head("timed", "Timed") + STEPS + "\nschedules:\n  - id: morning\n    cron: \"0 9 * * 1-5\"\n    title: Morning look\n    project: letters\n";
    await post("/api/orgs/default/workflows", { text: timed });
    ok((await view("timed")).workflow?.schedules?.length === 1, "a workflow with a schedule is there to copy");
    await w.open("workflows");
    await b.tap("#wf-list [data-workflow=timed] [aria-label^='More for']");
    await press("[role=menuitem]", "Copy");
    await b.wait("#wf-new-name");
    await b.type("#wf-new-name", "Timed copy");
    await b.wait("#wf-new-schedules", 5000).catch(() => {});
    ok(/copied as comments/.test(await b.text("[role=dialog]")), "the Copy dialog says the schedule is copied as a comment", await b.text("[role=dialog]"));
    await b.click("#wf-new-make");
    await b.wait(node("draft"), 10000);
    const copy = await view("timed-copy");
    ok(copy.ok && !copy.workflow.schedules && copy.text.includes("# schedules:") && copy.text.includes("#   - id: morning"),
      "the copy keeps the schedule as a comment, so it does not fire twice", copy.text);
  });
  await part("an item's organization", async () => {
    // An item keeps the organization it was made in: its step links there after its project moved to another.
    org2 = (await post("/api/orgs", { name: "Letters desk" })).org?.id ?? "letters-desk";
    await post(`/api/orgs/${org2}/workflows`, { text: head("letters", "Letters") + STEPS });
    await post(`/api/projects/${pid}/org`, { org: org2 });
    const task = await post("/api/tasks", { project_id: pid, title: "Answer the March letters", prompt: "say hello", workflow: "letters" });
    await post(`/api/projects/${pid}/org`, { org: "default" });
    await b.goto(`${w.url}#task-${task.id}`);
    await b.wait("#t-flow-step", 20000);
    const href = await b.evaluate("document.querySelector('#t-flow-step').getAttribute('href')");
    ok(href.startsWith(`#workflows/${org2}/letters`), "an item's step links to the workflow of the organization it was made in", href);
  });
  await part("a link into another organization", async () => {
    // A link to another organization's workflow, opened where this browser's organization was removed: it stays there.
    // The organizations are read after the page is drawn, so the one shown changes from the removed one to the built-in.
    await b.goto(w.url);
    const stop = await b.onLoad(`(() => { const f = window.fetch; window.fetch = async (u, o) => {
      const r = await f(u, o); if (String(u) === "/api/orgs" && (o?.method ?? "GET") === "GET") await new Promise((ok) => setTimeout(ok, 1500)); return r; }; })()`);
    await b.evaluate(`location.hash = "workflows/${org2}/letters"`);
    // Set after the page went there, which takes that organization as this browser's choice.
    await sleep(500);
    await b.evaluate("localStorage.setItem('workroom.org', 'removed-since')");
    await b.reload();
    await stop();
    await b.wait(node("draft"), 20000).catch(() => {});
    await sleep(2000);
    ok((await hash()) === `#workflows/${org2}/letters` && await b.visible(node("draft")),
      "a link to another organization's workflow opens it, also when the organization chosen before is gone", await hash());
    // Another organization chosen in the left column takes the page back to its list.
    await b.click("#org-switch");
    await press("[data-org=default]", "Default");
    await b.until("location.hash === '#workflows'", "the list", 5000).catch(() => {});
    ok((await hash()) === "#workflows", "choosing another organization in the left column goes back to the list", await hash());
  });
  await part("an answer after leaving", async () => {
    // An answer that comes after the person went elsewhere does not bring them back: a workflow made, an agent saved.
    await w.open("workflows");
    await b.click("#wf-new");
    await b.wait("#wf-new-name");
    await b.type("#wf-new-name", "Made meanwhile");
    await slow(`(u, m, body) => m === 'POST' && u.endsWith('/api/orgs/default/workflows') && !body.includes('"check":true')`, 1500);
    await b.click("#wf-new-make");
    await b.evaluate("location.hash = 'board'");
    await sleep(2500);
    ok((await hash()) === "#board" && (await get("/api/orgs/default/workflows")).workflows.some((x) => x.id === "made-meanwhile"),
      "a workflow made while the person went to another page is made, and the page stays where they went", await hash());
    await w.open("agents");
    await b.click("#ag-new");
    await b.wait("#ag-form", 5000);
    await b.type("#ag-name", "Saved meanwhile");
    await slow(`(u, m) => m === 'POST' && u.endsWith('/api/agents')`, 1500);
    await b.click("#ag-save");
    await b.evaluate("location.hash = 'board'");
    await sleep(2500);
    ok((await hash()) === "#board" && (await get("/api/agents")).agents.some((a) => a.id === "saved-meanwhile"),
      "an agent saved while the person went to another page is saved, and the page stays where they went", await hash());
  });
} catch (e) { await w.done(e); }
await w.done();
