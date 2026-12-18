// The page's words about who and what: a turn speaks as the account the person named (not "Claude", not an id), its
// wait for a model server is said, an edit's request marks every line, a stopped turn is "stopped", saved settings
// and "Before you start" name what changed, times are written as times, a new agent's file follows its name, a note
// stays on its own page, setup marks the folder picked, a browser with no organization chosen opens where the work
// is, and a page of one organization says where the rest are.
//   node pages-words.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import fs from "node:fs";
import { git, startWorkroom, sleep } from "./kitpage.mjs";

// A stand-in for Antigravity CLI that says its usage with a reset time written as a date, as the real one does.
const bin = fs.mkdtempSync("/var/tmp/workroom-words-bin-");
fs.writeFileSync(`${bin}/agy`, "#!/bin/sh\ncase \"$*\" in\n  --version) echo 'agy 1.5.22 (stand-in)';;\n  'login --status') exit 0;;\n"
  + "  'usage --json') echo '{\"quotas\": [{\"model\": \"gemini-3-pro\", \"used\": 120, \"limit\": 500, \"resetTime\": \"2031-01-01T07:23:36Z\"}]}';;\n  *) exit 2;;\nesac\n");
fs.chmodSync(`${bin}/agy`, 0o755);
process.env.PATH = `${bin}:${process.env.PATH}`;

