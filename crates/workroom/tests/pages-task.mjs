// A task's page as a person moves between tasks and works in one.
// Switching tasks quickly (issue 263): while the next task is still being read, nothing of the task left behind shows
// under the next one's name: not its title, its state, its details or what was typed in its reply box. And an answer
// that comes late for a task the person already left does not take the page back.
//   node pages-task.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-task");
const { b, ok, post } = w;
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
      if (window.__slow && new RegExp("/api/tasks/" + window.__slow + "$").test(at.split("?")[0])) await new Promise((r) => setTimeout(r, 1500));
      return f(u, o);
    };
  })()`);
  await b.goto(`${w.url}#task-${a}`);
  await b.wait(`#t-key[data-id="${a}"]`, 20000);
  await b.write(ED, "a draft only for Alpha");
  // What the task's frame shows, each frame, from now on.
  await b.evaluate(`(() => {
    window.__slow = ${slow};
    window.__seen = [];
    const look = () => {
      const q = (s) => document.querySelector(s);
      window.__seen.push({ hash: location.hash, key: q('#t-key')?.dataset.id ?? '', title: q('#t-title')?.innerText ?? '',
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
  const stale = onB.filter((s) => /Alpha/.test(s.all) || s.key === String(a) || /a draft only for Alpha/.test(s.box));
  ok(onB.length > 10 && stale.length === 0, "while Bravo is read, nothing of Alpha shows under it: no title, key, state, details or draft",
    JSON.stringify(stale[0] ?? { frames: onB.length }));
  const waited = onB.filter((s) => !s.title);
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
  await new Promise((r) => setTimeout(r, 2000));
  const now = await b.evaluate(`[location.hash, document.querySelector('#t-key')?.dataset.id, document.querySelector('#t-title')?.innerText].join(' | ')`);
  ok(now === `#task-${c} | ${c} | Charlie checks the figures`, "a late answer for a task left behind does not bring it back over the one now open", now);
} catch (e) { await w.done(e); }
await w.done();
