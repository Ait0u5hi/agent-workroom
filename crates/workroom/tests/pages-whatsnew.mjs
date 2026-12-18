// What's new: a window that lists the changes a person notices, newest first, with where things they knew moved to
// and a way to open each. It opens from the ··· menu beside Settings, and after an update from the one notification
// behind the bell that tells what is new; opening it marks that notification read. A new install is told nothing.
// Desktop and phone, light and dark: readable, inside the screen.
//   node pages-whatsnew.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, sleep } from "./kitpage.mjs";

const NEWS = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, "..", "src", "news.json"), "utf8"));
const w = await startWorkroom("pages-whatsnew");
const { b, ok, get, post } = w;
const BOX = "#whats-new";
const SHEET = "[data-slot=sidebar][data-mobile=true]";
const notices = () => get("/api/notices");
const newsNotices = async () => (await notices()).notices.filter((n) => n.kind === "news");
async function openFromMenu(phone) {
  if (phone) { await b.click("#tab-more"); await b.wait(`${SHEET} #corner-more`, 5000); await b.click(`${SHEET} #corner-more`); }
  else await b.click("#corner-more");
  await b.wait("#news-open", 5000);
  await b.click("#news-open");
  await b.wait(`${BOX} [data-news]`, 10000);
  await sleep(400);
}
const CONTRAST = `(() => {
  const rgb = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); return [...x.getImageData(0, 0, 1, 1).data].slice(0, 3); };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const t = document.querySelector('${BOX} [data-news] h3');
  let p = t; while (p && getComputedStyle(p).backgroundColor === 'rgba(0, 0, 0, 0)') p = p.parentElement;
  const [a, z] = [lum(rgb(getComputedStyle(t).color)), lum(rgb(getComputedStyle(p).backgroundColor))].sort((x, y) => y - x);
  return Math.round(((a + 0.05) / (z + 0.05)) * 10) / 10;
})()`;

