// After Finish: a project's own command that Workroom runs in the project folder once a task's work is finished, as a
// person sets it up and uses it: written in the project's settings, named in Finish's confirm before anything is
// merged, run with the merge's commit, and said in the task's conversation when it ends.
//   node pages-after-finish.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-after-finish");
const { b, ok, get, post } = w;
const pid = w.project.id;
const COMMAND = 'echo "$WORKROOM_MERGE_COMMIT $WORKROOM_BASE $WORKROOM_TASK" > after.txt && echo built and restarted';

try {
  await w.open("tasks");
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-command", 10000);
  ok(/outside the sandbox/.test(await b.text("#ps-after")) && await b.evaluate("document.querySelector('#ps-after-save').disabled"),
    "a project's settings have After Finish, empty, saying where it runs", await b.text("#ps-after"));
  await b.type("#ps-after-command", COMMAND);
  await b.click("#ps-after-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.after_finish === COMMAND, "the command to be saved", 10000);
  const set = (await get("/api/record?limit=50")).entries.filter((e) => e.action === "project.after_finish");
  ok(set.length === 1 && set[0].actor === "person" && set[0].detail.command === COMMAND, "the command is kept on the project, and the record says who set it", JSON.stringify(set));
  await w.shot("after-finish-setting.png");

  // A task whose work is ready, finished from its page.
  const id = (await post("/api/tasks", { project_id: pid, title: "Ready to ship", prompt: "writenow shipped.txt yes" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id}`)).task.state === "idle", "the task's turn to end");
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.until("!document.querySelector('#act-merge').hidden", "Finish to be offered");
  await b.click("#act-merge");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/Then Workroom runs this project's command for after Finish in the project folder, outside the sandbox/.test(asked) && asked.includes("after.txt"),
    "Finish's confirm names the command it runs after the merge, before anything is merged", asked);
  await w.shot("after-finish-confirm.png");
  await w.answer("Add to main");
  await b.until("document.querySelector('#t-state').textContent === 'finished'", "the finish");
  await b.until("/ended well/.test(document.querySelector('#stream')?.textContent ?? '')", "the conversation to say the command ended");
  const said = await b.text("#stream");
  ok(/Now running the project's command for after Finish/.test(said) && /ended well \(0\)/.test(said) && /built and restarted/.test(said),
    "the conversation says the command started, that it ended well, and what it printed last", said.slice(-600));
  const merged = git(w.repo, "rev-parse", "main").trim();
  ok(fs.readFileSync(`${w.repo}/after.txt`, "utf8").trim() === `${merged} main ${id}`,
    "it ran in the project folder, after the merge, told the merge commit, the base and the task", fs.readFileSync(`${w.repo}/after.txt`, "utf8"));
  const rec = (await get(`/api/record?task=${id}`)).entries.filter((e) => e.action.startsWith("task.after_finish"));
  ok(rec.map((e) => e.action).join(",") === "task.after_finish_start,task.after_finish" && rec[1].detail.result === "done" && rec[1].detail.exit_code === 0,
    "the record has its start and its end, with how it ended", JSON.stringify(rec));
  await w.shot("after-finish-done.png");

  // One that fails says so with a button to run it again; once the person fixed the command, the button runs it on the
  // same merge, and is offered no more.
  await post(`/api/projects/${pid}/after-finish`, { command: "echo push refused >&2; exit 1" });
  const id2 = (await post("/api/tasks", { project_id: pid, title: "Ship again", prompt: "writenow again.txt yes" })).id;
  await post(`/api/tasks/${id2}/start`);
  await waitFor(async () => (await get(`/api/tasks/${id2}`)).task.state === "idle", "the second task's turn to end");
  await post(`/api/tasks/${id2}/merge`, { head: (await get(`/api/tasks/${id2}/diff`)).head });
  await b.goto(`${w.url}#task-${id2}`);
  await b.wait(`#t-key[data-id="${id2}"]`, 20000);
  await b.wait("#stream .after-again .after-finish-again", 20000);
  ok(/ended with 1/.test(await b.text("#stream .after-again")) && /push refused/.test(await b.text("#stream .after-again")),
    "a command that failed says so, what it printed, and offers to run it again", await b.text("#stream .after-again"));
  await w.shot("after-finish-failed.png");
  await post(`/api/projects/${pid}/after-finish`, { command: 'echo "$WORKROOM_MERGE_COMMIT" > again.txt && echo fixed' });
  await b.click("#stream .after-finish-again");
  await b.until("/ended well/.test(document.querySelector('#stream')?.textContent ?? '')", "the run again to end well", 20000);
  const merged2 = git(w.repo, "rev-parse", "main").trim();
  ok(fs.readFileSync(`${w.repo}/again.txt`, "utf8").trim() === merged2 && /after Finish again, on the merge/.test(await b.text("#stream"))
    && !(await b.evaluate("!!document.querySelector('#stream .after-finish-again')")),
    "Run it again runs the fixed command on the same merge, says so, and is offered no more", await b.text("#stream"));

  // Emptied, nothing runs and the confirm says nothing of it.
  await b.goto(`${w.url}#tasks`);
  await b.click(`#project-table tr[data-project="${pid}"] .project-settings-open`);
  await b.wait("#ps-after-command", 10000);
  await b.type("#ps-after-command", "");
  await b.click("#ps-after-save");
  await waitFor(async () => (await get("/api/state")).projects.find((p) => p.id === pid)?.after_finish === "", "the command to be taken away", 10000);
  ok(true, "the command can be taken away");
} catch (e) { await w.done(e); }
await w.done();
