// The Workflows editor where its changes meet the program's rules, and the places the page writes in the address, a
// part for each case: each part says what it holds, and one that breaks does not stop the next.
//   node pages-workflow-edits.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-workflow-edits");
const { b, ok, get, post, press, choose } = w;
const pid = w.project.id;
const node = (id) => `.react-flow__node[data-id="${id}"]`;
const view = (id, org = "default") => get(`/api/orgs/${org}/workflows/${id}`);
const hash = () => b.evaluate("location.hash");
const toast = () => b.evaluate("document.querySelector('#toast')?.hidden ? '' : document.querySelector('#toast')?.innerText ?? ''");
// A menu item, a dialog's button or any element by its words, clicked.
// A field that is kept when it is left: typed, then Enter.
const fill = async (css, text) => { await b.type(css, text); await b.key("Enter"); };
const saved = () => b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save");
// The page's requests whose body or address matches, answered `ms` later than the program answers them, `times` times:
// a slow program, played by time. window.__held counts the answers held back (asked) and given (back); window.__checks
// counts the page's checks of a text answered, held or not.
const slow = (match, ms, times = 1) => b.evaluate(`(() => {
  const f = window.__fetch ?? window.fetch; window.__fetch = f; let left = ${times};
  window.__held = { asked: 0, back: 0 }; window.__checks = window.__checks ?? 0;
  window.fetch = async (u, o) => {
    const r = await f(u, o);
    if (left > 0 && (${match})(String(u), o?.method ?? "GET", String(o?.body ?? ""))) {
      left--; window.__held.asked++; await new Promise((ok) => setTimeout(ok, ${ms})); window.__held.back++;
    }
    if (String(o?.body ?? "").includes('"check":true')) window.__checks++;
    return r;
  };
})()`);
// Does `act`, then waits for the page's next check of its text to be answered: it asks 350 ms after the last change.
const checkedAfter = async (act) => {
  await slow("() => false", 0, 0);
  const before = await b.evaluate("window.__checks");
  await act();
  await b.until(`window.__checks > ${before}`, "the check of the text", 10000);
  await b.settle();
};
// The answers held back by `slow`, all given, and the page settled after them.
const heldBack = async () => { await b.until("window.__held.back >= window.__held.asked", "the held answers", 10000); await b.settle(); };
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
  await b.settle();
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
    await b.until("window.__held.asked >= 1", "the check of this text to be asked, and its answer held back", 10000);
    await b.click("#wf-add-step");
    await b.wait(node("new-step-2"));
    // The held answer comes back, after the answer about the newer text.
    await b.until("window.__held.back >= 1 && window.__checks >= 2", "the held answer to come back", 10000);
    await b.settle();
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
    ok(!(await b.evaluate("!!document.querySelector('[data-outcome=go_on]')")) && /dashes/.test(await toast()),
      "an outcome word with an underscore is refused on the page, in the program's words", await toast());
    await fill("#wf-word-next", "a".repeat(41));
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
    const commented = (await view("value-comment")).text.replace("    name: Check\n", "    name:   # named later\n");
    await checkedAfter(() => b.type("#wf-text", commented));
    await b.tap("#wf-tab-graph");
    await b.wait(node("check"));
    await b.evaluate(`document.querySelector(${JSON.stringify(node("check"))}).click()`);
    await b.wait("#wf-step-name");
    await fill("#wf-step-name", "Checking");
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
    await press("Remove step", "#wf-panel button");
    await press("Remove", "[role=alertdialog] button");
    await b.gone(node("gone"));
    await b.click("#wf-save");
    await saved().catch(() => {});
    const rt = await view("remove-target");
    const tidy = rt.workflow?.steps.find((s) => s.id === "tidy");
    ok(rt.ok && rt.workflow.steps.length === 3 && tidy && !Object.keys(tidy.on ?? {}).length && !/^\s*(on|turn_end):/m.test(rt.text),
      "removing a step takes the move_to into it, and the trigger and on: it leaves empty, so the file saves", rt.text);
  });
  await part("a step with an agent", async () => {
    // A workflow built in the graph as a new person builds one: steps named in the panel, an agent picked for two of
    // them, arrows drawn between them. What Save writes makes each agent start when an item comes in and follow the
    // word it ends with, so an item moved into the first one goes through by itself (the stand-in agent ends with the
    // word its prompt asks for).
    for (const name of ["Planner", "Builder"]) await post("/api/orgs/default/agents", { name, about: `The ${name.toLowerCase()}`, kind: "claude", mode: "ask", instructions: "Do it." });
    // The switch beside the label for `css` (the kit's switch keeps its state on its own element).
    const checked = (css) => b.evaluate(`(() => { const e = document.querySelector(${JSON.stringify(css)}); if (!e) return null;
      const sw = e.matches('[data-slot=switch]') ? e : e.parentElement?.querySelector('[data-slot=switch]'); return sw ? sw.hasAttribute('data-checked') : 'no switch'; })()`);
    const add = async (name, agent) => {
      await b.click("#wf-add-step");
      await b.wait(node("new-step"));
      await fill("#wf-step-name", name);
      const id = name.toLowerCase();
      await b.wait(node(id));
      if (agent) { await b.click("#wf-panel [aria-label^='Agent:']"); await choose(agent); await b.settle(); }
      return id;
    };
    await w.open("workflows");
    await b.click("#wf-new");
    await b.wait("#wf-new-name");
    await b.type("#wf-new-name", "Plan and build");
    await b.click("#wf-new-make");
    await b.wait(node("todo"), 10000);
    ok(await checked("#wf-starts") === null, "a step with no agent shows no start switch until it is picked: the workflow panel is open");
    await add("Planning", "Planner");
    ok(await checked("#wf-starts") === true && await checked("#wf-follows") === true,
      "picking an agent for a step with no actions turns on its start and the following of its outcome, where the person sees them");
    await add("Building", "Builder");
    await add("Done");
    await b.click("#wf-panel [aria-label^='Kind of step:']");
    await choose("Done (final)");
    await b.drag(`${node("planning")} .react-flow__handle-bottom.source:not(.wf-handle-quiet)`, `${node("building")} .react-flow__handle-top`);
    await b.until(`!!document.querySelector('[data-outcome="next"]')`, "the arrow out of Planning", 5000);
    await b.drag(`${node("building")} .react-flow__handle-bottom.source:not(.wf-handle-quiet)`, `${node("done")} .react-flow__handle-top`);
    await b.until(`document.querySelector('#wf-step-name')?.value === 'Building' && !!document.querySelector('[data-outcome="next"]')`, "the arrow out of Building", 5000);
    await b.click("#wf-save");
    await saved();
    const made = await view("plan-and-build");
    const step = (id) => made.workflow?.steps.find((s) => s.id === id);
    ok(JSON.stringify(made.workflow?.steps.map((s) => s.id)) === JSON.stringify(["todo", "planning", "building", "done"]),
      "each new step's id is made from its name", made.text);
    ok(JSON.stringify(step("planning")?.on) === JSON.stringify({ enter: ["start_agent"], turn_end: ["use_outcome"] }) && step("planning")?.agent === "planner"
      && step("planning")?.outcomes?.next === "building" && JSON.stringify(step("building")?.on?.enter) === JSON.stringify(["start_agent"]),
      "the saved text starts each step's agent when an item comes in and follows its outcome", made.text);
    ok(made.ok && !(made.warnings ?? []).length, "and the program has nothing to say about it", JSON.stringify(made.warnings));
    const task = await post("/api/tasks", { project_id: pid, title: "Plan the spring page", prompt: "outcome next", workflow: "plan-and-build" });
    await post(`/api/tasks/${task.id}/move`, { step: "planning" });
    let at = "";
    for (let i = 0; i < 100 && at !== "done"; i++) { await sleep(200); at = (await get(`/api/tasks/${task.id}`)).workflow?.step?.id; }
    ok(at === "done", "an item moved into Planning is planned, built, and goes on to Done by itself", at);

    // Turned off, nothing starts the agent: the panel says so, and Save asks first. Go back keeps the change unsaved.
    await b.evaluate(`document.querySelector(${JSON.stringify(node("planning"))}).click()`);
    await b.wait("#wf-starts");
    await b.click("#wf-starts");
    await b.wait("#wf-starts-idle", 5000);
    ok(/nothing starts Planner/.test(await b.text("#wf-starts-idle")), "the step's panel says that nothing starts its agent", await b.text("#wf-starts-idle"));
    await b.click("#wf-save");
    await b.wait("#wf-idle-save", 5000);
    ok(/Planning: nothing starts its agent/.test(await b.text("#wf-idle-save")), "Save names the step whose agent would not start", await b.text("#wf-idle-save"));
    await press("Go back", "[role=alertdialog] button");
    ok((await view("plan-and-build")).text === made.text && (await b.text("#wf-save")).includes("Save"), "Go back saves nothing");
    await b.click("#wf-save");
    await press("Save anyway", "[role=alertdialog] button");
    await saved();
    const idle = await view("plan-and-build");
    ok(!idle.workflow.steps.find((s) => s.id === "planning").on?.enter && idle.warnings?.some((x) => x.step === "planning" && /nothing here starts it/.test(x.text)),
      "Save anyway writes it, and the program's warning names the step", JSON.stringify(idle.warnings));

    // The item's page says why nothing runs in that step, not to move it to a step it is in already.
    const waits = await post("/api/tasks", { project_id: pid, title: "Plan the autumn page", prompt: "say hello", workflow: "plan-and-build" });
    await post(`/api/tasks/${waits.id}/move`, { step: "planning" });
    await b.goto(`${w.url}#task-${waits.id}`);
    await b.wait(".chat-empty", 20000);
    const says = await b.text(".chat-empty");
    ok(/It waits in Planning\. That step names Planner, but its workflow does not start Planner/.test(says) && !/Move it to a step of its workflow/.test(says),
      "an item in a step whose agent nothing starts is told why, and what to do", says);
    const box = await b.evaluate("document.querySelector('#composer [contenteditable], #composer textarea')?.closest('#composer')?.innerText ?? ''");
    const holder = await b.evaluate("[...document.querySelectorAll('#composer [data-placeholder], #composer [placeholder], #composer [aria-placeholder]')].map((e) => e.getAttribute('data-placeholder') ?? e.getAttribute('placeholder') ?? e.getAttribute('aria-placeholder')).join(' | ')");
    ok(/This step starts no agent by itself/.test(holder + box) && !/Move it to a step first/.test(holder + box), "the message box says the same", holder + " / " + box);
    ok(!(await b.visible("#t-flow-start")) || !/Planning/.test(await b.text("#t-flow-start")), "Start does not offer the step that starts nothing");
    // The list as the parts after this one find it.
    await post("/api/orgs/default/workflows/plan-and-build/remove", {});
  });
  await part("the address and the boxes after the Text tab", async () => {
    // A step removed in the Text tab leaves the address, and a long workflow written there is shown from its start.
    await fresh("text-edits");
    await b.evaluate(`document.querySelector(${JSON.stringify(node("check"))}).click()`);
    await b.until("location.hash.endsWith('?step=check')", "the step in the address");
    await b.tap("#wf-tab-text");
    await b.wait("#wf-text");
    const t = (await view("text-edits")).text;
    await checkedAfter(() => b.type("#wf-text", t.replace("    outcomes:\n      next: check\n", "").replace("  - id: check\n    name: Check\n    category: active\n", "")));
    await b.tap("#wf-tab-graph");
    await b.gone(node("check"));
    await b.until("!location.hash.includes('step=')", "the address to let the step go", 5000).catch(() => {});
    ok(!(await hash()).includes("step="), "a step removed in the text is not left in the address", await hash());
    const ids = ["triage", "plan", "build", "test", "review", "fix", "approve", "ship", "shipped"];
    let long = head("text-edits", "text-edits").replace("start: draft", "start: draft") + "  - id: draft\n    name: Draft\n    category: backlog\n    outcomes:\n      go: triage\n";
    ids.forEach((id, i) => { long += `  - id: ${id}\n    name: ${id}\n    category: ${i + 1 < ids.length ? "active" : "done"}\n` + (i + 1 < ids.length ? `    outcomes:\n      next: ${ids[i + 1]}\n` : ""); });
    await b.tap("#wf-tab-text");
    await b.wait("#wf-text");
    await checkedAfter(() => b.type("#wf-text", long));
    await b.tap("#wf-tab-graph");
    await b.wait(node("shipped"), 5000);
    await b.settle();
    const seen = await b.evaluate(`(() => { const g = document.querySelector('#wf-graph').getBoundingClientRect(); const r = document.querySelector(${JSON.stringify(node("draft"))}).getBoundingClientRect();
      return r.top >= g.top && r.bottom <= g.bottom && r.left >= g.left && r.right <= g.right ? "" : JSON.stringify([g.top, g.bottom, r.top, r.bottom]); })()`);
    ok(seen === "", "after a long workflow is written in the Text tab, its start is in sight in the graph", seen);
    await press("Discard", "button");
    await post("/api/orgs/default/workflows/text-edits/remove", {});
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
    await b.settle();
    await b.click("#wf-save");
    await b.settle(5000);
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
    await press("Copy", "[role=menuitem]");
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
    await post(`/api/projects/${pid}/settings`, { key: "org", value: org2 });
    const task = await post("/api/tasks", { project_id: pid, title: "Answer the March letters", prompt: "say hello", workflow: "letters" });
    await post(`/api/projects/${pid}/settings`, { key: "org", value: "default" });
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
      const r = await f(u, o); if (String(u) === "/api/orgs" && (o?.method ?? "GET") === "GET") { await new Promise((ok) => setTimeout(ok, 1500)); window.__orgsBack = true; } return r; }; })()`);
    await b.evaluate(`location.hash = "workflows/${org2}/letters"`);
    // Set after the page went there, which takes that organization as this browser's choice.
    await b.until(`localStorage.getItem('workroom.org') === ${JSON.stringify(org2)}`, "the organization to be this browser's choice", 10000);
    await b.evaluate("localStorage.setItem('workroom.org', 'removed-since')");
    await b.reload();
    await stop();
    await b.wait(node("draft"), 20000).catch(() => {});
    // The organizations, read late (a slow program, played by time above), have come.
    await b.until("window.__orgsBack", "the organizations' late answer", 10000).catch(() => {});
    await b.settle();
    ok((await hash()) === `#workflows/${org2}/letters` && await b.visible(node("draft")),
      "a link to another organization's workflow opens it, also when the organization chosen before is gone", await hash());
    // Another organization chosen in the left column takes the page back to its list.
    await b.click("#org-switch");
    await press("Default", "[data-org=default]");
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
    await heldBack();
    ok((await hash()) === "#board" && (await get("/api/orgs/default/workflows")).workflows.some((x) => x.id === "made-meanwhile"),
      "a workflow made while the person went to another page is made, and the page stays where they went", await hash());
    await w.open("agents");
    await b.click("#ag-new");
    await b.wait("#ag-form", 5000);
    await b.type("#ag-name", "Saved meanwhile");
    await slow(`(u, m) => m === 'POST' && u.endsWith('/api/orgs/default/agents')`, 1500);
    await b.click("#ag-save");
    await b.evaluate("location.hash = 'board'");
    await heldBack();
    ok((await hash()) === "#board" && (await get("/api/orgs/default/agents")).agents.some((a) => a.id === "saved-meanwhile"),
      "an agent saved while the person went to another page is saved, and the page stays where they went", await hash());
  });
} catch (e) { await w.done(e); }
await w.done();
