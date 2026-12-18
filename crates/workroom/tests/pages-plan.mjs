// Plan mode's request to start work (Claude Code's ExitPlanMode): the task's page shows the plan the request carries,
// drawn as Markdown, under "wants to start work on this plan", with Start work and Keep planning and no "always"; a
// request with no plan says so instead of showing `{}`. Needs you names the plan and sends the person to read it.
//   node pages-plan.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-plan");
const { b, ok, get, post } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const asked = async (id) => (await view(id)).permissions?.[0];

try {
  const planned = (await post("/api/tasks", { project_id: pid, title: "Fix the parser", mode: "plan",
    prompt: "plan # Fix the parser\\n\\n1. Read **parser.rs**\\n2. Add a test for an empty line\nwrite parser.rs fixed" })).id;
  await post(`/api/tasks/${planned}/start`);
  const p = await waitFor(() => asked(planned), "the request to start work");
  ok(p.tool === "ExitPlanMode" && /Add a test for an empty line/.test(p.input?.plan ?? ""), "the request carries the plan the agent wrote", JSON.stringify(p));

  await w.open("overview");
  const need = `#needs-list .need[data-task='${planned}']`;
  // The row comes first, and what is asked fills it in when the page has read it.
  await b.until(`/wants to start on its plan/.test(document.querySelector(${JSON.stringify(need)})?.innerText ?? '')`, "the plan in Needs you", 15000).catch(() => {});
  const needText = await b.text(need);
  ok(/wants to start on its plan/.test(needText) && /Fix the parser/.test(needText) && !/\{\}/.test(needText),
    "Needs you says the agent wants to start on its plan, and shows its start", needText);
  ok(await b.evaluate(`!document.querySelector("${need} .need-allow") && !document.querySelector("${need} .need-always")`),
    "a plan is not approved from Needs you, unread");
  ok(/Read the plan/.test(needText), "Needs you sends the person to read the plan", needText);

  await b.evaluate(`location.hash = "task-${planned}"`);
  await b.wait("#asks .plan", 15000);
  const card = await b.text("#asks .plan");
  ok(/wants to start work on this plan/.test(card) && !/ExitPlanMode/.test(card), "the card says what is asked in words", card);
  ok(await b.evaluate(`document.querySelector("#asks .plan .plan-text strong")?.innerText === "parser.rs"`), "the plan is drawn as Markdown");
  ok(await b.evaluate(`!document.querySelector("#asks .plan .perm-more")`), "a plan has no \"always allow\"");
  const stream = await b.evaluate(`document.querySelector("#stream").textContent`);
  ok(/Planned/.test(await b.text("#stream")) && /waiting for you/.test(await b.text("#stream")) && !/Changed/.test(await b.text("#stream")),
    "the conversation counts the plan file as planning, not as a change to the project, and waits", await b.text("#stream"));
  ok(/Wrote its plan/.test(stream) && /Asks to start work on its plan/.test(stream) && /Add a test for an empty line/.test(stream),
    "its steps say the plan was written and that the agent asks to start on it, with the plan", stream);
  await w.shot?.("plan-card.png");
  await b.click("#asks .plan-start");
  // The task leaves plan mode: the agent's change, in the same turn, is asked about as the rules say, not refused.
  const change = await waitFor(async () => { const q = await asked(planned); return q && q.id !== p.id ? q : null; }, "the agent's change after the plan");
  const after = await view(planned);
  ok(change.tool === "Write" && after.task.mode === "ask", "after Start work the task asks before edits, and the agent's change waits for the person", JSON.stringify([change.tool, after.task.mode]));
  ok(after.events.some((e) => e.kind === "note" && /You approved the plan, so the task left plan mode/.test(e.data?.text ?? "")), "the conversation says the task left plan mode");
  await post(`/api/permissions/${change.id}/answer`, { decision: "allow" });
  await waitFor(async () => (await view(planned)).task.state !== "working", "the turn to end");
  const events = (await view(planned)).events ?? [];
  ok(events.some((e) => e.kind === "answer" && e.data?.tool === "ExitPlanMode" && e.data?.decision === "allow"), "Start work allows the request");
  ok(events.some((e) => e.kind === "say" && /the plan was approved/.test(e.data?.text ?? "")) && events.some((e) => e.kind === "say" && /wrote parser.rs/.test(e.data?.text ?? "")),
    "the agent goes on with its plan approved, and makes its change", JSON.stringify(events.filter((e) => e.kind === "say").map((e) => e.data?.text)));

  // A plan that could not be written: the request is empty, and the card says so.
  const blind = (await post("/api/tasks", { project_id: pid, title: "Tidy the docs", mode: "plan", prompt: "plannone" })).id;
  await post(`/api/tasks/${blind}/start`);
  await waitFor(() => asked(blind), "the empty request");
  await b.evaluate(`location.hash = "task-${blind}"`);
  await b.wait("#asks .plan .plan-none", 15000);
  ok(/No plan text was sent/.test(await b.text("#asks .plan")) && !/\{\}/.test(await b.text("#asks .plan")), "an empty request says no plan was sent", await b.text("#asks .plan"));
  await b.click("#asks .plan-keep");
  await b.type("#asks .perm-why", "Start with the index page.");
  await b.click("#asks .plan-keep-send");
  await waitFor(async () => (await view(blind)).task.state !== "working", "the turn to end");
  const said = ((await view(blind)).events ?? []).filter((e) => e.kind === "say").map((e) => e.data?.text).join("\n");
  ok(/still planning: The person wants you to keep planning.*Start with the index page/.test(said), "Keep planning tells the agent, with the person's words", said);
  ok((await view(blind)).task.mode === "plan", "Keep planning leaves the task in plan mode");
  // An "always allow" for a plan is taken as one answer: nothing stands for later plans.
  const again = (await post("/api/tasks", { project_id: pid, title: "Plan twice", mode: "plan", prompt: "plan One\nplan Two" })).id;
  await post(`/api/tasks/${again}/start`);
  const first = await waitFor(() => asked(again), "the first plan");
  await post(`/api/permissions/${first.id}/answer`, { decision: "allow_always", scope: "task" });
  const second = await waitFor(async () => { const q = await asked(again); return q && q.id !== first.id ? q : null; }, "the second plan to ask too");
  ok(/Two/.test(second.input?.plan ?? ""), "the second plan is asked about again", JSON.stringify(second));
  await post(`/api/permissions/${second.id}/answer`, { decision: "deny" });
  await waitFor(async () => (await asked(again))?.id !== second.id, "the denied plan to be answered", 10000);

  // A step that only reads (`access: read`): an item in plan mode does not plan first there, as there is nothing it
  // could carry out. A plan request its agent sends anyway says the agent can only read here, and letting it go on
  // switches nothing: the change it then tries is refused by the step, and the task keeps plan mode for later.
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: reads", "name: Reads", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: look", "    name: Looking", "    category: active", "    access: read", "    on:", "      enter: [start_agent]", "      turn_end: [use_outcome]", "    outcomes:", "      done: done",
    "  - id: done", "    name: Done", "    category: done", "",
  ].join("\n") });
  const look = (await post("/api/tasks", { project_id: pid, title: "Review the parser", mode: "plan", workflow: "reads",
    prompt: "blocks\nplan # Review the parser\\n\\n1. Read parser.rs\nwrite parser.rs fixed" })).id;
  await post(`/api/tasks/${look}/move`, { step: "look" });
  const lp = await waitFor(() => asked(look), "the plan request in the step that only reads");
  const early = ((await view(look)).events ?? []).filter((e) => e.kind === "say").map((e) => e.data?.text).join("\n");
  ok(/mode default/.test(early) && !/mode plan/.test(early), "a turn that only reads does not start the agent in plan mode", early);
  await b.evaluate(`location.hash = "task-${look}"`);
  await b.wait("#asks .plan .plan-reads", 15000);
  const reading = await b.text("#asks .plan");
  ok(/only reads the work/.test(reading) && /change no file/.test(reading) && !/Each change it makes then follows your rules for edits/.test(reading) && !/Start work/.test(reading),
    "in a step that only reads, the plan card says the agent can only read and report, and promises no edits", reading);
  ok(/Go on, reading only/.test(await b.text("#asks .plan .plan-start")), "its button says the agent goes on reading only", await b.text("#asks .plan .plan-start"));
  await w.shot?.("plan-card-reads.png");
  await b.click("#asks .plan-start");
  await waitFor(async () => { const v = await view(look); return v.task.state !== "working" && !v.permissions?.length ? v : null; }, "the reading turn to end");
  const lv = await view(look);
  const lsaid = (lv.events ?? []).filter((e) => e.kind === "say").map((e) => e.data?.text).join("\n");
  ok(lv.task.mode === "plan", "letting it go on leaves the task in plan mode, for the next step that writes", lv.task.mode);
  ok(/not allowed to write parser.rs: This step only reads the work/.test(lsaid) && lv.events.some((e) => e.kind === "answer" && e.data?.tool === "Write" && e.data?.decision === "deny" && e.data?.by !== "person"),
    "the change it tries after is refused by the step, with no question to the person", lsaid);
  ok(lv.events.some((e) => e.kind === "note" && /This step only reads the work, so it changes no file here/.test(e.data?.text ?? ""))
    && !lv.events.some((e) => e.kind === "note" && /left plan mode/.test(e.data?.text ?? "")),
    "the conversation says the agent goes on reading, not that the task left plan mode", JSON.stringify(lv.events.filter((e) => e.kind === "note").map((e) => e.data?.text)));
} catch (e) {
  ok(false, "the walk ended early", e.stack);
} finally {
  await w.stop();
  w.end();
}
