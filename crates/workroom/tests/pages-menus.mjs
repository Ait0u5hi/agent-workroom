// The page's one menu, its confirm, its toasts and its motion: Escape closing a dialog with focus in the left column,
// a choice in Settings made in the kit's menu and saved, Escape closing a menu and not the dialog under it, a chat's
// Discard asked in the page's own dialog, a refusal and a note said in the toast strip (and read out) and a note that
// goes by itself after the strip was put away with focus in it, the motion of views and menus with and without
// reduced motion, and the New task menus at a phone's width.
//   node pages-menus.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-menus");
const { b, ok, get, post, choose, fits } = w;
const ITEM = "[data-slot=popover-content] [data-slot=command-item]";
const POP = "[data-slot=popover-content]";
const items = () => b.evaluate(`[...document.querySelectorAll(${JSON.stringify(ITEM)})].map((e) => e.innerText.split('\\n')[0].trim())`);
// Shown: there, not hidden, and drawn (a dialog is fixed to the window, so its offsetParent says nothing).
const shown = (css) => b.evaluate(`(() => { const e = document.querySelector(${JSON.stringify(css)}); return !!e && !e.hidden && e.getClientRects().length > 0; })()`);

try {
  // Escape closes a dialog also when focus is in the left column: the sidebar's own parts are not a menu that takes it.
  await w.open("overview");
  await b.click("#project-new"); await b.wait("#project-dialog:not([hidden])", 5000);
  await b.evaluate("document.querySelector('#project-new').focus()");
  const inSidebar = await b.evaluate("!!document.activeElement?.closest('[data-slot=sidebar-content]')");
  await b.key("Escape");
  await b.until("document.querySelector('#project-dialog').hidden", "Add a project to close on Escape", 5000).catch(() => {});
  ok(inSidebar && !(await shown("#project-dialog")), "Escape closes Add a project while focus is on the left column's + button");

  // Settings: a setting with choices is the kit's menu, with what each choice means; picked, it is in the file.
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 5000);
  const ROW = '[data-key="intake.schedules"]';
  const section = await b.evaluate(`document.querySelector('${ROW}').closest('[data-section]').dataset.section`);
  await b.click(`#settings-nav [data-section="${section}"]`);
  ok(!(await b.evaluate("!!document.querySelector('#settings select, #setup select, #task-dialog select')")), "no list on the page is the browser's own select");
  await b.click(`${ROW} button`); await b.wait(ITEM, 5000);
  const listed = await items();
  const helps = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(ITEM)})].filter((e) => e.innerText.split('\\n').length > 1).length`);
  ok(listed.length >= 3 && helps >= 2, "a setting's choices are the page's menu, each with what it means", JSON.stringify(listed));
  await w.shot("settings-picker.png");
  // Escape closes the menu; the Settings dialog under it stays.
  await b.key("Escape"); await b.gone(POP, 5000);
  ok(await shown("#settings"), "Escape closes the menu and leaves Settings open");
  await b.click(`${ROW} button`); await choose("On");
  await b.until(`fetch('/api/settings').then((r) => r.json()).then((s) => s.settings.find((x) => x.key === 'intake.schedules').file_value !== null)`, "the choice to be saved", 10000);
  const saved = (await get("/api/settings")).settings.find((x) => x.key === "intake.schedules");
  ok(saved.file_value === "on" && (await b.text(`${ROW} button`)).includes("On"), "the choice picked is saved to the settings file and shown on its button", JSON.stringify(saved));

  // More agents to choose for a task (agent.kinds): one switch for each program and account, each saying whether its
  // program is installed. A program here is on no PATH, so each says it is not installed; one switched on is saved.
  const KINDS = '[data-key="agent.kinds"]';
  await b.click(`#settings-nav [data-section="${await b.evaluate(`document.querySelector('${KINDS}').closest('[data-section]').dataset.section`)}"]`);
  await b.wait(`${KINDS} li[data-kind=antigravity]`, 5000);
  const agyRow = await b.text(`${KINDS} li[data-kind=antigravity]`);
  ok(/Antigravity CLI/.test(agyRow) && /Not installed: agy was not found/.test(agyRow) && (await b.evaluate(`document.querySelector('${KINDS} li[data-kind=antigravity]').dataset.found`)) === "false",
    "agent.kinds lists each program with whether it is installed", agyRow);
  ok(/offered always/.test(await b.text(`${KINDS} li[data-kind=claude]`)) && await b.evaluate(`(() => { const e = document.querySelector('[data-key=\"agent.kinds\"] li[data-kind=claude] [role=switch]'); return e.getAttribute('aria-checked') === 'true' && (e.hasAttribute('data-disabled') || e.getAttribute('aria-disabled') === 'true' || e.disabled === true); })()`),
    "the default login's own program is offered always, its switch on and fixed");
  await b.click(`${KINDS} li[data-kind=antigravity] [role=switch]`);
  await b.until(`fetch('/api/settings').then((r) => r.json()).then((s) => s.settings.find((x) => x.key === 'agent.kinds').file_value === 'antigravity')`, "agent.kinds to be saved", 10000);
  ok((await b.evaluate("document.querySelector('[data-key=\"agent.kinds\"] li[data-kind=antigravity] [role=switch]').getAttribute('aria-checked')")) === "true",
    "a program switched on is named in agent.kinds and its switch shows it");
  await b.click(`${KINDS} li[data-kind=antigravity] [role=switch]`);
  await b.until(`fetch('/api/settings').then((r) => r.json()).then((s) => s.settings.find((x) => x.key === 'agent.kinds').file_value === null)`, "agent.kinds to be taken out", 10000);
  ok(true, "switched off again, agent.kinds is taken out of the file");
  await b.click("#settings-close");
  // Letting schedules start work asks "Before you start" again; it is read and accepted here as a person would.
  await post("/api/consent", { hash: (await get("/api/consent")).hash });

  // A refusal is said in the strip in the destructive tint and stays; it is read out at once.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.click("#task-create");
  await b.until("!document.querySelector('#toast').hidden && document.querySelector('#toast').classList.contains('bad')", "the refusal");
  const refusal = await b.text("#toast-text");
  ok(refusal.length > 0 && (await b.text("#toast-say [role=alert]")) === refusal, "a refusal is in the toast strip, marked as one, and read out at once", refusal);
  await w.shot("toast-refusal.png");
  // About time itself: past a note's time, the refusal is still there.
  await sleep(5000);
  ok(await shown("#toast"), "a refusal stays longer than a note, until it is closed or 15 seconds have gone");
  await b.click("#toast-close");
  ok(!(await shown("#toast")), "its close button puts it away");
  await b.click("#task-cancel");

  // A chat's Discard asks first in the page's own dialog; Escape keeps the chat.
  const chat = await post("/api/chats", { title: "Short question", prompt: "say Here it is." });
  await b.goto(`${w.url}#task-${chat.id}`); await b.wait("#task:not([hidden])", 20000);
  await b.until(`fetch('/api/tasks/${chat.id}').then((r) => r.json()).then((v) => v.task.state === 'idle')`, "the chat to answer", 40000);
  await b.until("!document.querySelector('#act-discard').hidden", "Discard to be offered", 10000);
  await b.click("#act-discard"); await b.wait("[data-slot=alert-dialog-content]", 5000);
  ok(/Discard this chat\?/.test(await b.text("[data-slot=alert-dialog-content]")) && /scratch folder/.test(await b.text("[data-slot=alert-dialog-content]")),
    "a chat's Discard asks first, and says its scratch folder is removed", await b.text("[data-slot=alert-dialog-content]"));
  await b.key("Escape"); await b.gone("[data-slot=alert-dialog-content]", 5000);
  ok((await get(`/api/tasks/${chat.id}`)).task.state !== "discarded", "Escape answers no: the chat stays");
  await b.click("#act-discard");
  await b.until("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((e) => e.innerText.trim() === 'Discard chat')", "the Discard chat button");
  await b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].find((e) => e.innerText.trim() === 'Discard chat').click()");
  await b.until(`fetch('/api/tasks/${chat.id}').then((r) => r.json()).then((v) => v.task.state === 'discarded')`, "the chat to be discarded", 10000);
  // A note: said politely, then it goes by itself; pointed at, it waits.
  await b.until("/Chat discarded/.test(document.querySelector('#toast-text')?.textContent ?? '') && !document.querySelector('#toast').hidden", "the note");
  ok(!(await b.evaluate("document.querySelector('#toast').classList.contains('bad')")) && /Chat discarded/.test(await b.text("#toast-say [role=status]")),
    "a note is in the toast strip in the plain look, and read out politely", await b.text("#toast"));
  // Pointing is a pointer that moves on the strip; one at rest where the strip came in is not (pages-setup.mjs).
  await b.evaluate("document.querySelector('#toast').dispatchEvent(new PointerEvent('pointermove', { clientX: 7, clientY: 7 }))");
  // About time itself: past its time, the note pointed at is still there.
  await sleep(5000);
  ok(await shown("#toast"), "a note that is pointed at waits");
  await b.evaluate("document.querySelector('#toast').dispatchEvent(new PointerEvent('pointerleave'))");
  await b.until("document.querySelector('#toast').hidden", "the note to go", 7000);
  ok(true, "a note goes by itself about 4 seconds after");
  // A strip put away while focus was on its × (where some browsers send no focusout) holds no later note.
  const chat2 = await post("/api/chats", { title: "Another question", prompt: "say Here it is." });
  await b.until(`fetch('/api/tasks/${chat2.id}').then((r) => r.json()).then((v) => v.task.state === 'idle')`, "the second chat to answer", 40000);
  await b.goto(`${w.url}#task-${chat2.id}`); await b.wait("#task:not([hidden])", 20000);
  await b.until("!document.querySelector('#act-discard').hidden", "Discard to be offered", 10000);
  await b.evaluate("(() => { const t = document.querySelector('#toast'); t.hidden = false; t.dispatchEvent(new FocusEvent('focusin')); t.hidden = true; })()");
  await b.click("#act-discard");
  await b.until("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((e) => e.innerText.trim() === 'Discard chat')", "the Discard chat button");
  await b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].find((e) => e.innerText.trim() === 'Discard chat').click()");
  await b.until("/Chat discarded/.test(document.querySelector('#toast-text')?.textContent ?? '') && !document.querySelector('#toast').hidden", "the next note");
  const gone = await b.until("document.querySelector('#toast').hidden", "the next note to go", 7000).then(() => true, () => false);
  ok(gone, "a note after a strip put away with focus on its close button still goes by itself");

  // A note slides in once, also when the action that said it moves the page on (Discard, then the Overview); once gone,
  // the next view does not bring it back.
  const chat3 = await post("/api/chats", { title: "A third question", prompt: "say Here it is." });
  await b.until(`fetch('/api/tasks/${chat3.id}').then((r) => r.json()).then((v) => v.task.state === 'idle')`, "the third chat to answer", 40000);
  await b.goto(`${w.url}#task-${chat3.id}`); await b.wait("#task:not([hidden])", 20000);
  await b.until("!document.querySelector('#act-discard').hidden", "Discard to be offered", 10000);
  await b.evaluate(`(() => { window.__slid = []; const el = document.querySelector('#toast');
    new MutationObserver((ms) => { for (const m of ms) if (!/\\bin\\b/.test(m.oldValue ?? '') && el.classList.contains('in')) window.__slid.push(document.querySelector('#toast-text')?.textContent); })
      .observe(el, { attributes: true, attributeFilter: ['class'], attributeOldValue: true }); })()`);
  await b.click("#act-discard");
  await b.until("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((e) => e.innerText.trim() === 'Discard chat')", "the Discard chat button");
  await b.evaluate("[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].find((e) => e.innerText.trim() === 'Discard chat').click()");
  await b.until("location.hash === '#overview' && /Chat discarded/.test(document.querySelector('#toast-text')?.textContent ?? '') && !document.querySelector('#toast').hidden", "the note on the Overview");
  await b.until("document.querySelector('#toast').hidden", "the note to go", 7000).catch(() => {});
  await b.evaluate("location.hash = 'tasks'"); await b.settle();
  ok(JSON.stringify(await b.evaluate("window.__slid")) === JSON.stringify(["Chat discarded."]) && await b.evaluate("document.querySelector('#toast').hidden"),
    "a note carried to the next view slides in once, and once gone does not come back on the view after", JSON.stringify(await b.evaluate("window.__slid")));
  // An answer that comes after the person went to another view is about the one they left: its note is not shown here.
  const slow = (await post("/api/tasks", { project_id: w.project.id, title: "Runs a while", prompt: "sleep 60" })).id;
  await post(`/api/tasks/${slow}/start`);
  await b.goto(`${w.url}#task-${slow}`); await b.wait("#task:not([hidden])", 20000);
  await b.until("!document.querySelector('#act-stop').hidden", "Stop to be offered", 20000);
  // A slow program, played by time: the page's stop is answered 1.5 s late.
  await b.evaluate(`(() => { const f = window.fetch; window.fetch = (u, o) => (/\\/stop$/.test(String(u)) ? new Promise((r) => setTimeout(r, 1500)).then(() => f(u, o)).then((r) => { window.__stopped = true; return r; }) : f(u, o)); })()`);
  await b.click("#act-stop");
  await b.evaluate("location.hash = 'workflows'");
  await b.until(`fetch('/api/tasks/${slow}').then((r) => r.json()).then((v) => v.task.state !== 'working')`, "the stop", 20000);
  await b.until("window.__stopped", "the page's stop to be answered", 10000);
  await b.settle();
  ok(await b.evaluate("document.querySelector('#toast').hidden || !/Stopped/.test(document.querySelector('#toast-text')?.textContent ?? '')"),
    "a note answered after the person left its view does not follow them to the next", await b.text("#toast"));

  // Motion: a view comes in over 240 ms and a menu opens over 180 ms; with reduced motion, neither moves.
  const motion = (css) => b.evaluate(`(() => { const e = document.querySelector(${JSON.stringify(css)}); const s = e && getComputedStyle(e); return s ? [s.animationName, s.animationDuration] : null; })()`);
  await w.open("tasks");
  const view = await motion("#view-tasks");
  await b.click("#task-new"); await b.click("#task-mode button"); await b.wait(POP, 5000);
  const menu = await motion(POP);
  ok(view?.[0] === "wb-enter" && view[1] === "0.24s" && menu?.[0] !== "none" && menu?.[1] === "0.18s", "a view comes in over 240 ms and a menu opens over 180 ms", JSON.stringify({ view, menu }));
  await b.key("Escape"); await b.gone(POP, 5000); await b.click("#task-cancel");
  await b.media([{ name: "prefers-reduced-motion", value: "reduce" }]);
  await w.open("tasks");
  const still = await motion("#view-tasks");
  await b.click("#task-new"); await b.click("#task-mode button"); await b.wait(POP, 5000);
  const stillMenu = await motion(POP);
  ok(still?.[0] === "none" && stillMenu?.[0] === "none", "with reduced motion, views and menus appear without moving", JSON.stringify({ still, stillMenu }));
  await b.key("Escape"); await b.gone(POP, 5000); await b.click("#task-cancel");
  await b.media([]);

  // At a phone's width the New task menus open inside the screen.
  await b.viewport(390, 844);
  await w.open("overview");
  await b.evaluate("document.querySelector('#toast').hidden = true");
  await b.click("#tab-new"); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.click("#task-project button"); await b.wait(ITEM, 5000);
  const box = await b.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(POP)}).getBoundingClientRect(); return { left: r.left, right: r.right, W: innerWidth }; })()`);
  ok(box.left >= 0 && box.right <= box.W && await fits(), "at a phone's width a New task menu opens inside the screen and nothing runs off the side", JSON.stringify(box));
  await w.shot("phone-new-task-picker.png");
  await b.key("Escape"); await b.gone(POP, 5000);
  ok(await shown("#task-dialog"), "and Escape leaves the New task dialog open");
} catch (e) { await w.done(e); }
await w.done();
