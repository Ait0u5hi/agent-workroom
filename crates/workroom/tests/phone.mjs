// The page on phones, tapped as a finger taps it: every tab, nav button, sheet and menu, in Chromium and in WebKit
// (Safari's engine), at the sizes of a small iPhone, a common iPhone and an Android phone. page.mjs checks what the
// page does; this checks that each control answers a real tap where a person's finger lands (a label inside a button,
// a bar over a button), that nothing runs off the side, and that the page's rules refuse nothing it needs.
//   node phone.mjs WORKROOM        exit 0 = every check held
// Uses Playwright from crates/workroom/web-app. Chromium: Playwright's own, else PLAYWRIGHT_CHROMIUM_EXECUTABLE, else
// one on the PATH. WebKit: Playwright's own (npx playwright install webkit); without it, said and skipped, but not in CI.
import { createRequire } from "node:module";
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const require = createRequire(path.join(import.meta.dirname, "../web-app/package.json"));
let pw;
try { pw = require("playwright"); } catch {
  console.log("phone: NOT RUN, Playwright is not installed: cd crates/workroom/web-app && npm ci");
  process.exit(process.env.CI ? 1 : 0);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const [bin] = process.argv.slice(2);

const base = fs.mkdtempSync("/var/tmp/workroom-phone-");
const repo = `${base}/repo`; fs.mkdirSync(repo);
const g = (...a) => execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", ...a]).toString();
g("init", "-q", "-b", "main"); fs.writeFileSync(`${repo}/README.md`, "# x\n"); g("add", "-A"); g("commit", "-q", "-m", "first");
const server = spawn(path.resolve(bin), ["start", "--home", `${base}/data`, "--port", "0"], { env: { ...process.env, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py"), WORKROOM_AGENT_LOGIN_FILE: "none", WORKROOM_AGENT_EGRESS: "", WORKROOM_CONFIG: `${base}/settings.toml` } });
let out = "";
server.stdout.on("data", (d) => (out += d)); server.stderr.on("data", (d) => (out += d));
let checks = 0, bad = 0;
const ok = (c, what, detail = "") => { checks++; console.log(`${c ? "ok    " : "FAILED"} ${what} ${c ? "" : `[${detail}]`}`); if (!c) bad++; };

async function launch(name) {
  const type = pw[name];
  try { return await type.launch(); } catch (first) {
    if (name !== "chromium") throw first;
    const exe = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE
      ?? ["chromium", "chromium-browser", "google-chrome"].map((b) => (process.env.PATH ?? "").split(":").map((d) => path.join(d, b)).find((p) => fs.existsSync(p))).find(Boolean);
    if (!exe) throw first;
    return type.launch({ executablePath: exe });
  }
}

// The phones: [name, Playwright's description of it].
const PHONES = [["small iPhone", "iPhone SE"], ["iPhone", "iPhone 15"], ["Android", "Pixel 7"]];

try {
  for (let i = 0; i < 100 && !/is at (\S+)/.test(out); i++) await sleep(100);
  const url = out.match(/is at (\S+)/)?.[1];
  if (!url) throw new Error(`the program did not start: ${out}`);
  // What the page needs to show a task: "Before you start" accepted, a project, a task that has run.
  const post = (p, body) => fetch(new URL(p, url), { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body ?? {}) }).then(async (r) => { if (!r.ok) throw new Error(`${p}: ${r.status} ${await r.text()}`); return r.json(); });
  const get = (p) => fetch(new URL(p, url)).then((r) => r.json());
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const project = await post("/api/projects", { path: repo, start_tracking: false });
  const task = await post("/api/tasks", { project_id: project.id ?? 1, title: "Read the README", prompt: "say The README has one line." });
  await post(`/api/tasks/${task.id}/start`);
  for (let i = 0; i < 400; i++) { const v = await get(`/api/tasks/${task.id}`); if (v.turns?.length && v.turns[0].state !== "running") break; await sleep(100); }

  for (const engine of ["chromium", "webkit"]) {
    let browser;
    try { browser = await launch(engine); } catch (e) {
      const why = String(e.message).split("\n")[0];
      if (process.env.CI) { ok(false, `${engine} starts`, why); continue; }
      console.log(`phone: NOT RUN in ${engine}: it is not installed here (${why})`); continue;
    }
    for (const [size, device] of PHONES) {
      const at = `${engine}, ${size}`;
      const ctx = await browser.newContext({ ...pw.devices[device] });
      await ctx.addInitScript(() => { try { localStorage.setItem("workroom.setup", "done"); } catch { /* private */ } });
      const page = await ctx.newPage();
      const problems = [];
      page.on("pageerror", (e) => problems.push(`error: ${e.message}`));
      // Safari does not know the viewport's interactive-widget key (it is for Chrome on Android) and says so as an
      // error; that one line is expected. Every other error, and every refusal by the page's rules, counts.
      const known = /^Viewport argument key "interactive-widget" not recognized and ignored\.$/;
      page.on("console", (m) => { if ((m.type() === "error" && !known.test(m.text())) || /Content Security Policy|Refused to/.test(m.text())) problems.push(`${m.type()}: ${m.text()}`); });
      const shown = (css) => page.locator(css).first().isVisible();
      const hidden = (css) => page.evaluate((c) => { const e = document.querySelector(c); return !e || e.hidden || e.offsetParent === null; }, css);
      const tap = async (css) => { await page.locator(css).first().tap({ timeout: 5000 }); await sleep(250); };
      // Nothing runs off the side: the page and its frame are as wide as the screen.
      const fits = () => page.evaluate(() => { const w = innerWidth; const app = document.querySelector("#app"); return document.scrollingElement.scrollWidth <= w && (!app || app.scrollWidth <= w); });
      const sideways = async (where) => ok(await fits(), `${at}: nothing runs off the side on ${where}`, await page.evaluate(() => `${document.scrollingElement.scrollWidth} > ${innerWidth}`));

      await page.goto(`${url}#needs`);
      await page.waitForSelector("#tabbar button[data-view=needs].on", { timeout: 20000 });
      ok(await shown("#tabbar"), `${at}: the tab bar shows`);
      for (const view of ["overview", "tasks", "needs"]) {
        await tap(`#tabbar [data-view=${view}]`);
        const there = await page.evaluate((v) => location.hash === `#${v}` && !document.querySelector(`#view-${v}`)?.hidden, view);
        ok(there, `${at}: tapping ${view} in the tab bar opens it`, await page.evaluate(() => location.hash));
        await sideways(view);
      }
      // More opens the side column as a sheet; Record and Sandbox are in its corner menu, Settings beside it.
      const SHEET = "[data-slot=sidebar][data-mobile=true]";
      await tap("#tab-more");
      ok(await shown(SHEET), `${at}: tapping More opens the side column as a sheet`);
      for (const view of ["record", "sandbox"]) {
        // The sheet's backdrop fades out after it closes; wait for it, as a person would.
        await page.waitForSelector("[data-slot=sheet-overlay]", { state: "detached", timeout: 5000 }).catch(() => {});
        if (!(await shown(SHEET))) await tap("#tab-more");
        await tap(`${SHEET} #corner-more`);
        await tap(`[data-slot=dropdown-menu-content] [data-view=${view}]`);
        ok(await page.evaluate((v) => location.hash === `#${v}` && !document.querySelector(`#view-${v}`)?.hidden, view), `${at}: tapping ${view} in More opens it`, await page.evaluate(() => location.hash));
        await sideways(view);
      }
      await page.waitForSelector("[data-slot=sheet-overlay]", { state: "detached", timeout: 5000 }).catch(() => {});
      await tap("#tab-more"); await tap(`${SHEET} #settings-open`);
      ok(await shown("#settings"), `${at}: Settings opens from More`);
      await tap("#settings-close");
      ok(await hidden("#settings"), `${at}: Settings closes`);
      if (!(await page.locator("#tab-new").isDisabled())) {
        await tap("#tab-new");
        ok(await shown("#task-dialog"), `${at}: tapping New task opens its dialog`);
        await sideways("the new task dialog");
        // Its choices are the page's one menu: it opens on a tap, inside the screen, and Escape closes the menu only.
        await tap("#task-mode button");
        const box = await page.locator("[data-slot=popover-content]").boundingBox().catch(() => null);
        ok(!!box && box.x >= 0 && box.x + box.width <= page.viewportSize().width, `${at}: tapping a choice in New task opens its menu inside the screen`, JSON.stringify(box));
        await page.keyboard.press("Escape"); await sleep(300);
        ok(!(await shown("[data-slot=popover-content]")) && await shown("#task-dialog"), `${at}: Escape closes that menu and leaves the dialog open`);
        await tap("#task-cancel");
        ok(await hidden("#task-dialog"), `${at}: the new task dialog closes`);
      }

      // The task: its tabs, Info, and the reply box's menus.
      await page.evaluate((id) => { location.hash = `task-${id}`; }, task.id);
      await page.waitForSelector("#task:not([hidden]) #composer [contenteditable]", { timeout: 20000 });
      for (const [tab, pane] of [["changes", "changes"], ["record", "record"], ["session", "session"]]) {
        await tap(`#tabs [data-tab=${tab}]`);
        ok(await page.evaluate((p) => !document.querySelector(`#pane-${p}`).hidden && document.querySelector(`#tabs [data-tab=${p}]`).classList.contains("on"), pane), `${at}: tapping the task's ${tab} tab opens it`);
        await sideways(`the task's ${tab} tab`);
      }
      if (await shown("#t-info")) {
        await tap("#t-info");
        ok(await page.evaluate(() => document.querySelector("#task").classList.contains("info-open")), `${at}: tapping Info opens the task's details`);
        await tap("#details-close");
        ok(await page.evaluate(() => !document.querySelector("#task").classList.contains("info-open")), `${at}: the details close`);
      }
      for (const menu of ["#cm-mode", "#cm-model", "#cm-effort", "#cm-plus"]) {
        if (!(await shown(menu))) continue;
        await tap(menu);
        const open = await page.locator("#cm-menu").isVisible().catch(() => false);
        ok(open, `${at}: tapping ${menu.slice(4)} opens its menu`);
        // The menu fades out (180 ms) before it goes, and a slow engine on a busy runner takes longer: wait for it.
        await page.keyboard.press("Escape");
        const closed = await page.locator("#cm-menu").waitFor({ state: "hidden", timeout: 3000 }).then(() => true, () => false);
        ok(closed, `${at}: the ${menu.slice(4)} menu closes`);
      }
      ok(problems.length === 0, `${at}: no page errors and nothing refused by the page's rules`, problems.slice(0, 5).join(" | "));
      await ctx.close();
    }
    await browser.close();
  }
} catch (e) {
  ok(false, "the phone checks ran to the end", e.stack ?? String(e));
} finally {
  server.kill();
  try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* busy */ }
}
console.log(`phone: ${checks - bad} of ${checks} checks held`);
process.exit(bad ? 1 : 0);
