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
} catch (e) {
  ok(false, "the walk ended early", e.stack);
} finally {
  await w.stop();
  w.end();
}
