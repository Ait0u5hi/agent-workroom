// The bell: above Settings at the bottom of the left column, with the count of unread notifications. It lists what
// happened (an item ready for you, an ask, a failed turn), newest first; a notification opens what it tells of and
// counts as read; one is cleared alone, or all at once; what the person has open counts as read by itself. On a phone
// the bell is in the top bar and opens from the bottom. Desktop and phone, light and dark: readable, inside the screen.
//   node pages-bell.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-bell");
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
const notices = () => get("/api/notices");
const view = (id) => get(`/api/tasks/${id}`);
const PANEL = "#notices";
const unreadShown = () => b.evaluate(`document.querySelector('#bell [data-unread]')?.dataset.unread ?? '0'`);
const CONTRAST = (sel) => `(() => {
  const rgb = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); return [...x.getImageData(0, 0, 1, 1).data].slice(0, 3); };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const t = document.querySelector('${sel} h2');
  let p = t; while (p && getComputedStyle(p).backgroundColor === 'rgba(0, 0, 0, 0)') p = p.parentElement;
  const [a, z] = [lum(rgb(getComputedStyle(t).color)), lum(rgb(getComputedStyle(p).backgroundColor))].sort((x, y) => y - x);
  return Math.round(((a + 0.05) / (z + 0.05)) * 10) / 10;
})()`;

