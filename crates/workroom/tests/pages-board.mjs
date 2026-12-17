// A board card opened beside the board: the panel shows the item's step, its agent and what the agent said last; it
// is in the address, so a reload opens it again and Escape closes it; a move from it with a note reaches the next
// agent; a message from it goes to the agent, and while a turn runs it waits and can be sent now; the whole item is one
// click away. Then the panel on a desktop and a phone, light and dark: readable, and nothing pushed out sideways.
//   node pages-board.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-board");
const { b, ok, get, post } = w;
const pid = w.project.id;
async function waitFor(fn, what, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(200);
  }
}
const view = (id) => get(`/api/tasks/${id}`);
const said = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text);
const PANEL = "[data-slot=sheet-content]#card-panel";
const panelOpen = () => b.evaluate(`!!document.querySelector(${JSON.stringify(PANEL)})`);
// What the panel's picker offers, picked by its words.
async function pick(css, words) {
  await b.click(`${css}`);
  await b.until(`[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)})`, `${words} in the menu`);
  await b.evaluate(`[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)}).click()`);
  await sleep(250);
}
async function openCard(id) {
  await b.wait(`[data-card="${id}"] a[href="#task-${id}"]`, 20000);
  await b.click(`[data-card="${id}"] a[href="#task-${id}"]`);
  await b.wait(`${PANEL}[data-card-panel="${id}"]`, 10000);
  await sleep(400);
}
// Contrast of the panel's title against the panel: WCAG's ratio of their luminances.
const CONTRAST = `(() => {
  const rgb = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); return [...x.getImageData(0, 0, 1, 1).data].slice(0, 3); };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const p = document.querySelector(${JSON.stringify(PANEL)});
  const t = p.querySelector('h2, [data-slot=sheet-title]');
  const [a, z] = [lum(rgb(getComputedStyle(t).color)), lum(rgb(getComputedStyle(p).backgroundColor))].sort((x, y) => y - x);
  return Math.round(((a + 0.05) / (z + 0.05)) * 10) / 10;
})()`;

