// A task's page as a person moves between tasks and works in one.
// Switching tasks quickly (issue 263): while the next task is still being read, nothing of the task left behind shows
// under the next one's name: not its title, its state, its details or what was typed in its reply box. And an answer
// that comes late for a task the person already left does not take the page back.
// Fewer trips to a terminal (issues 213, 241): the task's details show its work copy's folder with a Copy button;
// Review & finish says in one line each what Update and Finish do; Finish says when files edited by hand in the work
// copy are not part of it; and for a project with a remote, Push branch and Open draft PR show the exact commands
// first, run only when pressed, in the project folder with the person's own git and gh, and are written to the record.
// Previews in Review & finish (issue 251): a changed Markdown file is drawn (and HTML in it stays text), a CSV file is a
// table with its new rows marked, a picture is shown as it was and as it is; the diff is one press away.
//   node pages-task.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";

// A stand-in for gh, first on the PATH Workroom is started with: it writes what it was given and answers as gh does.
const tools = fs.mkdtempSync(path.join(os.tmpdir(), "pages-task-gh-"));
fs.writeFileSync(path.join(tools, "gh"), `#!/bin/sh\nprintf '%s\\n' "$PWD" "$@" > "${tools}/gh-args"\necho https://github.example.invalid/o/r/pull/7\n`, { mode: 0o755 });
process.env.PATH = `${tools}:${process.env.PATH}`;
process.on("exit", () => fs.rmSync(tools, { recursive: true, force: true }));

const w = await startWorkroom("pages-task");
const { b, ok, get, post } = w;
const pid = w.project.id;
const ED = "#followup [contenteditable]";