try {
  await w.open("overview");
  await b.wait("#bell", 15000);
  ok((await unreadShown()) === "0" && /Notifications/.test(await b.text("#bell")), "the bell is in the left column, with no count when nothing is new");
  await b.click("#bell");
  await b.wait(PANEL, 5000);
  ok(/Nothing new/.test(await b.text(PANEL)), "with nothing to tell, the list says what will show there", await b.text(PANEL));
  await b.key("Escape");
  await sleep(300);

  // Three things happen while the page is on the Overview.
  const letter = (await post("/api/tasks", { project_id: pid, title: "Write the spring letter", prompt: "say The letter is drafted." })).id;
  await post(`/api/tasks/${letter}/start`);
  await waitFor(async () => (await view(letter)).task.state === "idle", "the letter's turn");
  const asker = (await post("/api/tasks", { project_id: pid, title: "Clean the photos folder", prompt: "write list.txt the old photos" })).id;
  await post(`/api/tasks/${asker}/start`);
  await waitFor(async () => (await view(asker)).permissions.length === 1, "the ask");
  const broken = (await post("/api/tasks", { project_id: pid, title: "Count the guests", prompt: "fail" })).id;
  await post(`/api/tasks/${broken}/start`);
  await waitFor(async () => (await notices()).notices.some((n) => n.kind === "failed"), "the failed turn's notice");
  await b.until(`document.querySelector('#bell [data-unread]')?.dataset.unread === '3'`, "the count", 15000).catch(() => {});
  ok((await unreadShown()) === "3", "the bell counts what is new, live, without a reload", await unreadShown());
  await w.shot?.("bell-count.png");

  await b.click("#bell");
  await b.wait(`${PANEL} [data-notice]`, 5000);
  const rows = await b.evaluate(`[...document.querySelectorAll('${PANEL} [data-notice]')].map((e) => [e.dataset.kind, e.dataset.read, e.innerText.split('\\n')[0]])`);
  ok(rows.map((r) => r[0]).join() === "failed,asks,ready" && rows.every((r) => r[1] === "no"),
    "the list has the failed turn, the ask and the ready item, newest first, all unread", JSON.stringify(rows));
  ok(/Clean the photos folder asks to use Write/.test(await b.text(`${PANEL} [data-kind=asks]`)) && /waits for you/.test(await b.text(`${PANEL} [data-kind=asks]`)),
    "the ask names the item and the tool, and says it waits for you", await b.text(`${PANEL} [data-kind=asks]`));
  ok(/The letter is drafted/.test(await b.text(`${PANEL} [data-kind=ready]`)), "the ready item shows what its agent said", await b.text(`${PANEL} [data-kind=ready]`));
  await w.shot?.("bell-open.png");

  // A notification opens what it tells of, and counts as read.
  await b.click(`${PANEL} [data-kind=ready] button`);
  await b.wait(`#t-key[data-id="${letter}"]`, 15000);
  await b.until(`!document.querySelector('${PANEL}')`, "the list to close", 5000).catch(() => {});
  ok((await b.evaluate("location.hash")) === `#task-${letter}` && !(await b.evaluate(`!!document.querySelector('${PANEL}')`)),
    "a notification opens its item and the list closes", await b.evaluate("location.hash"));
  await waitFor(async () => (await notices()).unread === 2, "the read mark");
  ok(true, "the one opened counts as read");

  // What the person has open counts as read by itself.
  await post(`/api/tasks/${letter}/prompt`, { text: "say A second draft." });
  await waitFor(async () => (await notices()).notices.filter((n) => n.kind === "ready").length === 2, "the second ready notice");
  await sleep(800);
  const second = (await notices()).notices.find((n) => n.kind === "ready");
  ok(second.read === true && (await notices()).unread === 2, "a notification about the item open in front of you counts as read at once", JSON.stringify(second));

  // The ask, answered elsewhere, says so.
  const perm = (await view(asker)).permissions[0].id;
  await post(`/api/permissions/${perm}/answer`, { decision: "allow" });
  // Its turn then goes on and ends, which tells once more: wait for that, so it does not land after the marks below.
  await waitFor(async () => (await notices()).notices.some((n) => n.kind === "ready" && n.task_id === asker), "the asker's turn to end");
  await b.click("#bell");
  await b.until(`/answered/.test(document.querySelector('${PANEL} [data-kind=asks]')?.innerText ?? '')`, "answered", 10000).catch(() => {});
  ok(/answered/.test(await b.text(`${PANEL} [data-kind=asks]`)), "once the ask is answered, its notification says so", await b.text(`${PANEL} [data-kind=asks]`));

  // Clear one, then mark all read, then clear all.
  const before = (await notices()).notices.length;
  await b.click(`${PANEL} [data-kind=failed] button[aria-label^="Clear"]`);
  await b.until(`!document.querySelector('${PANEL} [data-kind=failed]')`, "the cleared one to go", 5000).catch(() => {});
  ok(!(await b.evaluate(`!!document.querySelector('${PANEL} [data-kind=failed]')`)) && (await notices()).notices.length === before - 1,
    "× clears one notification, and the rest stay");
  await b.click("#notices-read");
  await b.until(`!document.querySelector('#bell [data-unread]')`, "the count to go", 5000).catch(() => {});
  ok((await unreadShown()) === "0" && (await notices()).unread === 0, "Mark all read takes the count away");
  const states = JSON.stringify(await Promise.all([letter, asker, broken].map(async (id) => (await view(id)).task.state)));
  await b.click("#notices-clear");
  await b.until(`/Nothing new/.test(document.querySelector('${PANEL}')?.innerText ?? '')`, "the empty list", 5000).catch(() => {});
  ok(/Nothing new/.test(await b.text(PANEL)) && (await notices()).notices.length === 0, "Clear all empties the list");
  ok(JSON.stringify(await Promise.all([letter, asker, broken].map(async (id) => (await view(id)).task.state))) === states, "clearing changes no item", states);
  await b.key("Escape");

  // Something to show in the pictures.
  const more = (await post("/api/tasks", { project_id: pid, title: "Plan the garden party for the whole street, with a rain plan", prompt: "say Here is the plan, with a tent if it rains." })).id;
  await post(`/api/tasks/${more}/start`);
  await waitFor(async () => (await notices()).unread >= 1, "a notice for the pictures");

  // ------------------------------------------------------------------------------ desktop and phone, light and dark
  for (const [size, wd, ht] of [["desktop", 1440, 900], ["phone", 390, 844]]) {
    for (const theme of ["light", "dark"]) {
      if (size === "phone") await b.viewport(wd, ht); else await b.viewport();
      await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
      await b.goto(`${w.url}#overview`);
      await b.reload();
      await sleep(800);
      if (size === "phone") {
        await b.wait("#bell-top", 15000);
        ok(await b.evaluate(`!!document.querySelector('#bell-top [data-unread]')`), `phone ${theme}: the top bar's bell shows the count`);
        await b.click("#bell-top");
      } else {
        await b.wait("#bell", 15000);
        await b.click("#bell");
      }
      await b.wait(`${PANEL} [data-notice]`, 10000);
      await sleep(500);
      ok(await b.evaluate("document.documentElement.classList.contains('dark')") === (theme === "dark"), `${size} ${theme}: the page is in the ${theme} look`);
      const ratio = await b.evaluate(CONTRAST(PANEL));
      ok(ratio >= 7, `${size} ${theme}: the list's title reads against it (contrast ${ratio}:1)`, String(ratio));
      const box = await b.evaluate(`(() => { const r = document.querySelector('${PANEL}').getBoundingClientRect(); return [r.left, r.right, r.top, r.bottom, innerWidth, innerHeight]; })()`);
      ok(box[0] >= -1 && box[1] <= box[4] + 1 && box[2] >= -1 && box[3] <= box[5] + 1, `${size} ${theme}: the list is inside the screen`, JSON.stringify(box));
      ok(await b.evaluate(`[...document.querySelectorAll('${PANEL} *')].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)`), `${size} ${theme}: nothing in the list is pushed out sideways`);
      const clear = await b.evaluate(`(() => { const r = document.querySelector('${PANEL} [data-notice] button[aria-label^="Clear"]').getBoundingClientRect(); return [r.width, r.height]; })()`);
      ok(clear[0] >= 32 && clear[1] >= 32, `${size} ${theme}: × is big enough to press`, JSON.stringify(clear));
      if (size === "phone") ok(box[3] >= box[5] - 2, "phone: the list rises from the bottom", JSON.stringify(box));
      await w.shot?.(`bell-${size}-${theme}.png`);
      await b.key("Escape");
      await sleep(300);
    }
  }
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
