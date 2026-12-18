// The Workflows page and the Board: a workflow made, given two steps and an outcome between them, its boxes dragged
// and their places kept; a step's prompt written; a project set on it; a task moved on the board by dragging its card, and a refused move put
// back; a workflow copied, a step of it removed, and the copy removed; a phone's width.
//   node pages-workflows.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { MENU_ITEM, startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-workflows");
const { b, ok, get, post, choose, press } = w;
const pid = w.project.id;
const view = (id) => get(`/api/orgs/default/workflows/${id}`);
// A menu item, a dialog's button or any element by its words, clicked.
// A field that is kept when it is left: typed, then Enter.
const fill = async (css, text) => { await b.type(css, text); await b.key("Enter"); };
const node = (id) => `.react-flow__node[data-id="${id}"]`;
try {
  // A new workflow from the page: blank, one step, nothing else.
  await w.open("workflows");
  await b.wait("#wf-list [data-workflow=simple]");
  ok((await b.text("#wf-list")).includes("Built in"), "the list shows the built-in workflow");
  await b.click("#wf-new");
  await b.wait("#wf-new-name");
  await b.type("#wf-new-name", "Draft and check");
  await b.click("#wf-new-make");
  await b.wait("#wf-graph .react-flow__node", 10000);
  const made = await view("draft-and-check");
  ok(made.ok && made.workflow.steps.length === 1 && made.workflow.steps[0].id === "todo", "New workflow writes a file with one step and nothing else", JSON.stringify(made.workflow));

  // Two steps, named in the panel, and an outcome between them by dragging from one box's handle to the other.
  await b.click("#wf-add-step");
  await b.wait(node("new-step"));
  await fill("#wf-step-name", "Drafting");
  await b.click("#wf-add-step");
  await b.wait(node("new-step")); // the id is free again: the step added before is drafting now
  await fill("#wf-step-name", "Checking");
  // A step that is new takes its id from the name it is given, and the address follows it.
  await b.wait(node("checking"));
  ok(await b.visible(node("drafting")) && !(await b.visible(node("new-step"))) && (await b.evaluate("location.hash")).endsWith("?step=checking"),
    "a new step named in the panel takes its id from its name", await b.evaluate("location.hash"));
  await b.until(`document.querySelector(${JSON.stringify(node("checking"))})?.innerText.includes("Checking")`, "the box to take its name");
  await b.drag(`${node("drafting")} .react-flow__handle-bottom.source:not(.wf-handle-quiet)`, `${node("checking")} .react-flow__handle-top`);
  await b.until(`!!document.querySelector('[data-outcome="next"]')`, "the outcome made by the drag", 5000).catch(() => {});
  ok(await b.evaluate(`!!document.querySelector('[data-outcome="next"]')`), "dragging from one box to another adds an outcome");
  ok(await b.evaluate(`document.querySelector('#wf-save').innerText.includes('Save') && !document.querySelector('#wf-save').disabled`), "the change waits for Save");
  await b.click("#wf-save");
  await b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save");
  const saved = await view("draft-and-check");
  const step = (id) => saved.workflow.steps.find((s) => s.id === id);
  ok(step("drafting")?.name === "Drafting" && step("checking")?.name === "Checking", "Save writes both steps with their names", JSON.stringify(saved.workflow.steps));
  ok(step("drafting")?.outcomes?.next === "checking", "the outcome leads from Drafting to Checking", JSON.stringify(step("drafting")));
  ok(saved.text.startsWith(made.text.split("\nsteps:")[0]), "the lines the editor did not change are as they were", saved.text);

  // A box dragged: its place is kept in the layout side file.
  const before = await b.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(node("todo"))}).getBoundingClientRect(); return [r.left, r.top]; })()`);
  await b.drag(node("todo"), { dx: 160, dy: 60 });
  const after = await b.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(node("todo"))}).getBoundingClientRect(); return [r.left, r.top]; })()`);
  ok(after[0] - before[0] > 100, "the box follows the mouse", JSON.stringify({ before, after }));
  let layout = {};
  for (let i = 0; i < 30 && !layout.todo; i++) { await sleep(200); layout = (await view("draft-and-check")).layout.positions; }
  ok(layout.todo && Number.isFinite(layout.todo.x) && layout["drafting"], "the boxes' places are saved to the layout file after the drag", JSON.stringify(layout));
  await b.drag(node("todo"), { dx: 80, dy: 0 });
  let moved = layout;
  for (let i = 0; i < 30 && moved.todo.x === layout.todo.x; i++) { await sleep(200); moved = (await view("draft-and-check")).layout.positions; }
  ok(moved.todo.x > layout.todo.x + 40, "a second drag saves the new place", JSON.stringify({ layout, moved }));
  await w.shot?.("workflows-editor.png");

  // The Text tab shows the file itself.
  await b.click("#wf-tab-graph");
  await b.tap("#wf-tab-text");
  await b.wait("#wf-text");
  ok((await b.evaluate("document.querySelector('#wf-text').value")) === (await view("draft-and-check")).text, "the Text tab shows the file as it is");
  await b.tap("#wf-tab-graph");

  // A step's prompt written from its panel: the file is written at once, the step names it when the workflow is saved,
  // and an edit changes the file.
  await b.evaluate(`document.querySelector(${JSON.stringify(node("drafting"))}).click()`);
  await b.wait("#wf-panel [data-part=step-prompt]");
  await b.click("#wf-prompt-new");
  await b.wait("#wf-prompt-text");
  ok((await b.evaluate("document.querySelector('#wf-prompt-path').value")) === "prompts/drafting.md", "New prompt offers a file named for the step");
  await b.type("#wf-prompt-text", "Draft the letter in plain words.\n");
  await b.click("#wf-prompt-save");
  await b.gone("#wf-prompt-text");
  const written = await get("/api/orgs/default/prompts?path=prompts%2Fdrafting.md");
  ok(written.text === "Draft the letter in plain words.\n", "Write it writes the file at once", JSON.stringify(written));
  ok(await b.evaluate(`!document.querySelector('#wf-save').disabled && document.querySelector('#wf-save').innerText.includes('Save')`), "naming it in the step waits for Save");
  await b.until(`document.querySelector('#wf-prompt-look')?.innerText.includes('Draft the letter')`, "the prompt's first lines in the panel");
  await w.shot?.("workflows-step-prompt.png");
  await b.click("#wf-save");
  await b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save");
  ok((await view("draft-and-check")).workflow.steps.find((s) => s.id === "drafting")?.prompt === "prompts/drafting.md", "Save names the prompt in the step");
  await b.click("#wf-prompt-edit");
  await b.until(`document.querySelector('#wf-prompt-text')?.value.includes('Draft the letter')`, "the file's text in the editor");
  await w.shot?.("workflows-prompt-editor.png");
  await b.type("#wf-prompt-text", "Draft the letter in plain words. Name a source for every figure.\n");
  await b.click("#wf-prompt-save");
  await b.gone("#wf-prompt-text");
  ok((await get("/api/orgs/default/prompts?path=prompts%2Fdrafting.md")).text.includes("Name a source"), "Edit prompt changes the file");

  // A change is saved over the version it was read from. When someone else saves the file while the editor is open,
  // and the page reads it again live, Save is refused instead of writing over their text.
  await b.click("#wf-prompt-edit");
  await b.until(`document.querySelector('#wf-prompt-text')?.value.includes('Name a source')`, "the file's text in the editor");
  const read = await get("/api/orgs/default/prompts?path=prompts%2Fdrafting.md");
  await post("/api/orgs/default/prompts", { path: "prompts/drafting.md", text: "Changed elsewhere.\n", base_sha: read.sha });
  await b.until(`document.querySelector('#wf-prompt-look')?.innerText.includes('Changed elsewhere')`, "the page to read the file again");
  await b.type("#wf-prompt-text", "Mine, from the old reading.\n");
  await b.click("#wf-prompt-save");
  await b.until(`[...document.querySelectorAll('[role=dialog] [role=alert]')].some((e) => e.innerText.includes('changed since you read it'))`, "the refusal");
  ok((await get("/api/orgs/default/prompts?path=prompts%2Fdrafting.md")).text === "Changed elsewhere.\n",
    "an edit made from an older reading is refused, not written over a change saved meanwhile");
  await b.evaluate(`[...document.querySelector('#wf-prompt-text').closest('[role=dialog]').querySelectorAll('button')].find((e) => e.innerText.trim() === 'Cancel').click()`);
  await b.gone("#wf-prompt-text");

  // A prompt the saved workflow names whose file is gone (removed by hand while the workflow is being changed):
  // the program lists it, as a step names it, and "Write it" writes it there.
  await fill("#wf-step-name", "Drafting it");
  ok(await b.visible(node("drafting")) && (await b.evaluate("location.hash")).endsWith("?step=drafting"), "a saved step keeps its id when it is renamed", await b.evaluate("location.hash"));
  fs.rmSync(`${w.base}/prompts/drafting.md`);
  await post("/api/orgs/default/prompts", { path: "prompts/elsewhere.md", text: "Another file.\n", new: true });
  await b.until(`document.querySelector('#wf-prompt-look')?.innerText.includes('There is no file')`, "the panel to say the file is not there");
  ok((await get("/api/orgs/default/prompts")).prompts.some((p) => p.path === "prompts/drafting.md" && p.problem) && (await b.text("#wf-prompt-edit")).includes("Write it"),
    "a prompt the saved workflow names and that is not there is listed, and offered to be written", await b.text("#wf-prompt-edit"));
  await b.click("#wf-prompt-edit");
  await b.wait("#wf-prompt-text");
  await b.type("#wf-prompt-text", "Written again.\n");
  await b.click("#wf-prompt-save");
  await b.gone("#wf-prompt-text").catch(async (e) => { throw new Error(`${e.message}: ${await b.evaluate("[...document.querySelectorAll('[role=dialog] [role=alert]')].map((e) => e.innerText).join(' | ')")}`); });
  ok((await get("/api/orgs/default/prompts?path=prompts%2Fdrafting.md")).text === "Written again.\n", "Write it writes the missing file the step names");
  // The step's name as it was: the workflow is as saved again.
  await fill("#wf-step-name", "Drafting");
  await b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the workflow as saved");

  // The address says where the person is: the workflow, the step picked and the tab, each pick written over the one
  // before (Back leaves the page rather than stepping through them), and a reload comes back to the same place.
  const here = "#workflows/default/draft-and-check";
  const hash = () => b.evaluate("location.hash");
  const depth = await b.evaluate("history.length");
  await b.evaluate(`document.querySelector(${JSON.stringify(node("checking"))}).click()`);
  await b.until(`location.hash === ${JSON.stringify(`${here}?step=checking`)}`, "the step picked in the address").catch(() => {});
  ok((await hash()) === `${here}?step=checking`, "picking a step puts it in the address", await hash());
  await b.tap("#wf-tab-text");
  await b.wait("#wf-text");
  ok((await hash()) === `${here}?step=checking&view=text`, "the Text tab is in the address", await hash());
  ok((await b.evaluate("history.length")) === depth, "picks inside the page add nothing to Back", `${depth} ${await b.evaluate("history.length")}`);
  await b.reload();
  await b.wait("#wf-text", 20000);
  ok((await hash()) === `${here}?step=checking&view=text` && (await b.evaluate("document.querySelector('#wf-text').value")) === (await view("draft-and-check")).text,
    "a reload comes back to the same workflow, in the Text tab", await hash());
  await b.tap("#wf-tab-graph");
  await b.until(`document.querySelector('#wf-step-name')?.value === 'Checking'`, "the step kept through the reload", 10000).catch(() => {});
  ok((await b.evaluate("document.querySelector('#wf-step-name')?.value")) === "Checking" && (await hash()) === `${here}?step=checking`,
    "after the reload the step picked is still the one shown", await hash());
  // A link to a step, opened from elsewhere in the page and freshly loaded.
  await w.open("overview");
  await b.evaluate(`location.hash = ${JSON.stringify(`${here.slice(1)}?step=drafting`)}`);
  await b.until(`document.querySelector('#wf-step-name')?.value === 'Drafting'`, "the linked step", 10000).catch(() => {});
  ok(await b.visible("#view-workflows") && (await b.evaluate("document.querySelector('#wf-step-name')?.value")) === "Drafting",
    "a link to a workflow's step opens that workflow at that step", await hash());
  await b.goto(`${w.url}${here}`);
  await b.wait(node("checking"), 20000);
  ok(await b.evaluate("!document.querySelector('#wf-step-name') && !!document.querySelector('#wf-panel')"), "a link to the workflow alone opens it with no step picked");
  await b.goto(`${w.url}#workflows/default/no-such-workflow`);
  await b.until(`document.querySelector('#view-workflows')?.innerText.includes('didn’t load')`, "the missing workflow's words", 20000).catch(() => {});
  ok((await b.text("#view-workflows")).includes("didn’t load"), "a link to a workflow that is not there says so");
  await press("All workflows", "button");
  await b.wait("#wf-list [data-workflow=draft-and-check]");
  ok((await hash()) === "#workflows", "All workflows takes the address back to the list", await hash());
  await b.click("#wf-list [data-workflow=draft-and-check] button");
  await b.wait(node("todo"), 10000);
  ok((await hash()) === here, "opening a workflow from the list puts it in the address", await hash());

  // The project gets this workflow, from the list's menu.
  await press("All workflows", "button");
  await b.wait("#wf-list [data-workflow=draft-and-check]");
  await b.tap("#wf-list [data-workflow=draft-and-check] [aria-label^='More for']");
  await press("Use for a project…", "[role=menuitem]");
  await b.click("#wf-use-go");
  let named = null;
  for (let i = 0; i < 20 && named !== "draft-and-check"; i++) { await sleep(150); named = (await get(`/api/projects/${pid}/settings`)).workflow; }
  ok(named === "draft-and-check", "Use for a project names the workflow in the project's settings", named);
  await b.until(`document.querySelector('#wf-list [data-workflow=draft-and-check]')?.innerText.includes('repo')`, "the list to say which project uses it").catch(() => {});
  ok((await b.text("#wf-list [data-workflow=draft-and-check]")).includes("repo"), "the list says which project uses it");

  // The board: the workflow's steps are its columns; a card dragged to another column is moved there.
  const task = await post("/api/tasks", { project_id: pid, title: "Write the spring letter", prompt: "say hello" });
  await w.open("board");
  await b.wait(`[data-lane=todo] [data-card="${task.id}"]`, 10000);
  const lanes = await b.evaluate(`[...document.querySelectorAll('#board-lanes [data-lane]')].map((e) => e.dataset.lane).join(',')`);
  ok(lanes === "todo,drafting,checking", "the board's columns are the workflow's steps", lanes);
  ok(await b.evaluate(`document.querySelector('[data-lane=checking]').getBoundingClientRect().width < 60`), "an empty column is folded to a thin strip");
  await b.drag(`[data-card="${task.id}"]`, `[data-lane="drafting"]`);
  await b.wait(`[data-lane="drafting"] [data-card="${task.id}"]`, 5000);
  let there = "";
  for (let i = 0; i < 20 && there !== "drafting"; i++) { there = (await get(`/api/tasks/${task.id}`)).workflow?.step?.id; if (there !== "drafting") await sleep(150); }
  ok(there === "drafting", "dragging a card to a column moves the task there", there);
  await w.shot?.("board.png");
  ok((await b.evaluate(`document.querySelector('[data-step-link=drafting]')?.getAttribute('href')`)) === "#workflows/default/draft-and-check?step=drafting",
    "a column's step name links to the step in its workflow");

  // A move the program refuses is put back, with its words.
  const chat = await post("/api/tasks", { project_id: pid, title: "Tidy the readme", prompt: "say hello", workflow: "simple" });
  await w.open("board");
  await press("1 on Simple", "#board-bar button");
  await b.wait(`[data-lane=todo] [data-card="${chat.id}"]`, 10000);
  await b.evaluate("document.querySelector('#toast').hidden = true");
  await b.drag(`[data-card="${chat.id}"]`, `[data-lane="done"]`);
  await b.until(`!document.querySelector('#toast').hidden && document.querySelector('#toast').innerText.length > 0`, "the refusal");
  await b.settle();
  ok(await b.evaluate(`!!document.querySelector('[data-lane=todo] [data-card="${chat.id}"]')`), "a refused move puts the card back", await b.text("#toast"));
  ok((await get(`/api/tasks/${chat.id}`)).workflow?.step?.id === "todo", "the refused task is where it was");

  // The item's page says the step it is in, a link to it.
  await b.goto(`${w.url}#task-${task.id}`);
  await b.wait("#t-flow-step", 20000);
  ok((await b.evaluate("document.querySelector('#t-flow-step').getAttribute('href')")) === "#workflows/default/draft-and-check?step=drafting",
    "the item's step links to the step in its workflow");
  await b.click("#t-flow-step");
  await b.until(`document.querySelector('#wf-step-name')?.value === 'Drafting'`, "the step from the item's link", 10000).catch(() => {});
  ok((await b.evaluate("document.querySelector('#wf-step-name')?.value")) === "Drafting", "following it opens the workflow at that step");
  await b.evaluate("history.back()");
  await b.until(`location.hash === ${JSON.stringify(`#task-${task.id}`)}`, "Back to the item").catch(() => {});
  ok((await b.evaluate("location.hash")) === `#task-${task.id}`, "Back from there returns to the item", await b.evaluate("location.hash"));

  // A copy, with one step removed, and the copy removed.
  await w.open("workflows");
  await b.tap("#wf-list [data-workflow=draft-and-check] [aria-label^='More for']");
  await press("Copy", "[role=menuitem]");
  await b.type("#wf-new-name", "Scratch copy");
  await b.click("#wf-new-make");
  await b.wait(node("checking"), 10000);
  const copy = await view("scratch-copy");
  ok(copy.workflow.steps.length === 3 && copy.name === "Scratch copy", "Copy makes a new file with the same steps", JSON.stringify(copy.workflow.steps.map((s) => s.id)));
  await b.evaluate(`document.querySelector(${JSON.stringify(node("checking"))}).click()`);
  await press("Remove step", "#wf-panel button");
  await press("Remove", "[role=alertdialog] button");
  await b.gone(node("checking"));
  await b.click("#wf-save");
  await b.until(`document.querySelector('#wf-save')?.innerText.includes('Saved')`, "the save");
  const less = await view("scratch-copy");
  ok(less.workflow.steps.length === 2 && !less.workflow.steps.find((s) => s.id === "drafting").outcomes?.next, "removing a step takes its arrows with it", less.text);
  await b.tap("[aria-label='More for this workflow']");
  await press("Remove", "[role=menuitem]");
  await press("Remove", "[role=alertdialog] button");
  await b.wait("#wf-list");
  let gone = false;
  for (let i = 0; i < 20 && !gone; i++) { gone = !(await get("/api/orgs/default/workflows")).workflows.some((x) => x.id === "scratch-copy"); if (!gone) await sleep(150); }
  ok(gone, "Remove takes the workflow's file away");

  // An example to start from: the workflow with the named agents and prompt files it names, made where the
  // organization has none of them, and the organization's own agent kept where it has one.
  await post("/api/orgs/default/agents", { name: "Reviewer", about: "My own reviewer", kind: "claude", mode: "ask", instructions: "Mine." });
  await w.open("workflows");
  await b.click("#wf-new");
  await b.wait("#wf-new-name");
  await b.type("#wf-new-name", "Ship a fix");
  await b.click("[aria-label^='Start from:']");
  // Both examples are offered, each with its steps and what it is.
  await b.until("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].length > 2", "the choices of Start from");
  const offered = await b.evaluate("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].map((o) => o.innerText)");
  ok(offered.some((t) => t.startsWith("Example: Build and review")) && offered.some((t) => t.startsWith("Example: Bug review") && /6 steps/.test(t)),
    "Start from offers both examples, Build and review and Bug review", JSON.stringify(offered));
  await choose("Example: Build and review");
  await b.wait("#wf-new-example");
  const says = await b.text("#wf-new-example");
  ok(/Adds the agents Builder/.test(says) && /uses your Reviewer/.test(says) && says.includes("prompts/review.md"), "the dialog says what the example adds and what it uses of yours", says);
  // The agent it adds runs as a login chosen here: one offered for tasks, the ready one first.
  await b.until("!!document.querySelector(\"[aria-label^='Its agents run as:']\")", "the choice of what its agents run as");
  ok(/Claude Code/.test(await b.text("[aria-label^='Its agents run as:']")), "the dialog asks what its agents run as, with the login every project runs chosen", await b.text("[aria-label^='Its agents run as:']"));
  await b.click("#wf-new-make");
  await b.wait(node("review"), 10000);
  // Its graph: seven arrows, three of them back to an earlier step, and no word on one of them over another's.
  await b.until("document.querySelectorAll('#wf-graph .react-flow__edge-textwrapper').length >= 7", "the arrows' words", 10000);
  await b.settle();
  const words = await b.evaluate(`[...document.querySelectorAll('#wf-graph .react-flow__edge-textwrapper')].map((g) => {
    const r = g.getBoundingClientRect(); return { text: g.textContent, l: r.left, t: r.top, r: r.right, b: r.bottom };
  })`);
  const over = [];
  for (let i = 0; i < words.length; i++) for (let j = i + 1; j < words.length; j++) {
    const [p, q] = [words[i], words[j]];
    if (p.l < q.r && q.l < p.r && p.t < q.b && q.t < p.b) over.push(`${p.text} / ${q.text}`);
  }
  ok(words.length >= 7 && over.length === 0, "the words on the workflow's arrows do not lie over one another", `${over.join("; ")} ${JSON.stringify(words.map((x) => x.text))}`);
  const ex = await view("ship-a-fix");
  ok(ex.ok && ex.name === "Ship a fix" && ex.workflow.steps.find((s) => s.id === "review")?.agent === "reviewer", "the example becomes a workflow of the name given", JSON.stringify(ex.workflow?.steps?.map((s) => s.id)));
  const agents = (await get("/api/orgs/default/agents")).agents;
  ok(agents.find((a) => a.id === "builder")?.ok && agents.find((a) => a.id === "reviewer")?.about === "My own reviewer", "the missing agent is made and the person's own is kept", JSON.stringify(agents.map((a) => [a.id, a.about])));
  ok((await get("/api/orgs/default/prompts?path=prompts/review.md")).text?.includes("approve"), "the example's prompt files are written");
  const again = await post("/api/orgs/default/workflow-examples/build-and-review", { id: "ship-a-fix", name: "Ship a fix" }).catch((e) => e);
  ok(String(again?.message ?? JSON.stringify(again)).includes("already"), "an example is not written over a workflow of the same id", String(again?.message ?? JSON.stringify(again)));

  // Its agents run as the login chosen: an account offered for tasks, written into the agents' files. One that is not
  // offered is refused, and nothing is written.
  await post("/api/accounts", { id: "qwen", kind: "claude", label: "Qwen here", base_url: "http://127.0.0.1:9", model: "qwen", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const org2 = (await post("/api/orgs", { name: "Qwen studio" })).org?.id ?? "qwen-studio";
  const notOffered = await post(`/api/orgs/${org2}/workflow-examples/build-and-review`, { account: "copilot" }).catch((e) => e);
  ok(String(notOffered?.message ?? "").includes("not offered") && !(await get(`/api/orgs/${org2}/agents`)).agents.length,
    "an example's agents are not made to run as a login that is not offered", String(notOffered?.message ?? JSON.stringify(notOffered)));
  await post(`/api/orgs/${org2}/workflow-examples/build-and-review`, { account: "qwen" });
  const onQwen = (await get(`/api/orgs/${org2}/agents`)).agents;
  ok(onQwen.length === 2 && onQwen.every((a) => a.account === "qwen" && a.kind === "claude"), "the example's agents run as the account chosen", JSON.stringify(onQwen.map((a) => [a.id, a.kind, a.account])));

  // An agent added on Agents shows at once in a step's choice of agent, with no reload: the built-in organization's
  // agents are one list, read again wherever one is added.
  const agentChoices = async () => {
    await b.evaluate(`document.querySelector(${JSON.stringify(node("todo"))}).click()`);
    await b.wait("#wf-panel [aria-label^='Agent:']");
    await b.click("#wf-panel [aria-label^='Agent:']");
    await b.wait(MENU_ITEM);
    const words = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(MENU_ITEM)})].map((e) => e.innerText).join(" | ")`);
    await b.key("Escape");
    return words;
  };
  await b.goto(`${w.url}#workflows/default/draft-and-check`);
  await b.wait(node("todo"), 10000);
  ok(!(await agentChoices()).includes("Night editor"), "a step's choice of agent lists the organization's agents");
  await b.evaluate("location.hash = '#agents'");
  await b.wait("#ag-new");
  await b.click("#ag-new");
  await b.wait("#ag-name");
  await b.type("#ag-name", "Night editor");
  await b.click("#ag-save");
  for (let i = 0; i < 30 && !(await get("/api/orgs/default/agents")).agents.some((a) => a.id === "night-editor"); i++) await sleep(150);
  await b.evaluate("location.hash = '#workflows/default/draft-and-check'");
  await b.wait(node("todo"), 10000);
  let listed = "";
  for (let i = 0; i < 10 && !listed.includes("Night editor"); i++) { listed = await agentChoices(); if (!listed.includes("Night editor")) await sleep(300); }
  ok(listed.includes("Night editor"), "an agent added on Agents is in a step's choice of agent without a reload", listed);

  // A phone: nothing wider than the screen, and the graph drawn.
  await b.viewport(390, 844);
  for (const v of ["workflows", "board"]) {
    await w.open(v);
    ok(await b.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1"), `${v} on a phone has no sideways scroll`,
      await b.evaluate("document.documentElement.scrollWidth + ' > ' + document.documentElement.clientWidth"));
  }
  await w.open("workflows");
  await b.click("#wf-list [data-workflow=draft-and-check] button");
  await b.wait(node("todo"), 10000);
  ok(await b.evaluate("document.querySelector('#wf-graph .react-flow').getBoundingClientRect().height > 200"), "the graph is drawn on a phone");
  await b.evaluate(`document.querySelector(${JSON.stringify(node("drafting"))}).click()`);
  await b.wait("[data-slot=sheet-content] [data-panel=step]", 5000);
  ok(true, "on a phone a step opens in a sheet");
  ok(await b.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1"), "the editor on a phone has no sideways scroll");
  await b.viewport();

  // The example asks for the command that tests the work: empty, it says the reviewer then sees no test results; given,
  // the workflow gets a step that runs it between the build and the review.
  await w.open("workflows");
  await b.click("#wf-new");
  await b.wait("#wf-new-name");
  await b.type("#wf-new-name", "Checked fix");
  await b.click("[aria-label^='Start from:']");
  await choose("Example: Build and review");
  await b.wait("#wf-new-check");
  ok(/shown no test results/.test(await b.text("#wf-new-form")), "with no check command the dialog says the reviewer is shown no test results", await b.text("#wf-new-form"));
  await b.type("#wf-new-check", "make test");
  await b.until("/A step of its own runs it/.test(document.querySelector('#wf-new-form')?.innerText ?? '')", "the hint for a check command");
  ok(true, "with one, the dialog says a step runs it and what the reviewer is shown");
  await b.click("#wf-new-make");
  await b.wait(node("check"), 10000);
  const checked = await view("checked-fix");
  const run = checked.workflow?.steps?.find((s) => s.id === "check")?.on?.enter?.[0]?.run_command?.run;
  ok(JSON.stringify(run) === JSON.stringify(["sh", "-c", "make test"]) && checked.workflow.steps.find((s) => s.id === "build").outcomes.done === "check",
    "the example made with a check command runs it in a step between the build and the review", JSON.stringify(checked.workflow?.steps?.map((s) => s.id)));

  // Make it pressed before the accounts are read: the example's agents wait for the login chosen there, and are not
  // written as Claude Code's own login. Accounts that cannot be read are said, with Try again, and nothing is made.
  const stopAccounts = await b.onLoad(`(() => {
    const real = window.fetch.bind(window);
    window.fetch = async (u, o) => {
      if (String(u).includes('/api/accounts') && (!o || !o.method || o.method === 'GET')) {
        if (window.__accounts === 'fail') return new Response(JSON.stringify({ error: 'the program did not answer' }), { status: 500, headers: { 'content-type': 'application/json' } });
        // A slow program, played by time.
        if (window.__accounts === 'slow') await new Promise((r) => setTimeout(r, 2500));
      }
      if (String(u).includes('/workflow-examples/')) window.__exampleBody = JSON.parse(o?.body ?? '{}');
      return real(u, o);
    };
  })()`);
  const newExample = async (org, name) => {
    await b.goto(`${w.url}#workflows/${org}`);
    await b.reload();
    await b.wait("#wf-new", 20000);
    await b.click("#wf-new");
    await b.wait("#wf-new-name");
    await b.type("#wf-new-name", name);
    await b.click("[aria-label^='Start from:']");
    await choose("Example: Build and review");
    await b.wait("#wf-new-example");
  };
  const late = (await post("/api/orgs", { name: "Late logins" })).org?.id ?? "late-logins";
  const stopSlow = await b.onLoad("window.__accounts = 'slow'");
  await newExample(late, "Slow fix");
  ok(await b.evaluate("!!document.querySelector('#wf-new-accounts-wait')"), "while the accounts are read, the dialog says Make it waits for them", await b.text("#wf-new-form"));
  await b.click("#wf-new-make");
  await waitFor(async () => (await get(`/api/orgs/${late}/agents`)).agents.length === 2, "the example's agents", 20000).catch(() => {});
  const lateAgents = (await get(`/api/orgs/${late}/agents`)).agents;
  const sent = await b.evaluate("window.__exampleBody ?? null");
  ok(lateAgents.length === 2 && !!sent?.account, "pressed before the accounts are read, its agents are made to run as the login the dialog chooses, named", JSON.stringify([sent, lateAgents.map((a) => [a.id, a.kind, a.account])]));
  const broken = (await post("/api/orgs", { name: "No logins read" })).org?.id ?? "no-logins-read";
  await stopSlow();
  const stopFail = await b.onLoad("window.__accounts = 'fail'");
  await newExample(broken, "Broken fix");
  await b.wait("#wf-new-accounts-error", 15000).catch(() => {});
  const failed = await b.text("#wf-new-form");
  ok(/could not be read/.test(failed) && /Try again/.test(failed) && !/No account is offered/.test(failed), "accounts that cannot be read are said as that, with Try again, not as no account offered", failed);
  await b.click("#wf-new-make");
  await b.until("/no login for the agents/.test(document.querySelector('#wf-new-form')?.innerText ?? '')", "the refusal", 10000).catch(() => {});
  ok(/no login for the agents/.test(await b.text("#wf-new-form")) && !(await get(`/api/orgs/${broken}/agents`)).agents.length && !(await get(`/api/orgs/${broken}/workflows`)).workflows.some((x) => x.id === "broken-fix"),
    "Make it then says why and makes nothing", await b.text("#wf-new-form"));
  await stopFail(); await stopAccounts();
} catch (e) { await w.done(e); }
await w.done();
