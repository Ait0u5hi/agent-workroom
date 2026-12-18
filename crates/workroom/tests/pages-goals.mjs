// The Goals page, the Goal menu of New task and the Overview's goals: a goal made, a task put in it from its card and
// one from New task, the counts each place shows, the goal paused, and removed, each checked against what the API then
// holds; then the page at a phone's width.
//   node pages-goals.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-goals");
const { b, ok, get, answer, fits, pick } = w;
const GOAL = "launch-the-shop";
const goalOf = async () => (await get("/api/orgs/default/goals")).goals.find((g) => g.id === GOAL);
const tasksIn = async () => (await get("/api/state")).tasks.filter((t) => t.goal === GOAL);

try {
  // The side column links the page; with no goal yet it says what one is for.
  await w.open("overview");
  ok(!(await b.evaluate("!!document.querySelector('#overview-goals')")), "the Overview shows no goals list before a goal is made");
  await b.click("[data-view=goals]");
  await b.until("location.hash === '#goals' && !document.querySelector('#view-goals').hidden", "the Goals page");
  await b.until("/No goals in Default yet/.test(document.querySelector('#view-goals').innerText)", "the empty state");
  ok(/across its projects/.test(await b.text("#view-goals")), "Goals is in the side column, and its page says what a goal is for", await b.text("#view-goals"));

  // New goal, from its dialog.
  await b.click("#goal-new"); await b.wait("#goal-form", 5000);
  await b.click("#goal-save");
  ok(/Give it a name first/.test(await b.text("#goal-form")), "saving with no name says what is missing", await b.text("#goal-form"));
  await b.type("#goal-name", "Launch the shop"); await b.type("#goal-about", "The shop is live with payments");
  await b.type("#goal-notes", "Prices are in euros.");
  await b.click("#goal-save");
  await b.wait(`[data-goal=${GOAL}]`, 10000);
  const made = await goalOf();
  ok(made?.ok && made.name === "Launch the shop" && made.about === "The shop is live with payments" && made.status === "active" && made.notes === "Prices are in euros.",
    "the new goal is in GET /api/orgs/default/goals, active, with its line and notes", JSON.stringify(made));
  ok(/Active/.test(await b.text(`[data-goal=${GOAL}] .goal-status`)) && /0\s*open/.test(await b.text(`[data-goal=${GOAL}] .goal-figures`)),
    "its card says it is active and has no task yet", await b.text(`[data-goal=${GOAL}]`));

  // New task in it, from its card: the form opens with the goal chosen, and the task made is in it.
  await b.click(`[data-goal=${GOAL}] .goal-task`); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.until(`document.querySelector('#task-goal')?.dataset.value === '${GOAL}'`, "the form to take the goal");
  ok(true, "New task in it opens New task with the goal chosen");
  await b.type("#task-title", "Pages"); await b.type("#task-prompt", "say hello");
  await b.click("#task-create");
  await b.until("/^#task-\\d+$/.test(location.hash)", "the new task's page");
  let mine = await tasksIn();
  ok(mine.length === 1 && mine[0].title === "Pages" && mine[0].goal_name === "Launch the shop" && mine[0].goal_notes === "Prices are in euros.",
    "the task made is in the goal, with its name and notes as they are now", JSON.stringify(mine.map((t) => [t.title, t.goal, t.goal_name])));

  // New task from the side column: the Goal menu lists the active goal, none chosen at first.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.wait("#task-goal button", 10000);
  ok(await b.evaluate("document.querySelector('#task-goal').dataset.value === ''"), "New task's Goal menu starts on no goal");
  await pick("#task-goal", "Launch the shop");
  await b.type("#task-title", "Payments"); await b.type("#task-prompt", "say hello");
  await b.click("#task-create");
  await b.until(`fetch('/api/state').then((r) => r.json()).then((s) => s.tasks.some((t) => t.title === 'Payments' && t.goal === '${GOAL}'))`, "the second task in the goal");
  ok(true, "a goal picked in New task's Goal menu is the task's goal");

  // The Overview lists the goal with its tasks counted; its row opens the Goals page.
  await w.open("overview");
  await b.wait(`#overview-goals [data-goal=${GOAL}]`, 10000);
  await b.until(`/2 open/.test(document.querySelector('#overview-goals [data-goal=${GOAL}]').innerText)`, "the goal's two tasks", 20000).catch(() => {});
  const row = await b.text(`#overview-goals [data-goal=${GOAL}]`);
  ok(/Launch the shop/.test(row) && /2 open/.test(row) && /1 project/.test(row), "the Overview lists the goal with its open tasks and projects", row);
  await w.shot("goals-overview.png");
  await b.click(`#overview-goals [data-goal=${GOAL}]`);
  await b.until("location.hash.startsWith('#goals') && !document.querySelector('#view-goals').hidden", "the Goals page from the Overview");
  await b.wait(`[data-goal=${GOAL}] .goal-tasks`, 10000);
  const listed = await b.evaluate(`[...document.querySelectorAll('[data-goal=${GOAL}] .goal-tasks [data-task]')].map((e) => e.innerText.split('\\n')[0])`);
  ok(listed.length === 2 && listed.includes("Pages") && listed.includes("Payments"), "the goal's card lists its open tasks", JSON.stringify(listed));
  await w.shot("goals-page.png");

  // Paused: the card says so and offers no new task; New task has no Goal menu (no active goal); the Overview hides it.
  await b.click(`[data-goal=${GOAL}] .goal-edit`); await b.wait("#goal-form", 5000);
  await pick("#goal-status", "Paused");
  await b.click("#goal-save");
  await b.until(`fetch('/api/orgs/default/goals').then((r) => r.json()).then((v) => v.goals.find((g) => g.id === '${GOAL}')?.status === 'paused')`, "the goal to be paused");
  await b.until(`/Paused/.test(document.querySelector('[data-goal=${GOAL}] .goal-status')?.innerText ?? '')`, "the card to say paused");
  ok(!(await b.evaluate(`!!document.querySelector('[data-goal=${GOAL}] .goal-task')`)), "a paused goal's card says Paused and offers no new task");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 5000); await b.settle();
  ok(!(await b.evaluate("!!document.querySelector('#task-goal')")), "New task has no Goal menu while no goal is active");
  await b.click("#task-cancel"); await b.until("document.querySelector('#task-dialog').hidden", "the form to close");
  await w.open("overview");
  ok(!(await b.evaluate("!!document.querySelector('#overview-goals')")), "the Overview lists active goals only");

  // At a phone's width.
  await b.viewport(390, 844);
  await w.open("goals"); await b.wait(`[data-goal=${GOAL}]`, 10000);
  ok(await fits(), "the Goals page fits a phone's width", await b.evaluate("`${document.scrollingElement.scrollWidth} > ${innerWidth}`"));
  await w.shot("goals-phone.png");
  await b.viewport();

  // Remove, asked first: Keep it keeps it; Remove it deletes the file, and its tasks keep the goal's name.
  await w.open("goals"); await b.wait(`[data-goal=${GOAL}] .goal-remove`, 10000);
  await b.click(`[data-goal=${GOAL}] .goal-remove`); await answer("Keep it");
  ok(!!(await goalOf()), "Keep it keeps the goal");
  await b.click(`[data-goal=${GOAL}] .goal-remove`); await answer("Remove it");
  await b.gone(`[data-goal=${GOAL}]`, 10000);
  mine = await tasksIn();
  ok(!(await goalOf()) && mine.length === 2 && mine.every((t) => t.goal_name === "Launch the shop"), "Remove it deletes the goal; its tasks keep its name", JSON.stringify(mine.map((t) => t.goal_name)));
} catch (e) { await w.done(e); }
await w.done();
