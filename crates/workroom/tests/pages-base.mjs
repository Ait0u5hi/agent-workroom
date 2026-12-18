// The project's base behind its remote branch, as a person meets it: a task's conversation says main is behind
// origin's main, with an Update main button; pressed, the project's main moves forward to origin's (a fast-forward,
// files and all), the task is updated from it, the conversation says so, and the button goes. Checked in git and the API.
//   node pages-base.mjs WORKROOM [PICTURE-FOLDER]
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
} catch (e) { await w.done(e); }
await w.done();
