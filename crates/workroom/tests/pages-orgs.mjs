// The Organizations and Agents pages: an organization made, opened and removed from the page, a project put in it and
// back, and an agent of it made, changed and removed there, each checked against what the API then holds; then both
// pages at a phone's width.
//   node pages-orgs.mjs WORKROOM [PICTURE-FOLDER]
import fs from "node:fs";
import { git, startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-orgs");
const { b, ok, get, post, answer, fits, pick } = w;
const ORG = "field-notes-desk";
const orgOf = async (id) => (await get("/api/orgs")).orgs.find((o) => o.id === id);
const agentsOf = async () => (await get(`/api/orgs/${ORG}/agents`)).agents;
// A choice in one of the page's menus: its button, then the item with these words.

try {
  // A tool of this machine, so an agent can be given one; "Before you start" is accepted again after it.
  await post("/api/mcp", { id: "notes", command: "/bin/cat" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // The built-in organization is there, says why it cannot be removed, and has no Remove.
  await w.open("orgs");
  await b.wait("[data-org=default]", 10000);
  ok(!(await b.evaluate("!!document.querySelector('[data-org=default] .org-remove')")) && /settings folder itself/.test(await b.text("[data-org=default]")),
    "the built-in organization has no Remove, and says why it stays", await b.text("[data-org=default]"));
  ok(/what it is for|research desk/.test(await b.text("#view-orgs")), "the page says in plain words what an organization is for");

  // New organization, from its dialog.
  await b.click("#org-new"); await b.wait("#org-form", 5000);
  await b.click("#org-save");
  ok(/Give it a name first/.test(await b.text("#org-form")), "saving with no name says what is missing", await b.text("#org-form"));
  await b.type("#org-name", "Field notes desk"); await b.type("#org-about", "Keeps the notes of each visit"); await b.type("#org-notes", "Write the date first.");
  await b.click("#org-save");
  await b.wait(`[data-org=${ORG}]`, 10000);
  const made = await orgOf(ORG);
  ok(made?.name === "Field notes desk" && made.about === "Keeps the notes of each visit" && made.notes === "Write the date first.", "the new organization is in GET /api/orgs, with its line and notes", JSON.stringify(made));
  ok(/0\s*agents/.test(await b.text(`[data-org=${ORG}]`)), "its card counts its agents", await b.text(`[data-org=${ORG}]`));

  // Edit it.
  await b.click(`[data-org=${ORG}] .org-edit`); await b.wait("#org-form", 5000);
  await b.type("#org-about", "Keeps the notes of every visit"); await b.click("#org-save");
  await b.until(`fetch('/api/orgs').then((r) => r.json()).then((v) => v.orgs.find((o) => o.id === '${ORG}')?.about === 'Keeps the notes of every visit')`, "the edit to be saved");
  ok(true, "Edit changes its line about it");

  // Put the project in it, from the project's menu. The project names a workflow of the built-in organization for its
  // new tasks, which the new one has not got: the move asks which of the new one's workflows they get, or none (its
  // default), instead of being refused with a command to type.
  const pid = w.project.id;
  await post("/api/orgs/default/workflows", { text: ["schema: 1", "id: check-by-me", "name: Check by me", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog", "  - id: done", "    name: Done", "    category: done", ""].join("\n") });
  await post(`/api/projects/${pid}/settings`, { key: "workflow", value: "check-by-me" });
  await b.wait(`[data-project="${pid}"] .project-org button`, 5000);
  await pick(`[data-project="${pid}"] .project-org`, "Field notes desk");
  await b.wait("#org-move-go", 10000); await b.until("/None/.test(document.querySelector('#org-move')?.innerText ?? '')", "its workflows", 10000).catch(() => {});
  const asked = await b.text("#org-move");
  ok(/Move .* to Field notes desk/.test(asked) && /check-by-me/.test(asked) && /None/.test(asked) && (await get("/api/state")).projects.find((p) => p.id === pid)?.org !== ORG,
    "moving a project that names a workflow asks which of the new organization's workflows it gets first, and moves nothing yet", asked);
  await b.click("#org-move-go");
  await b.until(`fetch('/api/state').then((r) => r.json()).then((s) => s.projects.find((p) => p.id === ${pid})?.org === '${ORG}')`, "the project to be in it");
  await b.gone("#org-move", 10000).catch(() => {});
  const moved = await get(`/api/projects/${pid}/settings`);
  ok((await orgOf(ORG)).projects.includes(pid) && moved.workflow === null && moved.org === ORG && !(await b.evaluate("!!document.querySelector('#org-move')")),
    "Move it puts the project in the organization, its new tasks on that organization's default workflow", JSON.stringify({ org: moved.org, workflow: moved.workflow, now: moved.workflow_now }));

  // Open switches to it and goes to its agents.
  await b.click(`[data-org=${ORG}] .org-open`);
  await b.until(`location.hash === '#agents/${ORG}' && !document.querySelector('#view-agents').hidden`, "the Agents page, of the organization by its address");
  ok(await b.evaluate(`localStorage.getItem('workroom.org') === '${ORG}'`) && /Field notes desk/.test(await b.text("#org-switch")), "Open switches the organization", await b.text("#org-switch"));
  await b.until("/No agents in Field notes desk yet/.test(document.querySelector('#view-agents').innerText)", "the empty state");
  ok(true, "an organization with no agents says how to make one");

  // A new agent, with the four parts of its form.
  await b.click("#ag-new"); await b.wait("#ag-form", 5000);
  const heads = await b.evaluate("[...document.querySelectorAll('#ag-form section h3')].map((h) => h.innerText.trim())");
  ok(JSON.stringify(heads) === JSON.stringify(["Who it is", "How it thinks", "What it can use", "How it works on its own"]), "the agent's form has its four parts, in order", JSON.stringify(heads));
  await b.type("#ag-name", "Weekly writer"); await b.type("#ag-about", "Turns the visit notes into a letter");
  const listed = await b.evaluate("!!document.querySelector('#ag-model button')");
  if (listed) await pick("#ag-model", "Sonnet"); else await b.type("#ag-model-text", "sonnet");
  await pick("#ag-mode", "Plans first");
  await b.click("#ag-tool-notes");
  await b.type("#ag-instructions", "Keep it under a page.");
  await b.click("#ag-save");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.some((a) => a.id === 'weekly-writer'))`, "the agent to be made");
  let a = (await agentsOf()).find((x) => x.id === "weekly-writer");
  ok(a?.model === "sonnet" && a.mode === "plan" && a.about === "Turns the visit notes into a letter" && a.instructions === "Keep it under a page." && JSON.stringify(a.tools) === '["notes"]',
    "the agent made on the page is in its organization's agents, with its model, mode, tool and instructions", JSON.stringify(a));
  ok(!(await get("/api/orgs/default/agents")).agents.some((x) => x.id === "weekly-writer"), "and not in the built-in organization's");
  await b.wait('[data-agent="weekly-writer"]', 5000);
  ok(/Weekly writer/.test(await b.text('[data-agent="weekly-writer"]')) && /sonnet/.test(await b.text('[data-agent="weekly-writer"]')), "its card shows its name and what it runs on", await b.text('[data-agent="weekly-writer"]'));
  await w.shot("orgs-agent.png");
  // The agent open is in the address, and a reload opens it again.
  ok((await b.evaluate("location.hash")) === `#agents/${ORG}/weekly-writer`, "the agent open is in the address", await b.evaluate("location.hash"));
  await b.reload();
  await b.until("document.querySelector('#ag-form #ag-name')?.value === 'Weekly writer'", "the agent after a reload", 20000).catch(() => {});
  ok((await b.evaluate("document.querySelector('#ag-form #ag-name')?.value")) === "Weekly writer" && /Field notes desk/.test(await b.text("#org-switch")),
    "a reload opens the same agent of the same organization", await b.evaluate("location.hash"));

  // Change its model in place.
  await b.wait("#ag-form #ag-who", 5000);
  if (listed) await pick("#ag-model", "Opus"); else await b.type("#ag-model-text", "opus");
  ok(/Not saved yet/.test(await b.text("#ag-form")), "a change says it is not saved yet");
  await b.click("#ag-save");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.find((a) => a.id === 'weekly-writer')?.model === 'opus')`, "the model to change");
  a = (await agentsOf()).find((x) => x.id === "weekly-writer");
  ok(a.model === "opus" && a.mode === "plan" && JSON.stringify(a.tools) === '["notes"]', "Save changes its model and keeps the rest", JSON.stringify(a));

  // The built-in organization has an agent of the same id. Opened by its address while this one has a change not
  // saved, the panel is that agent's own, not this one's draft over it (which Save would have written into it).
  // Both lists are read once first, so neither is loading when the address changes.
  await post("/api/orgs/default/agents", { name: "Weekly writer", about: "The built-in organization's own", kind: "claude" });
  await b.evaluate("location.hash = '#agents/default'");
  await b.until("/built-in organization's own/.test(document.querySelector('#view-agents [data-agent=\"weekly-writer\"]')?.innerText ?? '')", "the built-in organization's list");
  await b.evaluate(`location.hash = '#agents/${ORG}/weekly-writer'`);
  await b.until("document.querySelector('#ag-form #ag-about')?.value === 'Turns the visit notes into a letter'", "this organization's agent again");
  await b.type("#ag-about", "Words not saved");
  await b.evaluate("location.hash = '#agents/default/weekly-writer'");
  const builtIn = "document.querySelector('#ag-form #ag-about')?.value === \"The built-in organization's own\"";
  await b.until(builtIn, "the built-in organization's agent in the panel").catch(() => {});
  ok(await b.evaluate(builtIn), "an agent of the same id in another organization opens with its own values, not the draft of the one before",
    await b.evaluate("document.querySelector('#ag-form #ag-about')?.value"));
  await post("/api/orgs/default/agents/weekly-writer/remove");
  // A new agent's draft closes when another organization is picked in the side column.
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.click("#ag-new", 10000); await b.wait("#ag-form #ag-name", 5000);
  await b.type("#ag-name", "Draft of the desk");
  await b.click("#org-switch"); await b.click("[role=menuitem][data-org=default]", 5000);
  await b.until("/Default/.test(document.querySelector('#org-switch').innerText)", "the built-in organization"); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#ag-form')")), "a new agent's draft closes when another organization is picked in the side column");
  await b.evaluate(`location.hash = '#agents/${ORG}/weekly-writer'`);
  await b.until("document.querySelector('#ag-form #ag-about')?.value === 'Turns the visit notes into a letter'", "the organization's own agent again");

  // New task as this agent goes in the organization's own project, with the agent picked from that organization's list.
  await b.wait("#ag-form .ag-task:not([disabled])", 5000);
  await b.click("#ag-form .ag-task"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.until(`document.querySelector('#task-project')?.dataset.value === '${pid}' && document.querySelector('#task-named')?.dataset.value === 'weekly-writer'`, "the form to take the agent and its project");
  ok(/Weekly writer's instructions/.test(await b.text("#task-named-note")), "New task from an organization's agent picks a project of that organization and the agent", await b.text("#task-form"));
  await b.click("#task-cancel"); await b.until("document.querySelector('#task-dialog').hidden", "the form to close");

  // At a phone's width: the list, the agent in a sheet, and the organizations, none running off the side.
  await b.viewport(390, 844);
  await w.open("agents"); await b.wait('[data-agent="weekly-writer"] .ag-open', 10000);
  ok(await fits(), "the Agents page fits a phone's width", await b.evaluate("`${document.scrollingElement.scrollWidth} > ${innerWidth}`"));
  await b.click('[data-agent="weekly-writer"] .ag-open'); await b.wait("[data-slot=sheet-content] #ag-form", 5000);
  ok(await fits() && await b.evaluate("document.querySelector('[data-slot=sheet-content]').scrollWidth <= innerWidth"), "an agent opens in a sheet that fits a phone's width");
  await b.key("Escape");
  await w.open("orgs"); await b.wait(`[data-org=${ORG}]`, 10000);
  ok(await fits(), "the Organizations page fits a phone's width", await b.evaluate("`${document.scrollingElement.scrollWidth} > ${innerWidth}`"));
  await w.shot("orgs-phone.png");
  await b.viewport();

  // Remove the agent, after the confirm.
  await w.open("agents"); await b.wait('[data-agent="weekly-writer"] .ag-open', 10000);
  await b.click('[data-agent="weekly-writer"] .ag-open'); await b.wait("#ag-form .ag-remove", 5000);
  await b.click("#ag-form .ag-remove"); await answer("Keep it");
  ok((await agentsOf()).some((x) => x.id === "weekly-writer"), "Keep it keeps the agent");
  await b.click("#ag-form .ag-remove"); await answer("Remove it");
  await b.until(`fetch('/api/orgs/${ORG}/agents').then((r) => r.json()).then((v) => v.agents.length === 0)`, "the agent to go");
  ok(!(await b.evaluate("!!document.querySelector('[data-agent=\"weekly-writer\"]')")), "Remove takes the agent away, on the page and in the API");

  // New agent opened before this machine's programs have answered: once they do, it runs the machine's default
  // program, not the "claude" it was drawn with. The answer is held back in the page, and says another program is
  // the default, as a machine whose default is not Claude Code says it.
  const other = (await get("/api/agent-programs")).agents.find((p) => p.kind !== "claude");
  const otherName = (await get(`/api/orgs/${ORG}/agents`)).kinds.find((k) => k.kind === other.kind).name;
  await b.goto(w.url);
  await b.evaluate(`(() => {
    const real = window.fetch;
    let go; const gate = new Promise((r) => (go = r));
    window.__programsGo = go;
    window.fetch = async (url, init) => {
      const r = await real(url, init);
      if (!String(url).startsWith('/api/agent-programs')) return r;
      const v = await r.json(); await gate;
      for (const p of v.agents) p.default = p.kind === ${JSON.stringify(other.kind)};
      return new Response(JSON.stringify(v), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.click("#ag-new", 20000); await b.wait("#ag-form #ag-kind button", 5000);
  const drawn = await b.text("#ag-kind button");
  await b.evaluate("window.__programsGo()");
  await b.wait("#agent-programs [data-program]", 10000); await b.settle();
  ok((await b.text("#ag-kind button")).includes(otherName) && !/Not saved yet/.test(await b.text("#ag-form")),
    "a new agent opened before the programs answered takes the machine's default program once they do", `${drawn} -> ${await b.text("#ag-kind button")}`);
  await b.evaluate("[...document.querySelectorAll('#ag-form button')].find((x) => x.innerText.trim() === 'Cancel').click()");
  await b.gone("#ag-form", 5000);

  // A program that cannot start says why in a few plain words, and what it printed is folded away under them.
  await b.goto(w.url);
  await b.evaluate(`(() => {
    const real = window.fetch;
    window.fetch = async (url, init) => {
      const r = await real(url, init);
      if (!String(url).startsWith('/api/agent-programs')) return r;
      const v = await r.json();
      const p = v.agents.find((x) => x.found);
      Object.assign(p, { version: null, version_error: 'Hermes Agent could not start: a file it needs is missing',
        version_output: '~/.local/bin/hermes: line 4: ~/.hermes/venv/bin/python: No such file or directory' });
      window.__broken = p.kind;
      return new Response(JSON.stringify(v), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.evaluate(`location.hash = '#agents/${ORG}'`);
  await b.wait("#agent-programs .ag-start-error", 10000);
  const broken = await b.evaluate("window.__broken");
  const card = `#agent-programs [data-program="${broken}"]`;
  ok((await b.text(`${card} .ag-start-error`)) === "Hermes Agent could not start: a file it needs is missing"
    && await b.evaluate(`!document.querySelector('${card} .ag-start-output').open && /No such file or directory/.test(document.querySelector('${card} .ag-start-output pre').textContent)`),
    "a program that cannot start shows a short plain reason, with what it printed folded away", await b.text(card));

  // A browser that has chosen no organization opens where the work is, worked out once for the visit: a turn that
  // ends in another organization's project meanwhile does not move the page, nor close a new agent half written.
  const repo2 = `${w.base}/repo2`;
  fs.mkdirSync(repo2); git(repo2, "init", "-q", "-b", "main"); fs.writeFileSync(`${repo2}/README.md`, "# two\n"); git(repo2, "add", "-A"); git(repo2, "commit", "-q", "-m", "first");
  const p2 = (await post("/api/projects", { path: repo2, start_tracking: false })).id;
  const turnIn = async (project, title) => {
    const t = (await post("/api/tasks", { project_id: project, title, prompt: "say done" })).id;
    await post(`/api/tasks/${t}/start`);
    for (let i = 0; i < 200 && (await get(`/api/tasks/${t}`)).task.state !== "idle"; i++) await sleep(150);
  };
  await turnIn(pid, "Note the visit");
  await b.goto(w.url);
  await b.evaluate("localStorage.removeItem('workroom.org')");
  await b.reload();
  await b.evaluate("location.hash = '#agents'");
  await b.until("/Field notes desk/.test(document.querySelector('#org-switch')?.innerText ?? '')", "the organization where the work is", 15000).catch(() => {});
  ok(/Field notes desk/.test(await b.text("#org-switch")), "with none chosen, the page opens on the organization of the project worked on last", await b.text("#org-switch"));
  await b.click("#ag-new"); await b.wait("#ag-form", 5000);
  await b.type("#ag-name", "Half written");
  await turnIn(p2, "Tidy the other readme");
  // That nothing changes is the check: the time the page takes to hear of the turn's end, and more.
  await sleep(1500);
  ok(await b.evaluate("document.querySelector('#ag-form #ag-name')?.value === 'Half written'") && /Field notes desk/.test(await b.text("#org-switch")),
    "a turn ending in another organization's project leaves the organization and the half-written agent as they were", await b.text("#org-switch"));
  await b.evaluate("[...document.querySelectorAll('#ag-form button')].find((x) => x.innerText.trim() === 'Cancel')?.click()");
  await b.gone("#ag-form", 5000).catch(() => {});

  // Removing the organization while the project is in it is refused in words; once the project is back, it goes.
  await w.open("orgs"); await b.wait(`[data-org=${ORG}] .org-remove`, 10000);
  await b.click(`[data-org=${ORG}] .org-remove`);
  ok(/Put each in another organization first/.test(await b.text("[data-slot=alert-dialog-content]")), "the confirm says the project must leave first", await b.text("[data-slot=alert-dialog-content]"));
  await answer("Remove it");
  ok(!!(await orgOf(ORG)), "an organization with a project is not removed");
  await pick(`[data-project="${pid}"] .project-org`, "Default");
  await b.until(`fetch('/api/state').then((r) => r.json()).then((s) => s.projects.find((p) => p.id === ${pid})?.org === 'default')`, "the project to be back");
  await b.click(`[data-org=${ORG}] .org-remove`); await answer("Remove it");
  await b.until(`fetch('/api/orgs').then((r) => r.json()).then((v) => !v.orgs.some((o) => o.id === '${ORG}'))`, "the organization to go");
  await b.until(`!document.querySelector('[data-org=${ORG}]')`, "its card to go");
  ok(await b.evaluate("/Default/.test(document.querySelector('#org-switch').innerText)"), "removing the open organization goes back to the built-in one", await b.text("#org-switch"));
} catch (e) { await w.done(e); }
await w.done();
