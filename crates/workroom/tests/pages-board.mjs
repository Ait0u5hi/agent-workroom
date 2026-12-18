// A board card opened beside the board: the panel shows the item's step, its agent and what the agent said last; it
// is in the address, so a reload opens it again and Escape closes it; a move from it with a note reaches the next
// agent; a message from it goes to the agent, and while a turn runs it waits and can be sent now; the whole item is one
// click away. Then the panel on a desktop and a phone, light and dark: readable, and nothing pushed out sideways.
//   node pages-board.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-board");
const { b, ok, get, post, choose, answer } = w;
const pid = w.project.id;
const view = (id) => get(`/api/tasks/${id}`);
const said = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text);
const PANEL = "[data-slot=sheet-content]#card-panel";
const panelOpen = () => b.evaluate(`!!document.querySelector(${JSON.stringify(PANEL)})`);
// What the panel's picker offers, picked by its words.
async function openCard(id) {
  await b.wait(`[data-card="${id}"] a[href="#task-${id}"]`, 20000);
  await b.click(`[data-card="${id}"] a[href="#task-${id}"]`);
  await b.wait(`${PANEL}[data-card-panel="${id}"]`, 10000);
  await b.settle();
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
  ok(await b.evaluate(`document.querySelector('#cp-text').disabled`) && /move it to a step that starts its agent first/.test(await b.text("#cp-message")),
    "a message waits for the item to start, and the panel says a move starts it", await b.text("#cp-message"));
  // On a workflow of the person's own a plain start runs the agent outside the workflow's steps: it is offered as that,
  // as the item's page offers it, and not as the way to start.
  ok(!(await b.evaluate("!!document.querySelector('#cp-start')")) && /Run the agent here/.test(await b.text("#cp-here"))
    && /outside|not given/.test(await b.evaluate("document.querySelector('#cp-here').title")),
    "the panel offers no plain Start on the person's own workflow, only Run the agent here with what it does", await b.text(`${PANEL} header`));
  await b.reload();
  await b.wait(`${PANEL}[data-card-panel="${letter}"]`, 15000);
  ok(true, "a reload opens the same card again");
  await b.key("Escape");
  await b.until(`!document.querySelector(${JSON.stringify(PANEL)})`, "the panel to close", 5000).catch(() => {});
  ok(!(await panelOpen()) && (await b.evaluate("location.hash")) === "#board?workflow=letters", "Escape closes it and the address loses the card", await b.evaluate("location.hash"));

  // ----------------------------------------------------------------------------------- a card dragged by its title
  // The title is a link: the browser's own drag of a link must not take the press, or the card never moves (and a
  // finger's long press opens the link's menu).
  const plants = (await post("/api/tasks", { project_id: pid, title: "Water the plants", prompt: "say watered", workflow: "letters" })).id;
  await b.wait(`[data-lane=todo] [data-card="${plants}"] a[href="#task-${plants}"]`, 20000);
  ok(await b.evaluate(`(() => { const a = document.querySelector('[data-card="${plants}"] a[href="#task-${plants}"]'); const s = getComputedStyle(a); return a.draggable === false && (!('webkitTouchCallout' in s) || s.webkitTouchCallout === 'none'); })()`),
    "a card's title is no link the browser drags, nor one a long press opens a menu on");
  await b.drag(`[data-card="${plants}"] a[href="#task-${plants}"]`, `[data-lane="drafting"]`);
  await b.wait(`[data-lane="drafting"] [data-card="${plants}"]`, 5000).catch(() => {});
  let plantsAt = "";
  for (let i = 0; i < 20 && plantsAt !== "drafting"; i++) { plantsAt = (await view(plants)).task.step; if (plantsAt !== "drafting") await sleep(150); }
  ok(plantsAt === "drafting" && !(await panelOpen()), "a card dragged by its title moves to the column it is let go on, and opens nothing", plantsAt);

  // ------------------------------------------------------------------------- a move with a note for the next agent
  await openCard(letter);
  await b.click("[aria-label^='To:']"); await choose("Drafting");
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

  // A screenshot pasted into the panel's box with Ctrl V is a picture chip, and goes to the agent with the message.
  await w.copyPicture();
  await b.evaluate("document.querySelector('#cp-text').focus()");
  await w.pressPaste();
  await b.until("document.querySelectorAll('#cp-chips .cm-chip.pic img').length === 1", "the panel's picture chip", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelectorAll('#cp-chips .cm-chip.pic img').length") === 1, "Ctrl V of a screenshot in the panel's box is a picture chip", await b.text("#cp-chips"));
  await w.shot("card-panel-pasted.png");
  await b.type("#cp-text", "blocks");
  await b.click("#cp-send");
  const pictured = await waitFor(async () => { const v = await view(letter); return v.task.state === "idle" && said(v).some((x) => /^text parts.*images: image\/png/.test(x)) ? v : null; }, "the agent's answer to the picture").catch(() => null);
  ok(!!pictured && await b.evaluate("document.querySelectorAll('#cp-chips .cm-chip').length") === 0,
    "the pasted screenshot goes to the agent as a picture with the message, and the box is empty again", JSON.stringify(pictured ? said(pictured).slice(-2) : null));

  // ---------------------------------------------------------------- the note of a move stays with the board it was said on
  // Moved from the panel, then the person goes on to another view at once: the note about the move is put away there,
  // not carried along to the next page.
  await b.evaluate("document.querySelector('#cp-move').scrollIntoView({ block: 'center' })");
  await b.tap("[aria-label^='To:']"); await choose("To do");
  await b.tap("#cp-move-go");
  await b.until("/Moved to To do/.test(document.querySelector('#toast-text')?.textContent ?? '') && !document.querySelector('#toast').hidden", "the note of the move", 10000);
  await b.key("Escape");
  await b.tap("[data-view=overview]");
  await b.wait("#view-overview:not([hidden])", 10000);
  await b.settle();
  ok(await b.evaluate("document.querySelector('#toast').hidden"), "the note of a move made on the board is put away when the person goes to another view, however soon",
    await b.text("#toast"));
  await b.goto(`${w.url}#board?workflow=letters`);

  // --------------------------------------------------------------------------- a message while the agent is working
  await post(`/api/tasks/${long}/move`, { step: "drafting" });
  await waitFor(async () => (await view(long)).task.state === "working", "the long turn to start");
  await b.key("Escape");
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

  // ------------------------------------------------------------- a person's step: its choices, then Finish, asked first
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: checked", "name: Checked", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: build", "    name: Building", "    category: active", "    on:", "      enter: [start_agent]", "      turn_end: [use_outcome]", "    outcomes:", "      done: wait",
    "  - id: wait", "    name: Waiting for me", "    category: waiting", "    on:", "      enter: [wait_for_person]", "    outcomes:", "      approve: done", "      changes: build",
    "  - id: done", "    name: Done", "    category: done", "",
  ].join("\n") });
  const gate = (await post("/api/tasks", { project_id: pid, title: "Oil the garden gate", prompt: "writenow gate.txt oiled\nsay OUTCOME: done", workflow: "checked" })).id;
  await post(`/api/tasks/${gate}/move`, { step: "build" });
  await waitFor(async () => { const v = await view(gate); return v.task.step === "wait" && v.task.state === "idle" && !v.workflow.busy; }, "the item to wait for the person");
  await b.key("Escape");
  await b.goto(`${w.url}#board?workflow=checked&card=${gate}`);
  await b.wait(`${PANEL}[data-card-panel="${gate}"] #cp-choices [data-outcome=approve]`, 20000);
  ok(await b.evaluate(`['approve', 'changes'].every((w) => !!document.querySelector('#cp-choices [data-outcome=' + w + ']'))`) && /choose: approve, changes/.test(await b.text("#cp-why")),
    "at a person's step the panel offers the step's choices as buttons, beside why it waits", await b.text(PANEL));
  // The move's row comes with the panel's step list, which can draw after the choices.
  await b.until("/Run again/.test(document.querySelector('#cp-move-go')?.textContent ?? '')", "the panel's move row");
  ok(/Waiting for me \(here now\)/.test(await b.text("#cp-move [aria-label^='To:']")) && /Run again/.test(await b.text("#cp-move-go")),
    "the move's picker starts at the step the item is in, so nothing moves by default", await b.text("#cp-move"));
  await w.shot?.("board-panel-choices.png");
  await b.click("#cp-choices [data-outcome=approve]");
  await b.wait("#cp-choice-reason", 5000);
  await b.type("#cp-choice-reason", "Looks good.");
  await b.click("#cp-choice-choose");
  await waitFor(async () => (await view(gate)).task.step === "done", "the choice from the panel");
  const chose = (await get(`/api/record?task=${gate}&limit=200`)).entries.filter((e) => e.action === "task.move").pop();
  ok(chose.actor === "person" && chose.detail.word === "approve" && chose.detail.message === "Looks good.", "a choice from the panel is the person's outcome, with its reason", JSON.stringify(chose.detail));
  await b.until(`!!document.querySelector('${PANEL} [data-finish-left]') && !!document.querySelector('#cp-finish')`, "the panel to offer Finish", 15000).catch(() => {});
  const left = await b.text(`${PANEL} header`);
  ok(/Finish to merge/.test(left) && !/Needs you/.test(left) && /Done in its workflow \(Done\): finish it to merge its work into main/.test(left) && /Finish: add to main/.test(await b.text("#cp-finish")),
    "done in its workflow, the panel says Finish is left, not that it needs you, and offers Finish", left);
  ok(/Done in its workflow \(Done\): finish it to merge its work into main\.$/.test(await b.text("#cp-finish-why")) && await b.evaluate(`document.querySelectorAll('#cp-why, #cp-finish-why').length === 1`),
    "the panel's Finish line is the one the item's page and the Overview say, once", await b.text("#cp-finish-why"));
  ok(/Finish to merge/.test(await b.text(`[data-card="${gate}"]`)) && !/Needs you/.test(await b.text(`[data-card="${gate}"]`)), "so does its card on the board", await b.text(`[data-card="${gate}"]`));
  await w.shot?.("board-panel-finish.png");

  // A Finish the program refuses (the project's folder holds a file the merge would bring, not committed): its words are
  // read on top of the panel, not under the blur of its backdrop.
  fs.writeFileSync(`${w.repo}/gate.txt`, "a file of the person's own\n");
  await b.click("#cp-finish");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  await answer("Add to main");
  await b.until("!document.querySelector('#toast').hidden && document.querySelector('#toast').classList.contains('bad')", "the refusal", 15000);
  await b.settle();
  const refused = await b.text("#toast-text");
  const onTop = await b.evaluate(`(() => { const t = document.querySelector('#toast'), r = document.querySelector('#toast-text').getBoundingClientRect();
    const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return !!at && t.contains(at); })()`);
  ok(onTop && (await panelOpen()) && (await view(gate)).task.state === "idle", "a refused Finish from the panel says why on top of the open panel, readable", refused);
  ok(await b.evaluate(`(() => { const t = document.querySelector('#toast').getBoundingClientRect(), p = document.querySelector(${JSON.stringify(PANEL)}).getBoundingClientRect();
    const beside = document.elementFromPoint(Math.max(1, t.left - 20), t.top + t.height / 2);
    return p.bottom <= t.top + 1 && !!beside && !document.querySelector('#app').contains(beside); })()`),
    "the panel ends where the note begins, and the rest of the page beside the note stays under the panel's backdrop");
  await w.shot?.("board-panel-refused.png");
  fs.rmSync(`${w.repo}/gate.txt`);
  await b.tap("#toast-close");
  ok(await b.evaluate("document.querySelector('#toast').hidden") && (await panelOpen()), "the note's × puts the note away and leaves the panel open");
  await b.click("#cp-finish");
  await b.wait("[data-slot=alert-dialog-content]", 10000);
  ok(/Add this task's work to main\?/.test(await b.text("[data-slot=alert-dialog-content]")) && /1 file changed\. In git words: 1 commit,/.test(await b.text("[data-slot=alert-dialog-content]")),
    "Finish from the panel asks first, naming what it merges", await b.text("[data-slot=alert-dialog-content]"));
  await answer("Add to main");
  await waitFor(async () => (await view(gate)).task.state === "merged", "the merge from the panel");
  await b.until(`/Merged into main/.test(document.querySelector('${PANEL} header')?.innerText ?? '')`, "the panel to say merged", 15000).catch(() => {});
  const merged = await b.text(`${PANEL} header`);
  ok(/Merged into main/.test(merged) && (merged.match(/\bDone\b/g) ?? []).length === 1 && !(await b.evaluate("!!document.querySelector('#cp-finish')")),
    "merged, the panel says so, names Done once, and offers no Finish", merged);
  await b.viewport(390, 844);
  await b.reload();
  await b.wait(`${PANEL}[data-card-panel="${gate}"]`, 15000);
  await b.until(`/Merged into main/.test(document.querySelector('${PANEL} header')?.innerText ?? '')`, "the phone panel", 15000).catch(() => {});
  const phoneHead = await b.text(`${PANEL} header`);
  ok((phoneHead.match(/\bDone\b/g) ?? []).length === 1, "on a phone too, the panel names Done once", phoneHead);
  await b.viewport();
  await b.key("Escape");
  await b.goto(`${w.url}#board?workflow=letters`);

  // ----------------------------------------------------------------- the panel follows the item, not the board's read
  // The board is read again at most every 400 ms, and the workflow lets go of an item without an event: the panel
  // reads the item itself, so a board read that lags (here, held back on purpose) does not leave it on a step the
  // workflow has moved the item on from.
  const unfreeze = await b.onLoad(`(() => {
    const real = window.fetch.bind(window); let kept = null;
    window.fetch = async (u, o) => {
      if (window.__boardFrozen && String(u).includes('/api/board') && kept) return kept.clone();
      const r = await real(u, o); if (String(u).includes('/api/board')) kept = r.clone(); return r;
    };
  })()`);
  const stale = (await post("/api/tasks", { project_id: pid, title: "Rake the leaves", prompt: "sleep 2\nsay OUTCOME: done", workflow: "checked" })).id;
  await b.goto(`${w.url}#board?workflow=checked&card=${stale}`);
  await b.reload();
  await b.wait(`${PANEL}[data-card-panel="${stale}"]`, 20000);
  await b.settle();
  await b.evaluate("window.__boardFrozen = true");
  await post(`/api/tasks/${stale}/move`, { step: "build" });
  await waitFor(async () => { const v = await view(stale); return v.task.step === "wait" && v.task.state === "idle" && !v.workflow.busy; }, "the workflow to move the item on");
  await b.until(`/Waiting for me/.test(document.querySelector('#cp-step')?.innerText ?? '') && !/Running/.test(document.querySelector('${PANEL} header')?.innerText ?? '')`, "the panel to follow the item", 15000).catch(() => {});
  const followed = await b.text(`${PANEL} header`);
  ok(/Waiting for me/.test(await b.text("#cp-step")) && !/Running/.test(followed) && await b.evaluate(`!!document.querySelector('[data-lane=todo] [data-card="${stale}"]')`),
    "with the board's read held back, the panel still shows the step the workflow moved the item to, not running", followed);
  await b.evaluate("window.__boardFrozen = false");
  await unfreeze();
  await b.key("Escape");
  await b.goto(`${w.url}#board?workflow=letters`);

  // ------------------------------------------------------------------------------------------------ the whole item
  await b.key("Escape");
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
      await b.settle();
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