try {
  await w.open("overview");
  await b.wait("#bell", 15000);
  ok((await newsNotices()).length === 0, "a new install is told nothing as news");

  // From the menu beside Settings.
  await openFromMenu(false);
  const listed = await b.evaluate(`[...document.querySelectorAll('${BOX} [data-news]')].map((e) => e.dataset.news)`);
  ok(JSON.stringify(listed) === JSON.stringify(NEWS.map((e) => e.id)), "the ··· menu opens What's new, with every entry, newest first", JSON.stringify(listed));
  const first = await b.text(`${BOX} [data-news="${NEWS[0].id}"]`);
  ok(first.includes(NEWS[0].title) && first.includes(NEWS[0].body), "an entry has its title and its words", first);
  const moved = NEWS.find((e) => e.moved.length);
  const movedText = await b.text(`${BOX} [data-news="${moved.id}"] [data-moved]`);
  ok(/Where things moved/i.test(movedText) && moved.moved.every((m) => movedText.includes(m.was) && movedText.includes(m.now)),
    "an entry that moved things says where each went", movedText);
  const opens = NEWS.find((e) => e.open);
  ok(await b.evaluate(`document.querySelectorAll('${BOX} [data-news-open]').length`) === NEWS.filter((e) => e.open).length,
    "each entry with a place to see it has Open it, and only those");
  await b.click(`${BOX} [data-news="${opens.id}"] [data-news-open]`);
  await b.until(`location.hash.startsWith('#${opens.open}') && !document.querySelector('${BOX}')`, "the place", 10000).catch(() => {});
  ok((await b.evaluate("location.hash")).startsWith(`#${opens.open}`) && !(await b.evaluate(`!!document.querySelector('${BOX}')`)),
    "Open it goes to the place and the window closes", await b.evaluate("location.hash"));

  // An update: the Workroom has been used, then starts with two entries it has not told.
  await post("/api/chats", { prompt: "say hello" });
  await w.restart((home) => execFileSync("python3", ["-c",
    "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.executemany('DELETE FROM news_told WHERE id=?', [(i,) for i in sys.argv[2:]]); c.commit()",
    path.join(home, "workroom.db"), NEWS[0].id, NEWS[1].id]));
  const told = await newsNotices();
  ok(told.length === 1 && told[0].title === "What's new: 2 changes since you last looked" && told[0].read === false,
    "after an update, one notification tells what is new since the last start", JSON.stringify(told));
  await b.reload();
  await b.wait("#bell", 15000);
  await b.click("#bell");
  await b.wait("#notices [data-kind=news]", 10000);
  ok(/2 changes since you last looked/.test(await b.text("#notices [data-kind=news]")), "the bell lists it", await b.text("#notices [data-kind=news]"));
  const hash = await b.evaluate("location.hash");
  await b.click("#notices [data-kind=news] button");
  await b.wait(`${BOX} [data-news]`, 10000);
  await b.until("!document.querySelector('#notices')", "the list to close", 5000).catch(() => {});
  ok((await b.evaluate("location.hash")) === hash && !(await b.evaluate("!!document.querySelector('#notices')")),
    "the notification opens the What's new window where you are, and the list closes");
  let read = false;
  for (let i = 0; i < 50 && !read; i++) { read = (await newsNotices())[0]?.read === true; if (!read) await sleep(200); }
  ok(read, "and counts as read");
  await b.key("Escape");
  await sleep(300);

  // A tab that opened the window before an update reads the list again when it is opened again. The program before
  // the update is played by its answer: the list without its newest entry.
  const stopOld = await b.onLoad(`(() => {
    const real = window.fetch.bind(window); let first = true;
    window.fetch = async (u, o) => {
      const r = await real(u, o);
      if (!String(u).includes('/api/news') || !first) return r;
      first = false;
      const body = await r.json();
      return new Response(JSON.stringify({ ...body, entries: body.entries.slice(1) }), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  })()`);
  await b.reload();
  await b.wait("#bell", 15000);
  await openFromMenu(false);
  ok(!(await b.evaluate(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`)), "(the window first shows the list as the program before the update had it)");
  await b.key("Escape");
  await sleep(300);
  await openFromMenu(false);
  await b.until(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`, "the new entry", 10000).catch(() => {});
  ok(await b.evaluate(`!!document.querySelector('${BOX} [data-news="${NEWS[0].id}"]')`), "opened again, the window reads the list again and shows the newest entry");
  await b.key("Escape");
  await sleep(300);
  await stopOld();

  // ------------------------------------------------------------------------------ desktop and phone, light and dark
  for (const [size, wd, ht] of [["desktop", 1440, 900], ["phone", 390, 844]]) {
    for (const theme of ["light", "dark"]) {
      if (size === "phone") await b.viewport(wd, ht); else await b.viewport();
      await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
      await b.goto(`${w.url}#overview`);
      await b.reload();
      await sleep(800);
      await openFromMenu(size === "phone");
      ok(await b.evaluate("document.documentElement.classList.contains('dark')") === (theme === "dark"), `${size} ${theme}: the page is in the ${theme} look`);
      const ratio = await b.evaluate(CONTRAST);
      ok(ratio >= 7, `${size} ${theme}: an entry's title reads against the window (contrast ${ratio}:1)`, String(ratio));
      const box = await b.evaluate(`(() => { const r = document.querySelector('${BOX}').getBoundingClientRect(); return [r.left, r.right, r.top, r.bottom, innerWidth, innerHeight]; })()`);
      ok(box[0] >= -1 && box[1] <= box[4] + 1 && box[2] >= -1 && box[3] <= box[5] + 1, `${size} ${theme}: the window is inside the screen`, JSON.stringify(box));
      ok(await b.evaluate(`[...document.querySelectorAll('${BOX} *')].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)`), `${size} ${theme}: nothing in it is pushed out sideways`);
      // The last entry can be reached: the list scrolls inside the window when it is taller.
      await b.evaluate(`document.querySelector('${BOX} [data-news]:last-child').scrollIntoView()`);
      await sleep(200);
      const last = await b.evaluate(`(() => { const r = document.querySelector('${BOX} [data-news]:last-child h3').getBoundingClientRect(); return [r.top, r.bottom, innerHeight]; })()`);
      ok(last[0] >= 0 && last[1] <= last[2], `${size} ${theme}: the oldest entry can be scrolled to`, JSON.stringify(last));
      await b.evaluate(`document.querySelector('${BOX} [data-news]').parentElement.parentElement.scrollTop = 0`);
      await sleep(200);
      await w.shot?.(`whatsnew-${size}-${theme}.png`);
      await b.key("Escape");
      await sleep(300);
    }
  }
} catch (e) { await w.done(e); }
await w.done();