try {
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: letters", "name: Letters", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: drafting", "    name: Drafting", "    category: active", "    on:", "      enter:", "        - start_agent",
    "  - id: sent", "    name: Sent", "    category: done", "",
  ].join("\n") });
  const letter = (await post("/api/tasks", { project_id: pid, title: "Write the spring letter to the neighbours about the garden", prompt: "md I drafted **three** paragraphs.", workflow: "letters" })).id;
  const long = (await post("/api/tasks", { project_id: pid, title: "Sort the photos", prompt: "sleep 25", workflow: "letters" })).id;

  // -------------------------------------------------------------------------------------- open, reload, close
  // The project's own workflow is the built-in one: the board offers the items on Letters beside it.
  await w.open("board");
  await b.until(`[...document.querySelectorAll('#board-bar button')].some((e) => /on Letters/.test(e.innerText))`, "the items on Letters", 20000);
  await b.evaluate(`[...document.querySelectorAll('#board-bar button')].find((e) => /on Letters/.test(e.innerText)).click()`);
  await openCard(letter);
  ok(await panelOpen(), "a card's title opens the item beside the board");
  ok((await b.evaluate("location.hash")) === `#board?workflow=letters&card=${letter}`, "the workflow shown and the open card are in the address", await b.evaluate("location.hash"));
  const head = await b.text(PANEL);
  ok(/Write the spring letter/.test(head) && /To do/.test(head) && new RegExp(`#${letter}`).test(head) && /Nothing yet: the item has not started/.test(head),
    "the panel shows the item's title, its step, its number and that nothing has been said yet", head.slice(0, 400));
  ok(await b.evaluate(`document.querySelector('#cp-text').disabled`) && /Start the item first/.test(await b.text("#cp-message")),
    "a message waits for the item to start, and the panel says so");
  await b.reload();
  await b.wait(`${PANEL}[data-card-panel="${letter}"]`, 15000);
  ok(true, "a reload opens the same card again");
  await b.key("Escape");
  await b.until(`!document.querySelector(${JSON.stringify(PANEL)})`, "the panel to close", 5000).catch(() => {});
  ok(!(await panelOpen()) && (await b.evaluate("location.hash")) === "#board?workflow=letters", "Escape closes it and the address loses the card", await b.evaluate("location.hash"));

  // ------------------------------------------------------------------------- a move with a note for the next agent
  await openCard(letter);
  await pick("[aria-label=To]", "Drafting");
  await b.type("#cp-note", "Keep it under a page.\nsay I will keep it under a page.");
  ok(/Move with the note/.test(await b.text("#cp-move-go")), "with a note written, the button says it moves with the note", await b.text("#cp-move-go"));
  await b.click("#cp-move-go");
  const moved = await waitFor(async () => { const v = await view(letter); return v.task.state === "idle" && said(v).includes("I will keep it under a page.") ? v : null; }, "the agent's turn after the move");
  const told = moved.events.filter((e) => e.kind === "prompt").map((e) => e.data.text);
  ok(moved.task.step === "drafting" && told.length === 1 && told[0].includes('The person moved the item from "To do" to "Drafting": Keep it under a page.'),
    "the move from the panel puts the item in the step, and the agent the step starts is told the note", JSON.stringify(told).slice(0, 500));
  const rec = (await get(`/api/record?task=${letter}&limit=200`)).entries.filter((e) => e.action === "task.move");
  ok(rec.length === 1 && rec[0].actor === "person" && rec[0].detail.message?.startsWith("Keep it under a page."), "the note is in the record with the move", JSON.stringify(rec.map((e) => e.detail)));
  await b.until(`/keep it under a page/i.test(document.querySelector('#cp-said')?.innerText ?? '') && /Drafting/.test(document.querySelector('#cp-step')?.innerText ?? '')`, "the panel to follow the item", 15000).catch(() => {});
  ok(/I will keep it under a page/.test(await b.text("#cp-said")) && /Drafting/.test(await b.text("#cp-step")), "the panel follows: the new step, and what the agent said last", await b.text("#cp-said"));
  ok(/Moved from To do to Drafting by a person: Keep it under a page/.test(await b.text("#cp-activity")), "What happened lists the move with its note", await b.text("#cp-activity"));
  ok(await b.evaluate(`document.querySelector('#cp-note').value === ''`), "the note box is emptied after the move");

  // ------------------------------------------------------------------------------------------- a message to the agent
  await b.type("#cp-text", "md Here is the **second** draft.");
  await b.click("#cp-send");
  await waitFor(async () => { const v = await view(letter); return v.task.state === "idle" && said(v).includes("Here is the **second** draft.") ? v : null; }, "the agent's answer to the message");
  await b.until(`!!document.querySelector('#cp-said strong')`, "the answer in the panel", 15000).catch(() => {});
  ok(await b.evaluate(`document.querySelector('#cp-said strong')?.innerText === 'second'`), "a message from the panel goes to the agent, and its answer shows, as Markdown", await b.text("#cp-said"));
  ok(await b.evaluate(`document.querySelector('#cp-text').value === ''`), "the message box is emptied after sending");

  // --------------------------------------------------------------------------- a message while the agent is working
  await post(`/api/tasks/${long}/move`, { step: "drafting" });
  await waitFor(async () => (await view(long)).task.state === "working", "the long turn to start");
  await b.key("Escape");
  await sleep(300);
  await openCard(long);
  await b.until(`/Sort the photos/.test(document.querySelector(${JSON.stringify(PANEL)})?.innerText ?? '') && /is working/i.test(document.querySelector('#cp-said')?.innerText ?? '')`, "the working panel", 10000).catch(() => {});
  ok(/is working/i.test(await b.text("#cp-said")) && /Running/.test(await b.text(PANEL)), "a working item's panel says its agent is working", (await b.text(PANEL)).slice(0, 300));
  ok(/waits for the turn that is running/.test(await b.text("#cp-message")), "the message box says a message waits for the running turn");
  ok(await b.evaluate(`document.querySelector('#cp-move-go').disabled`) && /A turn is running/.test(await b.text("#cp-move")), "no move while a turn runs, and the panel says why");
  await b.type("#cp-text", "the cover photo first");
  await b.click("#cp-send");
  await b.wait("#cp-queued li", 10000);
  const q = (await view(long)).queued;
  ok(q.length === 1 && q[0].text === "the cover photo first" && /the cover photo first/.test(await b.text("#cp-queued")), "while it works, the message waits, and the panel lists it", JSON.stringify(q));
  await w.shot?.("board-panel-queued.png");
  await b.evaluate(`[...document.querySelectorAll('#cp-queued button')].find((e) => /Send now/.test(e.innerText)).click()`);
  const heard = await waitFor(async () => { const v = await view(long); return said(v).some((t) => t.includes("heard: the cover photo first")) ? v : null; }, "the running agent to take it in", 40000);
  ok(heard.queued.length === 0, "Send now gives it to the running agent", JSON.stringify(said(heard)));
  await waitFor(async () => (await view(long)).task.state === "idle", "the long turn to end", 40000);

  // ------------------------------------------------------------------------------------------------ the whole item
  await b.key("Escape");
  await sleep(300);
  await openCard(letter);
  await b.click("#cp-open");
  await b.wait(`#t-key[data-id="${letter}"]`, 20000);
  ok((await b.evaluate("location.hash")) === `#task-${letter}` && !(await panelOpen()), "Open the item goes to the item's page and closes the panel", await b.evaluate("location.hash"));

  // ------------------------------------------------------------------------------ desktop and phone, light and dark
  for (const [size, wd, ht] of [["desktop", 1440, 900], ["phone", 390, 844]]) {
    for (const theme of ["light", "dark"]) {
      if (size === "phone") await b.viewport(wd, ht); else await b.viewport();
      if (size === "desktop") await b.evaluate(`document.documentElement.style.width = ''`);
      await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
      await b.goto(`${w.url}#board?workflow=letters&card=${letter}`);
      await b.reload();
      await b.wait(`${PANEL}[data-card-panel="${letter}"]`, 15000);
      await sleep(600);
      const dark = await b.evaluate("document.documentElement.classList.contains('dark')");
      ok(dark === (theme === "dark"), `${size} ${theme}: the page is in the ${theme} look`);
      const ratio = await b.evaluate(CONTRAST);
      ok(ratio >= 7, `${size} ${theme}: the panel's title reads against the panel (contrast ${ratio}:1)`, String(ratio));
      const box = await b.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(PANEL)}).getBoundingClientRect(); return [r.left, r.right, r.top, r.bottom, innerWidth, innerHeight]; })()`);
      ok(box[0] >= -1 && box[1] <= box[4] + 1 && box[3] <= box[5] + 1, `${size} ${theme}: the panel is inside the screen`, JSON.stringify(box));
      ok(await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} *`)})].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)`),
        `${size} ${theme}: nothing in the panel is pushed out sideways`);
      if (size === "phone") ok(box[3] >= box[5] - 2 && box[2] > box[5] * 0.08, "phone: the panel rises from the bottom, below the top of the screen", JSON.stringify(box));
      else ok(box[1] >= box[4] - 2 && box[0] > box[4] / 2, "desktop: the panel stands at the right, beside the board", JSON.stringify(box));
      await w.shot?.(`board-panel-${size}-${theme}.png`);
    }
  }
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
