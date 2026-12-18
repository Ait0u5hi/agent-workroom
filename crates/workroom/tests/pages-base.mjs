// The project's base behind its remote branch, as a person meets it: a task's conversation says main is behind
// origin's main, with an Update main button; pressed, the project's main moves forward to origin's (a fast-forward,
// files and all), the task is updated from it, the conversation says so, and the button goes. Checked in git and the API.
//   node pages-base.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import { git, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-base");
const { b, ok, get, post } = w;
const pid = w.project.id;

try {
  // origin: a bare repository the project follows; a second clone of it pushes two more commits.
  const origin = `${w.base}/origin.git`;
  git(w.base, "init", "-q", "--bare", "-b", "main", origin);
  git(w.repo, "remote", "add", "origin", origin);
  git(w.repo, "push", "-q", "-u", "origin", "main");
  const seed = `${w.base}/seed`;
  git(w.base, "clone", "-q", origin, seed);
  for (const n of [1, 2]) {
    fs.writeFileSync(`${seed}/from-origin-${n}.txt`, `${n}\n`);
    git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", `more ${n}`);
  }
  git(seed, "push", "-q", "origin", "main");
  const tip = git(origin, "rev-parse", "main").trim();
  const before = git(w.repo, "rev-parse", "main").trim();

  const t = (await post("/api/tasks", { project_id: pid, title: "Behind", prompt: "say hello" })).id;
  await post(`/api/tasks/${t}/start`);
  await b.goto(`${w.url}#task-${t}`);
  await b.wait(".behind .base-update", 30000);
  ok(/main is 2 changes behind origin's main/.test(await b.text(".behind")) && await b.text(".behind .base-update") === "Update main",
    "the conversation says main is behind origin's main, with an Update main button", await b.text(".behind"));
  ok(git(w.repo, "rev-parse", "main").trim() === before, "nothing moved before the person pressed it");
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state === "idle", "the task's first turn to end");
  await w.shot("base-behind.png");

  await b.click(".behind .base-update");
  await waitFor(async () => (await get(`/api/tasks/${t}`)).events.some((e) => e.kind === "note" && e.data?.base_updated), "the note that main was brought up to date");
  ok(git(w.repo, "rev-parse", "main").trim() === tip && fs.existsSync(`${w.repo}/from-origin-2.txt`) && git(w.repo, "status", "--porcelain").trim() === "",
    "pressed, the project's main is origin's, with its files, and nothing is left changed", git(w.repo, "status", "--porcelain"));
  const v = await get(`/api/tasks/${t}`);
  ok(v.task.base_sha === tip, "the task was updated from the newest main", `${v.task.base_sha} ${tip}`);
  await b.until("!document.querySelector('.behind .base-update')", "the button to go once the base is up to date", 10000);
  ok(/Brought the project's main up to date with origin's main: 2 changes/.test(await b.text("#stream")) && /The task was updated from main too/.test(await b.text("#stream")),
    "the conversation says what was done, and the button is gone", await b.text("#stream"));
  await w.shot("base-updated.png");

  // A task whose turn runs is brought up to date in place, without a stop or a new task: Update from main is offered
  // while it works, waits for the turn to end, and is made then. The conversation says each.
  const r = (await post("/api/tasks", { project_id: pid, title: "Busy", prompt: "sleep 6\nsay first done" })).id;
  await post(`/api/tasks/${r}/start`);
  await b.goto(`${w.url}#task-${r}`);
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main after this turn' && !document.querySelector('#act-update').hidden",
    "Update from main to be offered while the turn runs", 20000);
  fs.writeFileSync(`${w.repo}/came-later.txt`, "later\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "came later");
  const later = git(w.repo, "rev-parse", "main").trim();
  ok((await get(`/api/tasks/${r}`)).task.state === "working", "the turn still runs when the person presses it");
  await w.shot("update-while-working.png");
  await b.click("#act-update");
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main waits for this turn'", "the button to say the update waits", 10000);
  ok(/Update from main waits for this turn to end/.test(await b.text("#stream")), "the conversation says the update waits for the turn to end", await b.text("#stream"));
  await waitFor(async () => { const x = await get(`/api/tasks/${r}`); return x.task.state === "idle" && x.task.base_sha === later; }, "the update to be made when the turn ends", 60000);
  await b.until("/Merged main into the task's branch/.test(document.querySelector('#stream').innerText)", "the conversation to say the update was made", 10000);
  await b.until("document.querySelector('#act-update')?.textContent === 'Update from main'", "Update to be offered as before", 10000).catch(() => {});
  ok(fs.existsSync(`${(await get(`/api/tasks/${r}`)).task.worktree}/came-later.txt`) && await b.text("#act-update") === "Update from main",
    "when the turn ended, the task's work copy got the newer main, and Update is offered as before", await b.text("#act-update"));

  // A note written before notes carried what their button needs (a task from an older Workroom) gets the button too.
  const stale = "This project's main is 3 changes behind origin's main (fetched just now). The work starts from the older copy; update the project's main to start from the newest.";
  await w.restart((home) => execFileSync("python3", ["-c",
    "import sqlite3,sys,json; c=sqlite3.connect(sys.argv[1]); ts=c.execute('SELECT MAX(ts) FROM events').fetchone()[0]; "
    + "c.execute(\"INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?, ?, 0, 'note', ?)\", (ts, int(sys.argv[2]), json.dumps({'text': sys.argv[3], 'warn': True}))); c.commit()",
    `${home}/workroom.db`, String(r), stale]));
  // origin moves on from the project's main (pushed there first), by one commit the project has not fetched.
  git(w.repo, "push", "-q", "origin", "main");
  git(seed, "pull", "-q", "--ff-only", "origin", "main");
  fs.writeFileSync(`${seed}/from-origin-3.txt`, "3\n");
  git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", "more 3"); git(seed, "push", "-q", "origin", "main");
  const tip3 = git(origin, "rev-parse", "main").trim();
  await b.reload();
  await b.until("[...document.querySelectorAll('.behind')].some((n) => /3 changes behind/.test(n.innerText) && n.querySelector('.base-update'))",
    "the older note to have its button", 20000);
  ok(await b.evaluate("[...document.querySelectorAll('.behind')].find((n) => /3 changes behind/.test(n.innerText)).querySelector('.base-update').textContent") === "Update main",
    "a note from an older Workroom, without the button's data, shows Update main too");
  await b.evaluate("[...document.querySelectorAll('.behind')].find((n) => /3 changes behind/.test(n.innerText)).querySelector('.base-update').click()");
  await waitFor(async () => (await get(`/api/tasks/${r}`)).task.base_sha === tip3, "the older note's button to update main and the task", 30000);
  ok(git(w.repo, "rev-parse", "main").trim() === tip3 && fs.existsSync(`${(await get(`/api/tasks/${r}`)).task.worktree}/from-origin-3.txt`),
    "pressed, it brings the project's main up to date with origin's, and the task from it", git(w.repo, "log", "--oneline", "-3"));
} catch (e) { await w.done(e); }
await w.done();
