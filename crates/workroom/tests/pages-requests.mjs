// Requests between goals on the page: a task's Details ask another goal for work through Ask a goal, checked against
// what the API then holds; the Overview lists the request and where it stands; once the request's task ends, the
// answer shows in the asking task's Details; an agent's proposal that names a goal says so on its card.
//   node pages-requests.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-requests");
const { b, ok, get, post, pick } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
async function turn(id, text) {
  const before = (await view(id)).turns.length;
  await post(`/api/tasks/${id}/prompt`, { text });
  await waitFor(async () => { const v = await view(id); return v.task.state === "idle" && v.turns.length > before; }, `item ${id}'s turn`);
}

try {
  await post("/api/orgs/default/goals", { name: "Product" });
  await post("/api/orgs/default/goals", { name: "Design system", about: "One look for every product" });
  const asker = (await post("/api/tasks", { project_id: pid, title: "Checkout page", prompt: "say ready", goal: "product" })).id;
  await post(`/api/tasks/${asker}/start`);
  await waitFor(async () => (await view(asker)).task.state === "idle", "the asker to start");

  // Ask a goal from the task's Details, as a person does.
  await b.goto(`${w.url}#task-${asker}`);
  await b.wait("#d-requests #request-new", 20000);
  // The list is read after the panel shows: wait for it, not for a moment.
  await b.until("/No requests/.test(document.querySelector('#d-requests').innerText)", "the empty list", 10000).catch(() => {});
  ok(/No requests/.test(await b.text("#d-requests")), "a task's Details say it has no requests yet", await b.text("#d-requests"));
  await b.click("#request-new");
  await b.wait("#request-form", 5000); await b.settle();
  await b.click("#request-save");
  await b.until("/Pick the goal/.test(document.querySelector('#request-form').innerText)", "the dialog to ask for a goal");
  ok((await get("/api/requests")).requests.length === 0, "Ask it with no goal says to pick one, and asks nothing");
  await pick("#request-goal", "Design system");
  await b.type("#request-title", "Button colours");
  await b.type("#request-prompt", "writenow colours.txt blue\nsay the colours are blue");
  await w.shot("requests-dialog.png");
  await b.click("#request-save");
  await b.wait("#d-requests [data-request]", 10000);
  const made = (await get("/api/requests")).requests;
  const links = await get(`/api/tasks/${asker}/links`);
  ok(made.length === 1 && made[0].from_task === asker && made[0].to_goal === "design-system" && made[0].wait === true && links.blocked === true,
    "Ask it makes the request: a task in the goal asked, which this task waits on", JSON.stringify([made, links]));
  const to = made[0].to_task;
  const row = await b.text("#d-requests [data-request]");
  ok(/Asked Design system/.test(row) && /Button colours/.test(row), "the Details list the request with the goal asked and its task", row);
  ok((await view(to)).task.goal === "design-system", "the request's task is in the goal asked");

  // The Overview lists it and where it stands.
  await w.open("overview");
  await b.wait(`#overview-requests [data-request="${made[0].id}"]`, 10000);
  const listed = await b.text("#overview-requests");
  ok(/Button colours/.test(listed) && /Design system/.test(listed) && /asked by “Checkout page”/.test(listed),
    "the Overview lists requests between goals, with the goal asked and who asked", listed);
  await w.shot("requests-overview.png");

  // The request's task was started by Ask it; once it is finished, the answer shows in the asker's Details.
  await waitFor(async () => { const v = await view(to); return v.task.state === "idle" && v.events.some((e) => e.kind === "say" && /colours are blue/.test(e.data.text ?? "")); }, "the request's task to answer");
  const head = (await get(`/api/tasks/${to}/diff`)).head;
  await post(`/api/tasks/${to}/merge`, { head });
  await b.goto(`${w.url}#task-${asker}`);
  await b.wait(`#d-requests [data-request][data-status=done]`, 20000);
  await b.click("#d-requests .request-answer summary");
  const answer = await b.text("#d-requests .request-answer");
  ok(/the colours are blue/.test(answer) && /Answered/.test(await b.text("#d-requests [data-request]")),
    "once the request's task has ended, the Details say it was answered and show the answer", answer);
  await w.shot("requests-answered.png");

  // An agent proposes asking a goal: its card says which goal, and nothing is asked before Start.
  await turn(asker, 'wr propose_task {"title": "Spacing scale", "prompt": "say spacing", "goal": "Design system"}');
  await w.open("overview");
  await b.wait(".proposal .proposal-goal", 10000);
  const card = await b.text(".proposal");
  ok(/request to a goal/.test(card) && /Asks the goal “Design system”, and waits for its answer/.test(card) && (await get("/api/requests")).requests.length === 1,
    "a proposal that names a goal says so on its card, and asks nothing before Start", card);
} catch (e) { await w.done(e); }
await w.done();