try {
  const make = async (title, prompt) => (await post("/api/tasks", { project_id: pid, title, prompt })).id;
  const a = await make("Alpha writes the first chapter", "say alpha");
  const slow = await make("Bravo sorts the notes", "say bravo");
  const c = await make("Charlie checks the figures", "say charlie");

  // Each page loaded from now on is answered late (1.5 s) when it reads the task named by window.__slow.
  await b.onLoad(`(() => {
    const f = window.fetch;
    window.fetch = async (u, o) => {
      const at = String(u instanceof Request ? u.url : u);
      // A slow program, played by time: its answer comes 1.5 s late.
      if (window.__slow && new RegExp("/api/tasks/" + window.__slow + "$").test(at.split("?")[0])) {
        await new Promise((r) => setTimeout(r, 1500));
        // A read the page gave up on (it went elsewhere) is back as well.
        try { return await f(u, o); } finally { window.__slowBack = true; }
      }
      return f(u, o);
    };
  })()`);
  // Loaded again: a new address that differs only after the # is the same page, which the script above is not put in.
  await b.goto(`${w.url}#task-${a}`);
  await b.reload();
  await b.wait(`#t-key[data-id="${a}"]`, 20000);
  await b.write(ED, "a draft only for Alpha");
  // What the task's frame shows, each frame, from now on.
  await b.evaluate(`(() => {
    window.__slow = ${slow};
    window.__seen = [];
    const look = () => {
      const q = (s) => document.querySelector(s);
      window.__seen.push({ at: performance.now(), hash: location.hash, key: q('#t-key')?.dataset.id ?? '', title: q('#t-title')?.innerText ?? '',
        state: q('#t-state')?.innerText ?? '', facts: q('#d-facts')?.innerText ?? '', box: q(${JSON.stringify(ED)})?.innerText ?? '',
        all: q('#task')?.innerText ?? '' });
      if (window.__seen.length < 600) requestAnimationFrame(look);
    };
    look();
  })()`);
  // Through the side column, as a person goes: Bravo, whose answer is slow.
  await b.click(`.tnav[data-task="${slow}"]`);
  await b.until(`document.querySelector('#t-key')?.dataset.id === '${slow}'`, "Bravo to show", 10000);
  const seen = await b.evaluate("window.__seen");
  const onB = seen.filter((s) => s.hash === `#task-${slow}`);
  const ofA = (s) => /Alpha/.test(s.all) || s.key === String(a) || /a draft only for Alpha/.test(s.box);
  // The page takes a frame or two to follow the address (the browser paints before React has drawn the next view):
  // Alpha may still be there for those, as a whole, never under Bravo's key, and never while Bravo's answer is awaited.
  const mixed = onB.filter((s) => s.key === String(slow) && ofA(s));
  const lingered = onB.filter((s) => ofA(s) && s.at - onB[0].at > 150);
  ok(onB.length > 10 && mixed.length === 0 && lingered.length === 0, "while Bravo is read, nothing of Alpha shows under it: no title, key, state, details or draft",
    JSON.stringify(mixed[0] ?? lingered[0] ?? { frames: onB.length }));
  const waited = onB.filter((s) => !s.title && s.key !== String(a));
  ok(waited.length > 0 && waited.every((s) => !s.state && !s.facts && !s.box), "until Bravo's answer comes, its place shows no task's head, details or reply box",
    JSON.stringify(waited[0] ?? null));
  const last = await b.evaluate(`[document.querySelector('#t-title')?.innerText, document.querySelector(${JSON.stringify(ED)})?.innerText ?? ''].join(' | ')`);
  ok(/^Bravo sorts the notes \| \s*$/.test(last), "then Bravo shows its own title and an empty reply box", last);

  // Back to Alpha and on to Bravo (slow), then at once to Charlie: Bravo's late answer does not take the page back.
  await b.click(`.tnav[data-task="${a}"]`);
  await b.wait(`#t-key[data-id="${a}"]`, 10000);
  await b.evaluate(`window.__slow = ${slow}; location.hash = 'task-${slow}'`);
  await b.click(`.tnav[data-task="${c}"]`);
  await b.wait(`#t-key[data-id="${c}"]`, 10000);
  await b.until("window.__slowBack", "the late answer", 10000);
  await b.settle();
  const now = await b.evaluate(`[location.hash, document.querySelector('#t-key')?.dataset.id, document.querySelector('#t-title')?.innerText].join(' | ')`);
  ok(now === `#task-${c} | ${c} | Charlie checks the figures`, "a late answer for a task left behind does not bring it back over the one now open", now);

  // A task that cannot be pushed (no branch yet, no remote) is answered as not offered, not refused: the page asks for
  // every task it shows, and a refusal would be an error in the browser.
  const not = await get(`/api/tasks/${a}/publish`);
  ok(not.offered === false && /no branch/.test(not.why), "a task with nothing to push is not offered Push, and says why", JSON.stringify(not));
  // A task with work, in a project whose origin is a repository of its own.
  const remote = `${w.base}/remote.git`;
  git(w.base, "init", "-q", "--bare", remote);
  git(w.repo, "remote", "add", "origin", remote);
  const t = await make("Draft the summary", "writenow summary.md The summary.");
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state === "idle" && v.task.head_sha ? v : null; }, "the task's first turn");
  const wt = (await get(`/api/tasks/${t}`)).task.worktree;
  await b.click(`.tnav[data-task="${t}"]`);
  await b.wait(`#t-key[data-id="${t}"]`, 10000);
  await b.wait("#d-worktree", 10000);
  ok(await b.text("#d-worktree") === wt && wt.length > 0, "the details show the task's work copy folder", `${await b.text("#d-worktree")} | ${wt}`);
  await b.evaluate("window.__copied = null; navigator.clipboard.writeText = async (t) => { window.__copied = t; }");
  await b.click("#d-facts [aria-label=\"Copy the work copy's folder\"]");
  ok(await b.evaluate("window.__copied") === wt, "its Copy button copies the folder's path", await b.evaluate("window.__copied"));

  // Edited by hand in the work copy after the turn: Finish says that file is not part of it.
  fs.writeFileSync(`${wt}/by-hand.md`, "edited outside\n");
  await b.click('#tabs [data-tab="changes"]');
  await b.wait("#fin-what", 10000);
  const what = await b.text("#fin-what");
  ok(/Update from main: brings what changed in main since this task started/.test(what) && /Finish: puts the task's work into main in your project folder/.test(what),
    "Review & finish says in one line each what Update and Finish do", what);
  await b.click("#fin-merge");
  await b.until("/not committed/.test(document.querySelector('[data-slot=alert-dialog-content]')?.innerText ?? '')", "the finish's confirm");
  ok(/1 file in its work copy is not committed and is not part of this/.test(await b.text("[data-slot=alert-dialog-content]")),
    "Finish says the file edited by hand is not part of it", await b.text("[data-slot=alert-dialog-content]"));
  await w.answer("Not yet");
  fs.rmSync(`${wt}/by-hand.md`);

  // Push branch: the command first, run only when pressed, recorded.
  await b.wait("#fin-push", 10000);
  const branch = (await get(`/api/tasks/${t}`)).task.branch;
  await b.click("#fin-push");
  await b.wait("#publish-commands", 5000);
  const shown = await b.text("#publish-commands");
  ok(shown === `git push origin ${branch}`, "Push branch shows the exact command before it runs", shown);
  ok(!git(remote, "branch", "--list").includes(branch), "nothing is pushed before the person presses Push");
  await w.answer("Push");
  await waitFor(async () => git(remote, "branch", "--list").includes(branch), "the branch on the remote", 30000);
  ok(true, "pressed, the branch is pushed to origin");
  await b.until(`[...document.querySelectorAll('#stream')].some((e) => /Pushed ${branch} to origin/.test(e.innerText))`, "the push's note", 20000).catch(() => {});
  ok(/Pushed .* to origin/.test(await b.text("#stream")) || /Pushed/.test(JSON.stringify((await get(`/api/tasks/${t}`)).events.filter((e) => e.kind === "note"))), "the conversation says it was pushed");
  const pushed = (await get(`/api/record?task=${t}`)).entries.filter((e) => e.action === "task.push");
  ok(pushed.length === 1 && pushed[0].actor === "person" && pushed[0].detail.result === "done" && pushed[0].detail.commands[0] === shown,
    "the record says the person pushed it, with the command that ran", JSON.stringify(pushed));

  // Open draft PR: the push and gh's command, word for word, then gh is run in the project folder.
  await b.click("#fin-draft-pr");
  await b.wait("#publish-commands", 5000);
  const lines = await b.text("#publish-commands");
  ok(lines.split("\n")[1] === `gh pr create --draft --base main --head ${branch} --title 'Draft the summary' --body 'Opened from Workroom task T${t}, as a draft. Read the change, then mark it ready for review.'`,
    "Open draft PR shows gh's command word for word", lines);
  await w.answer("Push and open");
  const args = await waitFor(async () => fs.existsSync(`${tools}/gh-args`) && fs.readFileSync(`${tools}/gh-args`, "utf8"), "gh to be run", 30000);
  ok(args.split("\n")[0] === w.repo && args.includes("--draft") && args.includes(branch), "gh ran in the project folder with the words shown", args);
  const opened = await waitFor(async () => (await get(`/api/record?task=${t}`)).entries.find((e) => e.action === "task.draft_pr"), "the record's entry");
  ok(opened.detail.pr === "https://github.example.invalid/o/r/pull/7" && opened.actor === "person", "the record keeps the pull request's address", JSON.stringify(opened.detail));

  // A command the page did not show is refused.
  const refused = await post(`/api/tasks/${t}/publish`, { action: "push", shown: ["git push origin main"] }).then(() => "ran", (e) => e.message);
  ok(/409/.test(refused) && /not the ones you were shown/.test(refused), "the server runs only what the page showed", refused);
  await w.shot("review-push-and-pr.png");

  // Previews: a picture the project has, changed, and a Markdown and a CSV file added, by hand in the work copy and
  // committed at the end of the next turn.
  // A picture of one pixel of a colour: a PNG made here, chunk by chunk.
  const chunk = (type, data) => { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const crc = Buffer.alloc(4); crc.writeUInt32BE(zlib.crc32(td)); return Buffer.concat([len, td, crc]); };
  const png = (r, g, bl) => Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", Buffer.from("0000000100000001080200000000", "hex").subarray(0, 13)),
    chunk("IDAT", zlib.deflateSync(Buffer.from([0, r, g, bl]))), chunk("IEND", Buffer.alloc(0))]);
  fs.writeFileSync(`${w.repo}/cover.png`, png(255, 0, 0));
  fs.writeFileSync(`${w.repo}/list.csv`, "name,kind\nfern,plant\n");
  git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "cover and list");
  const p = await make("Write the field notes", "say starting");
  await post(`/api/tasks/${p}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${p}`); return v.task.state === "idle" && v.task.worktree ? v : null; }, "the notes task's first turn");
  const pwt = (await get(`/api/tasks/${p}`)).task.worktree;
  fs.writeFileSync(`${pwt}/notes.md`, "# Field notes\n\nThe **fern** grew. <b>not bold</b>\n");
  fs.writeFileSync(`${pwt}/list.csv`, "name,kind\nfern,plant\n\"moss, green\",plant\n");
  fs.writeFileSync(`${pwt}/cover.png`, png(0, 0, 255));
  await post(`/api/tasks/${p}/prompt`, { text: "say done" });
  await waitFor(async () => { const v = await get(`/api/tasks/${p}`); return v.task.state === "idle" && v.turns.length === 2 ? v : null; }, "the turn that commits them");
  await b.click(`.tnav[data-task="${p}"]`);
  await b.wait(`#t-key[data-id="${p}"]`, 10000);
  await b.click('#tabs [data-tab="changes"]');
  await b.click('#rv-files [data-file="notes.md"]');
  await b.wait('#preview[data-preview="markdown"] h1', 10000);
  ok(await b.text("#preview h1") === "Field notes" && await b.text("#preview strong") === "fern" && /<b>not bold<\/b>/.test(await b.text("#preview")) && !(await b.evaluate("!!document.querySelector('#preview b')")),
    "a Markdown file is drawn, and HTML in it is shown as text", await b.text("#preview"));
  await b.click('.rv-view [data-view="diff"]');
  await b.wait("#diff .add", 5000);
  ok(/\+# Field notes/.test(await b.text("#diff")), "the diff is one press away", await b.text("#diff"));
  await b.click('.rv-view [data-view="preview"]');
  await b.click('#rv-files [data-file="list.csv"]');
  await b.wait('#preview[data-preview="table"] table', 10000);
  const rows = await b.evaluate("[...document.querySelectorAll('#preview tbody tr')].map((r) => [r.className, ...[...r.cells].map((c) => c.innerText)].join('|'))");
  ok(await b.text("#preview thead") === "name\tkind" && JSON.stringify(rows) === JSON.stringify(["|fern|plant", "add|moss, green|plant"]),
    "a CSV file is a table, a quoted comma kept in its cell, and the new row marked", `${await b.text("#preview thead")} ${JSON.stringify(rows)}`);
  await b.click('#rv-files [data-file="cover.png"]');
  await b.wait('#preview[data-preview="image"] img', 10000);
  const pics = await b.evaluate("[...document.querySelectorAll('#preview figure')].map((f) => f.innerText.trim() + ':' + (f.querySelector('img').naturalWidth))");
  ok(JSON.stringify(pics) === JSON.stringify(["before:1", "after:1"]), "a picture is shown as it was and as it is", JSON.stringify(pics));
  await w.shot("review-previews.png");
} catch (e) { await w.done(e); }
await w.done();
