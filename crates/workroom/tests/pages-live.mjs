// The live stream on the page: events are numbered one after another, so one that skips a number means an event did
// not come, and the page reads again what it shows. Here the browser loses one of the agent's messages on its way
// (as a page did when the server sent two events out of order); the task's page shows it all the same, while the turn
// still runs, with no reload.
//   node pages-live.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-live");
const { b, ok, get, post } = w;
const pid = w.project.id;

try {
  // Each page loaded from now on loses the one message that says `window.__lose`, once.
  await b.onLoad(`(() => {
    const ES = window.EventSource;
    window.__lost = 0;
    window.EventSource = class extends ES {
      set onmessage(f) {
        super.onmessage = (m) => {
          try { const e = JSON.parse(m.data); if (window.__lose && e.kind === "say" && e.data?.text === window.__lose) { window.__lose = ""; window.__lost++; return; } } catch { /* not ours */ }
          f(m);
        };
      }
      get onmessage() { return super.onmessage; }
    };
  })()`);
  // A first turn, so the page knows the task's session: a later event of it reads nothing again by itself.
  const t = (await post("/api/tasks", { project_id: pid, title: "Talks, then waits", prompt: "say Ready." })).id;
  await post(`/api/tasks/${t}/start`);
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state !== "working" && v.turns?.length === 1; }, "the first turn");
  await b.evaluate(`location.hash = "task-${t}"`);
  await b.reload();
  await b.wait("#stream", 20000);
  ok(await b.evaluate("window.__lost === 0"), "the page was loaded with the lossy stream");
  await b.evaluate(`window.__lose = "The first words."`);
  // The turn's start reads the task again (its state, its notes); the messages come two seconds later.
  await post(`/api/tasks/${t}/prompt`, { text: "sleep 2\nsay The first words.\nsay The second words.\nsleep 25" });
  const said = `[...document.querySelectorAll("#stream [data-kind=say]")].map((e) => e.innerText).join("\\n")`;
  await b.until(`/The second words/.test(${said})`, "the second message, live", 20000);
  ok(await b.evaluate("window.__lost") === 1, "the browser lost the first message on its way");
  await b.until(`/The first words/.test(${said})`, "the lost message", 8000).catch(() => {});
  const shown = await b.evaluate(said);
  ok(/The first words/.test(shown) && /The second words/.test(shown), "the page shows the lost message too, read again after the skipped number", shown);
  ok((await get(`/api/tasks/${t}`)).task.state === "working", "while the turn still runs, before anything else would read the task again");
  await post(`/api/tasks/${t}/stop`).catch(() => {});
  await waitFor(async () => (await get(`/api/tasks/${t}`)).task.state !== "working", "the turn to stop");

  // A turn cut by a Stop after it wrote a file: the item is not "ready for you". Its head, its note and the Overview's
  // Needs you card say it was stopped and that a follow-up goes on, not the last thing it did; Finish is still there,
  // but not as the main button, and says the last turn did not finish.
  const cutId = (await post("/api/tasks", { project_id: pid, title: "Cut short", prompt: "writenow half.txt half\nsleep 120" })).id;
  await post(`/api/tasks/${cutId}/start`);
  await waitFor(async () => (await get(`/api/tasks/${cutId}`)).events.some((e) => e.kind === "tool_result"), "the file to be written");
  await post(`/api/tasks/${cutId}/stop`);
  await waitFor(async () => { const v = await get(`/api/tasks/${cutId}`); return v.task.state === "idle" && v.turns.at(-1)?.state === "stopped"; }, "the stop");
  await b.evaluate(`location.hash = "task-${cutId}"`);
  await b.until(`document.querySelector('#t-key')?.dataset.id === '${cutId}' && /stopped/.test(document.querySelector('#t-state')?.textContent ?? '') && !document.querySelector('#act-merge')?.hidden`, "the stopped task's page", 20000).catch(() => {});
  const head = await b.evaluate(`[document.querySelector('#t-state')?.textContent, document.querySelector('#t-note')?.textContent].join(' | ')`);
  ok(/^stopped \| Stopped by you: send a follow-up to go on\.$/.test(head), "a stopped turn's item says it was stopped and that a follow-up goes on, not that it is ready", head);
  const merge = await b.evaluate(`(() => { const m = document.querySelector('#act-merge'); return { shown: !!m && !m.hidden, primary: !!m?.classList.contains('primary'), title: m?.title ?? '' }; })()`);
  ok(merge.shown && !merge.primary && /last turn did not finish/.test(merge.title), "Finish is offered, not as the main button, and says the last turn did not finish", JSON.stringify(merge));
  await b.click("[data-tab=changes]");
  await b.until(`!!document.querySelector('#fin-merge') && !document.querySelector('#fin-merge').hidden`, "Review & finish", 20000).catch(() => {});
  const fin = await b.evaluate(`[document.querySelector('#fin-cut')?.innerText ?? '', document.querySelector('#fin-merge')?.classList.contains('primary')].join(' | ')`);
  ok(/^The last turn did not finish: .* \| false$/.test(fin), "Review & finish says the last turn did not finish, and Finish is not its main button", fin);
  await b.evaluate(`location.hash = "overview"`);
  await b.until(`!!document.querySelector('.need[data-task="${cutId}"]')`, "the Needs you card", 20000).catch(() => {});
  const card = await b.evaluate(`document.querySelector('.need[data-task="${cutId}"]')?.textContent ?? ''`);
  ok(/stopped/.test(card) && /Stopped by you: send a follow-up to go on/.test(card) && !/your turn/.test(card) && !/half\.txt/.test(card),
    "the Needs you card says the turn was stopped, not the last thing it did", card);
} catch (e) {
  ok(false, "the walk ended early", e.stack);
} finally {
  await w.stop();
  w.end();
}
