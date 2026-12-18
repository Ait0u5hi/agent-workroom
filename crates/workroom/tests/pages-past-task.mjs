// @ a past task in the reply box: typing @ lists, above the files of the work copy, Recent tasks: the person's five
// newest other tasks of every project, each with its project and where it stands, never the task itself; so a work
// copy with many files never hides them. Words after
// the @ find a task by its title; picking it leaves no @ in the words and puts the task's summary on the message as an
// attachment; sent, the agent is given it, and the record says the person referred to that task.
//   node pages-past-task.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-past-task");
const { b, ok, get, post } = w;
// The reply box's words: a field the browser edits itself, inside the box's #followup.
const ED = "#followup [contenteditable]";
const MENU = "#cm-menu[data-menu=at]";
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");
async function started(project, title, prompt) {
  const id = (await post("/api/tasks", { project_id: project, title, prompt })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", `${title} to answer`);
  return id;
}

try {
  // A work copy with many files, as a real repository has: they must not push the tasks out of sight.
  for (let i = 0; i < 60; i++) fs.writeFileSync(`${w.repo}/note-${String(i).padStart(2, "0")}.md`, `note ${i}\n`);
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "many notes");
  // A second project, the one the found answer is in.
  const other = `${w.base}/research`; fs.mkdirSync(other);
  git(other, "init", "-q", "-b", "main"); fs.writeFileSync(`${other}/README.md`, "# research\n");
  git(other, "add", "-A"); git(other, "commit", "-q", "-m", "first");
  const research = await post("/api/projects", { path: other, start_tracking: false });
  const found = await started(research.id, "Find where the answer is kept", "say looking into it");
  const older = await started(w.project.id, "An older task of this project", "say hello");
  const here = await started(w.project.id, "Use the answer", "say ready");

  await b.goto(`${w.url}#task-${here}`);
  await b.wait(`#t-key[data-id="${here}"]`, 20000);
  await b.write(ED, "@");
  await b.wait(`${MENU} [data-task="${found}"]`, 5000);
  const listed = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${MENU} [data-task]`)})].map((e) => Number(e.dataset.task))`);
  const menu = await b.text(MENU);
  ok(/Recent tasks/.test(menu) && JSON.stringify(listed) === JSON.stringify([older, found]),
    "@ lists the other tasks under Recent tasks, newest first, of every project, and not the task itself", `${JSON.stringify(listed)} ${menu}`);
  const order = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${MENU} [data-task], ${MENU} [data-path]`)})].map((e) => e.dataset.task ? "task" : "file").join(",")`);
  ok(/^Recent tasks/.test(menu) && menu.indexOf("Recent tasks") < menu.indexOf("Files in the work copy") && /^task,task,file/.test(order) && /file$/.test(order),
    "the tasks come first, above the work copy's many files, under Recent tasks", `${order.slice(0, 60)} | ${menu.slice(0, 200)}`);
  await w.shot("reply-box-at-tasks.png");
  const row = await b.text(`${MENU} [data-task="${found}"]`);
  ok(/Find where the answer is kept/.test(row) && /research/.test(row) && /ready for you/.test(row),
    "a task in the list shows its title, its project and where it stands", row);

  // Words after the @ find a task by its title.
  await b.write(ED, "say using it @answer");
  await b.until(`(() => { const l = [...document.querySelectorAll(${JSON.stringify(`${MENU} [data-task]`)})].map((e) => e.dataset.task); return l.length === 1 && l[0] === "${found}"; })()`, "the list to hold the one task whose title holds the words");
  ok(true, "words after @ find a task by its title");
  await b.click(`${MENU} [data-task="${found}"]`);
  await b.wait(`#cm-chips .cm-chip[data-task="${found}"]`, 10000);
  const chip = await b.text(`#cm-chips .cm-chip[data-task="${found}"]`);
  const words = await b.text(ED);
  ok(chip.includes(`task-${found}-find-where-the-answer-is-kept.md`) && !(await b.evaluate("!!document.querySelector('#followup .cm-dir')")) && !/@/.test(words)
    && /say using it/.test(words), "picked, the task's summary is on the message as an attachment, and no @ is left in the words", `${chip} | ${words}`);
  await w.shot("reply-box-past-task.png");

  await b.click("#followup-send");
  const v = await waitFor(async () => { const v = await get(`/api/tasks/${here}`); return v.task.state === "idle" && v.turns.length === 2 ? v : null; }, "the turn with the summary");
  const prompt = v.events.filter((e) => e.kind === "prompt").at(-1).data;
  ok(says(v).includes("looking into it") && says(v).includes("using it") && prompt.attachments?.[0]?.name === `task-${found}-find-where-the-answer-is-kept.md`,
    "sent, the agent is given the summary of the task of the other project with the message", JSON.stringify({ said: says(v), attachments: prompt.attachments }));
  const record = (await get(`/api/record?task=${here}`)).entries.filter((e) => e.action === "task.referred");
  ok(record.length === 1 && record[0].actor === "person" && record[0].detail.from_task === found, "the record says the person referred to that task", JSON.stringify(record));
  await b.until("!document.querySelector('#cm-chips .cm-chip')", "the attachment to leave the box with the message");
  ok(true, "the box is empty again once the message has gone");
} catch (e) { await w.done(e); }
await w.done();