const w = await startWorkroom("pages-words");
const { b, ok, get, post, press, choose } = w;
const again = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
// Two model servers of the person's own, as far as an account's check asks: GET /v1/models answers.
const servers = [0, 1].map(() => http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen"}]}'); }));
for (const s of servers) await new Promise((r) => s.listen(0, "127.0.0.1", r));
const [qwenAt, llamaAt] = servers.map((s) => `http://127.0.0.1:${s.address().port}`);
const QWEN = "qwen-4-on-this-machine";
const until = (expr, what, ms) => b.until(expr, what, ms);
const view = (id) => get(`/api/tasks/${id}`);
try {
  // ---------------------------------------------------------------------------------------------- accounts by their names
  await post("/api/accounts", { id: QWEN, kind: "claude", label: "Qwen 4 on this machine", base_url: qwenAt, model: "qwen" });
  await post("/api/accounts", { id: "llama-here", kind: "claude", label: "Llama here", base_url: llamaAt, model: "llama" });
  await post("/api/settings", { key: "agent.kinds", value: `${QWEN},llama-here` });
  const consent = await get("/api/consent");
  const can = consent.text.can.join(" | ");
  ok(can.includes("Run Llama here (Claude Code) or Qwen 4 on this machine (Claude Code) instead, in a task you choose it for, on a model server of your own")
    && !can.includes(`account ${QWEN} instead`), "Before you start names an account by the name the person gave it, not by its id", can);
  await again();
  const kinds = (await get("/api/state")).projects.find((p) => p.id === w.project.id).kinds;
  ok(kinds.find((k) => k.word === "llama-here")?.way === "server", "the agents a task can run say how each reaches its model", JSON.stringify(kinds));

  // A new task's agent menu says a model server has no sign-in.
  await b.reload(); await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.click("#task-kind button");
  await until("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].some((e) => /Llama here/.test(e.innerText))", "the agent menu");
  const llamaItem = await b.evaluate("[...document.querySelectorAll('[data-slot=popover-content] [data-slot=command-item]')].find((e) => /Llama here/.test(e.innerText)).innerText");
  ok(/on your model server, with no sign-in/.test(llamaItem) && !/sign-in and network list/.test(llamaItem), "a model server offered for one task is said to have no sign-in", llamaItem);
  await b.key("Escape"); await b.click("#task-cancel");

  // ---------------------------------------------------------------------------------------------- a turn on it
  // The turn sleeps after its program started: meanwhile it is said to wait for its model server. Then it asks to
  // change two lines of a file.
  const t = await post("/api/tasks", { project_id: w.project.id, title: "Two lines", prompt: "quiet\nsleep 10\nedit README.md first\\nsecond|one\\ntwo", kind: QWEN });
  await b.goto(`${w.url}#task-${t.id}`); await b.wait("#task:not([hidden])", 20000);
  await post(`/api/tasks/${t.id}/start`);
  await until("/waiting for its model server/.test(document.querySelector('#working .w-what')?.textContent ?? '')", "the turn to wait for its server", 20000);
  ok((await b.text("#working .w-what")) === "Qwen 4 on this machine is waiting for its model server to answer",
    "a turn whose program started says it waits for its model server, under the account's name", await b.text("#working"));
  await b.wait(".ask-card.perm", 30000);
  ok((await b.text(".ask-card.perm h4")) === "Qwen 4 on this machine wants to change a file", "the request names the account, not Claude", await b.text(".ask-card.perm h4"));
  const asked = await b.text(".ask-card.perm pre");
  ok(asked.endsWith("- first\n- second\n+ one\n+ two"), "every line of the old and the new text is marked", asked);
  await until("/waiting [3-9]s/.test(document.querySelector('.ask-card.perm .wait')?.innerText ?? '')", "the wait to count 3 s", 10000).catch(() => {});
  ok(/waiting [3-9]s/.test(await b.text(".ask-card.perm .wait")), "how long it has waited counts on while the card is up", await b.text(".ask-card.perm .wait"));
  await b.click(".ask-card.perm .perm-more");
  ok(/^Let Qwen 4 on this machine change files without asking/.test(await b.text(".ask-card.perm .always-row")), "always allow names the account", await b.text(".ask-card.perm .always-row"));
  await b.click(".ask-card.perm .perm-deny");
  await until(`fetch('/api/tasks/${t.id}').then((r) => r.json()).then((v) => v.task.state === 'idle')`, "the turn to end", 30000);
  await until("document.querySelectorAll('.msg.agent .who').length > 0", "the agent's words");
  const who = await b.evaluate("[...document.querySelectorAll('.msg.agent .who')].map((e) => e.firstChild.textContent)");
  ok(who.length && who.every((x) => x === "Qwen 4 on this machine"), "the agent's words are under the account's name", JSON.stringify(who));
  ok((await view(t.id)).task.speaker === "Qwen 4 on this machine", "the task says who speaks in it");
  await until("/Reply to Qwen 4 on this machine/.test(document.querySelector('#composer')?.outerHTML ?? '')", "the reply box to name the account", 10000);
  ok(true, "the reply box names the account it goes to");

  // ---------------------------------------------------------------------------------------------- a stopped chat
  const chat = await post("/api/chats", { title: "Long one", prompt: "sleep 60" });
  await until(`fetch('/api/tasks/${chat.id}').then((r) => r.json()).then((v) => v.task.state === 'working')`, "the chat to work", 30000);
  await post(`/api/tasks/${chat.id}/stop`);
  await b.goto(`${w.url}#task-${chat.id}`); await b.wait("#task:not([hidden])", 20000);
  await until("document.querySelector('#t-state')?.textContent === 'stopped'", "the chat's state", 30000);
  ok(true, "a chat turn the person stopped says stopped, not answered");

  // ---------------------------------------------------------------------------------------------- settings
  await w.open("overview");
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 5000);
  const ROW = '[data-key="intake.schedules"]';
  const section = await b.evaluate(`document.querySelector('${ROW}').closest('[data-section]').dataset.section`);
  await b.click(`#settings-nav [data-section="${section}"]`);
  await b.click(`${ROW} button`); await choose("On");
  await until(`/Saved/.test(document.querySelector('${ROW} .setting-label')?.textContent ?? '')`, "the switch to be saved", 10000);
  ok(/Saved, used from the next time a schedule is due/.test(await b.text(`${ROW} .setting-label`)) && !/next turn/.test(await b.text(`${ROW} .setting-label`)),
    "a switch that is not about turns says when it is used in its own words", await b.text(`${ROW} .setting-label`));
  const changed = (await get("/api/consent")).changed;
  ok(changed.length === 1 && /what starts work with nobody at the page/.test(changed[0]), "Before you start names schedules turned on as what changed", JSON.stringify(changed));
  await b.click("#settings-close");
  await again();

  // ---------------------------------------------------------------------------------------------- dates
  await w.open("accounts");
  await until("/Starts again/.test(document.querySelector('#account-list li[data-account=antigravity]')?.innerText ?? '')", "Antigravity's quota", 20000);
  const resets = await b.text("#account-list li[data-account=antigravity]");
  ok(/Starts again \w{3} \d+, 2031/.test(resets) && !/T07:23:36Z/.test(resets), "a reset time a program gave as a date is written as the page writes times", resets);

  // ---------------------------------------------------------------------------------------------- a new agent, a note
  await w.open("agents");
  await b.click("#ag-new"); await b.wait("#ag-form", 10000);
  await b.type("#ag-name", "Text Writer (v2)");
  await until("/agents\\/text-writer-v2\\.md/.test(document.querySelector('#ag-file')?.textContent ?? '')", "the file to follow the name", 5000);
  ok(true, "a new agent's file follows the name typed");
  // A field under the bar of buttons, taking focus, is scrolled clear of it.
  await b.viewport(1440, 640);
  await b.evaluate("document.scrollingElement.scrollTop = 0; document.querySelectorAll('*').forEach((e) => { if (e.scrollTop) e.scrollTop = 0; })");
  const clear = await b.evaluate(`(() => {
    const field = document.querySelector('#ag-model button, #ag-model-text'); field.focus();
    const bar = document.querySelector('#ag-save').closest('.sticky').getBoundingClientRect(), f = field.getBoundingClientRect();
    return [f.bottom <= bar.top + 1, Math.round(f.bottom), Math.round(bar.top)];
  })()`);
  ok(clear[0], "a field that takes focus is not left under the bar of buttons", JSON.stringify(clear));
  await b.viewport();
  await b.click("#ag-save");
  await until("/Added Text Writer/.test(document.querySelector('#toast-text')?.textContent ?? '') && !document.querySelector('#toast').hidden", "the note that it was added");
  ok(fs.existsSync(`${w.base}/settings.toml`) && (await get("/api/orgs/default/agents")).agents.some((a) => a.id === "text-writer-v2"), "the agent is made in the file the form named");
  // Held by the pointer, then the person goes to another page: the note stays behind.
  await b.evaluate("document.querySelector('#toast').dispatchEvent(new PointerEvent('pointerenter'))");
  // A pointer that rests on the note a while: the time is the point.
  await sleep(2000);
  await b.evaluate("location.hash = 'workflows'"); await b.wait("#view-workflows:not([hidden])", 10000);
  await until("document.querySelector('#toast').hidden", "the note to stay behind", 3000);
  ok(true, "a note does not follow the person to another page");
  // A refusal goes by itself too, later than a note.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.click("#task-create");
  await until("!document.querySelector('#toast').hidden && document.querySelector('#toast').classList.contains('bad')", "the refusal");
  // About time itself: past a note's time, the refusal is still there.
  await sleep(6000);
  const stays = !(await b.evaluate("document.querySelector('#toast').hidden"));
  await until("document.querySelector('#toast').hidden", "the refusal to go", 12000);
  ok(stays, "a refusal stays longer than a note, and then goes by itself");
  await b.click("#task-cancel");

  // ---------------------------------------------------------------------------------------------- setup's project step
  const second = `${w.base}/finds/second-repo`;
  fs.mkdirSync(second, { recursive: true });
  git(second, "init", "-q", "-b", "main"); fs.writeFileSync(`${second}/README.md`, "# 2\n"); git(second, "add", "-A"); git(second, "commit", "-q", "-m", "first");
  await w.open("overview");
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  const name = await b.evaluate("document.querySelector('#su-file-name').innerHTML");
  ok(/\/<wbr>/.test(name) && (await b.evaluate("getComputedStyle(document.querySelector('#su-file-name')).overflowWrap")) === "break-word",
    "the settings file's path wraps after its slashes, not inside a folder's name", name);
  for (let i = 0; i < 8 && !(await b.evaluate("!!document.querySelector('#su-picker [data-pick=clone]')")); i++) { await b.click("#su-next"); await b.settle(5000); }
  await b.wait("#su-picker [data-role=look]", 10000);
  await b.type("#su-picker [data-role=look]", `${w.base}/finds`); await b.click("#su-picker [data-role=scan]");
  await b.wait("#su-picker-found .ap-item", 20000);
  await b.click("#su-picker-found .ap-item");
  await b.wait("#su-add", 20000);
  ok(await b.evaluate("document.querySelector('#su-picker-found .ap-item').getAttribute('aria-pressed') === 'true'"), "the folder clicked is marked as the one picked");
  await b.click("#su-add");
  await b.wait("#su-added", 20000);
  ok(/^Added second-repo\./.test(await b.text("#su-added")), "right after Add project, it says the project was added", await b.text("#su-project"));
  await b.click("#setup-skip");
  await b.evaluate("document.querySelectorAll('[data-slot=dialog-content] button').forEach((e) => { if (/close/i.test(e.getAttribute('aria-label') ?? '')) e.click(); })");

  // ---------------------------------------------------------------------------------------------- organizations
  // The project, its agent and its workflow are in Text Tools; a browser that chose no organization opens there.
  await post("/api/orgs", { name: "Text Tools" });
  await post(`/api/projects/${w.project.id}/settings`, { key: "org", value: "text-tools" });
  await post("/api/orgs/text-tools/agents", { name: "Editor", kind: "claude" });
  await post("/api/orgs/text-tools/workflows", { text: "schema: 1\nid: tidy\nname: Tidy\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  - id: done\n    name: Done\n    category: done\n" });
  const recent = await post("/api/tasks", { project_id: w.project.id, title: "Recent work", prompt: "say done" });
  await post(`/api/tasks/${recent.id}/start`);
  await until(`fetch('/api/tasks/${recent.id}').then((r) => r.json()).then((v) => v.task.state === 'idle')`, "the recent turn", 30000);
  await b.evaluate("localStorage.removeItem('workroom.org'); location.hash = 'agents'"); await b.reload(); await b.wait("#view-agents:not([hidden])", 20000);
  await until("/Editor/.test(document.querySelector('#named-agents')?.innerText ?? '')", "Text Tools' agents", 10000);
  ok(!/No agents in/.test(await b.text("#named-agents")) && (await b.evaluate("localStorage.getItem('workroom.org')")) === null,
    "a browser with no organization chosen opens the one of the project in use, without choosing it for good", await b.text("#named-agents"));
  // Default chosen: the page says where the rest are, and switches there.
  await b.evaluate("localStorage.setItem('workroom.org', 'default'); location.hash = 'agents'"); await b.reload(); await b.wait("#ag-elsewhere", 20000);
  ok(/Showing Default\. 1 more in other organizations\./.test(await b.text("#ag-elsewhere")) && /Switch to Text Tools \(1\)/.test(await b.text("#ag-elsewhere")),
    "Agents of Default says how many agents the other organizations have", await b.text("#ag-elsewhere"));
  await b.click("#ag-elsewhere [data-switch-org=text-tools]");
  await until("/Editor/.test(document.querySelector('#named-agents')?.innerText ?? '')", "the switch", 10000);
  ok((await b.evaluate("localStorage.getItem('workroom.org')")) === "text-tools", "its switch chooses the other organization");
  await b.evaluate("localStorage.setItem('workroom.org', 'default'); location.hash = 'workflows'"); await b.reload(); await b.wait("#wf-elsewhere", 20000);
  ok(/Showing Default\. 1 more in other organizations\./.test(await b.text("#wf-elsewhere")) && /Switch to Text Tools \(1\)/.test(await b.text("#wf-elsewhere")),
    "Workflows of Default says how many workflows of their own the other organizations have", await b.text("#wf-elsewhere"));

  // ---------------------------------------------------------------------------------------------- a flagged item
  // Its step's agent could not start (a budget is used up): it is in the step and waits for the person, which the
  // conversation says instead of asking it to be moved to a step.
  await post("/api/orgs/text-tools/workflows", { text: "schema: 1\nid: auto\nname: Auto\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n"
    + "  - id: build\n    name: Building\n    category: active\n    on:\n      enter: [start_agent]\n  - id: done\n    name: Done\n    category: done\n" });
  await post("/api/budgets", { id: "used-up", scope: "org:text-tools", measure: "turns", limit: "1", period: "day" });
  const flagged = await post("/api/tasks", { project_id: w.project.id, title: "Flagged", prompt: "say built", workflow: "auto" });
  await post(`/api/tasks/${flagged.id}/move`, { step: "build" });
  await until(`fetch('/api/tasks/${flagged.id}').then((r) => r.json()).then((v) => v.workflow.needs_person)`, "the item to be flagged", 30000);
  await b.goto(`${w.url}#task-${flagged.id}`); await b.wait("#task:not([hidden]) .chat-empty", 20000);
  const empty = await b.text(".chat-empty");
  ok(/It is in Building and waits for you: .*budget/.test(empty) && /Run the step again, or move it to another step/.test(empty) && !/Move it to a step of its workflow/.test(empty),
    "an item flagged in its step says why it waits, not that it should be moved to a step", empty);
} catch (e) {
  await w.done(e).catch(() => {});
} finally {
  for (const s of servers) s.close();
  fs.rmSync(bin, { recursive: true, force: true });
}
await w.done();
