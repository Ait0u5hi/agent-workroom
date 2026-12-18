// Drives the page in an installed Chromium or Chrome, headless, over the DevTools Protocol, with only what Node 22
// provides. It clicks the page's buttons, types into its fields and reads its text.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Put in each page before its own scripts: counts the page's calls to the server still under way (to the end of
// reading the answer) and every change to the document, so a check can wait for the page to have settled instead of
// for a fixed time.
const WATCH = `(() => {
  if (window.__settle) return;
  const w = window.__settle = { calls: 0, changes: 0 };
  const counted = (p) => { w.calls++; p.then(() => w.calls--, () => w.calls--); return p; };
  const fetch = window.fetch;
  window.fetch = function (...a) { return counted(fetch.apply(this, a)); };
  for (const read of ["json", "text", "blob", "arrayBuffer"]) {
    const own = Response.prototype[read];
    Response.prototype[read] = function (...a) { return counted(own.apply(this, a)); };
  }
  new MutationObserver(() => { w.changes++; }).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
})()`;

// Resolves once the page has settled: no call to the server under way, no animation that ends still running, and
// the document unchanged over two frames in a row; true then, false when ms passed first. A frame that does not
// come (a page out of view gets none) is taken as come after 50 ms.
const SETTLED = (ms) => `new Promise((done) => {
  const w = window.__settle, end = performance.now() + ${ms};
  let quiet = 0, seen = w?.changes;
  const busy = () => w?.calls > 0 || document.getAnimations().some((a) => a.playState === "running" && a.effect?.getComputedTiming().endTime !== Infinity);
  const frame = () => {
    if (w?.changes === seen && !busy()) quiet++; else { quiet = 0; seen = w?.changes; }
    if (quiet >= 2 || performance.now() > end) return done(quiet >= 2);
    let gone = false;
    const once = () => { if (!gone) { gone = true; frame(); } };
    requestAnimationFrame(once); setTimeout(once, 50);
  };
  frame();
})`;

// The Chromium or Chrome on the PATH, as a whole path, or undefined. Every check that drives a browser looks in this order.
export const browser = () => ["chromium-browser", "chromium", "google-chrome"]
  .map((b) => (process.env.PATH ?? "").split(":").map((d) => path.join(d, b)).find((f) => fs.existsSync(f))).find(Boolean);

// A browser that has not started in 20 s is started once more, with a new profile: on a busy machine (checks run side by
// side) the first start now and then never gets as far as listening. `args` are more of the browser's own switches (a
// name mapped to this machine: pages-plain-http.mjs).
export async function openBrowser(profileParent, args = []) {
  try {
    return await openBrowserOnce(profileParent, args);
  } catch (e) {
    if (e.message !== "Chromium did not start") throw e;
    console.log("note   Chromium did not start in 20 s; starting it once more");
    return await openBrowserOnce(profileParent, args);
  }
}

async function openBrowserOnce(profileParent, args) {
  fs.mkdirSync(profileParent, { recursive: true });
  const profile = fs.mkdtempSync(path.join(profileParent, "chromium-"));
  const bin = browser();
  if (!bin) throw new Error("no Chromium found on this machine; cannot show the page");
  // --password-store=basic: without it the browser can wait a long time for the desktop's keyring.
  const child = spawn(bin, ["--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--no-proxy-server", "--disable-background-networking", "--disable-component-update", "--disable-sync", "--disable-default-apps", "--disable-extensions", "--password-store=basic", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1440,1000", ...args, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  let port = 0;
  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (d) => { const m = d.match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)\//); if (m) port = Number(m[1]); });
  const cleanup = () => { try { child.kill("SIGKILL"); } catch { /* gone */ } try { fs.rmSync(profile, { recursive: true, force: true }); } catch { /* busy */ } };
  process.on("exit", cleanup);
  for (let i = 0; i < 200 && !port; i++) {
    await sleep(100);
    try { port = Number(fs.readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0]) || port; } catch { /* not yet */ }
  }
  if (!port) { cleanup(); throw new Error("Chromium did not start"); }
  let target;
  for (let i = 0; i < 80 && !target; i++) {
    try { target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page"); } catch { /* not yet */ }
    if (!target) await sleep(100);
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r, { once: true }));
  let nextId = 1;
  const waiting = new Map();
  const errors = [];
  // Who waits for an event of the browser's own (`next`), by its method.
  const heard = new Set();
  ws.addEventListener("message", (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id); }
    if (msg.method) for (const h of heard) h(msg);
    if (msg.method === "Runtime.exceptionThrown") errors.push(msg.params.exceptionDetails?.exception?.description ?? msg.params.exceptionDetails?.text ?? "page error");
    if (msg.method === "Log.entryAdded" && msg.params.entry.source === "security") errors.push(msg.params.entry.text);
    // The page asks with its own dialogs, never the browser's: one that opens anyway is dismissed and counts as an error.
    if (msg.method === "Page.javascriptDialogOpening") { errors.push(`the page opened the browser's own ${msg.params.type} dialog: ${msg.params.message}`); void send("Page.handleJavaScriptDialog", { accept: false }); }
  });
  function send(method, params = {}) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { waiting.delete(id); reject(new Error(`the browser did not answer ${method} in 90s`)); }, 90000);
      waiting.set(id, (msg) => { clearTimeout(timer); msg.error ? reject(new Error(msg.error.message)) : resolve(msg.result); });
      ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async function evaluate(expression) {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  }
  async function until(expression, what, ms = 20000) {
    const end = Date.now() + ms;
    while (Date.now() < end) { if (await evaluate(expression).catch(() => false)) return; await sleep(50); }
    throw new Error(`page: timed out waiting for ${what}`);
  }
  // Waits for the page to settle (SETTLED), at most `ms`; says whether it did. What a check reads next is then what
  // the page shows after the action, not halfway through it.
  const settle = (ms = 3000) => evaluate(SETTLED(ms)).catch(() => false);
  const q = (css) => JSON.stringify(css);
  // A press of the mouse where the element `find` (an expression) is, once it holds still and nothing lies on it.
  async function tapAt(find, what, ms) {
    await until(`(() => { const e = ${find}; return !!e && !e.hidden && !e.disabled && e.getClientRects().length > 0; })()`, `${what} to be there to tap`, ms);
    // Pressed where the control is now and nothing lies on it: a strip that comes or goes (a note at the foot of the
    // frame) moves what is above it, and a press aimed before that lands beside the control.
    const at = `(() => { const e = ${find}; if (!e) return null; const r = e.getBoundingClientRect();
      const x = r.left + r.width / 2, y = r.top + r.height / 2, top = document.elementFromPoint(x, y);
      return top && (top === e || e.contains(top)) ? { x, y } : null; })()`;
    let x, y;
    for (let i = 0; ; i++) {
      await settle();
      const one = await evaluate(at);
      // The same place a frame later: it holds still.
      const two = await evaluate(`new Promise((r) => requestAnimationFrame(() => r(${at})))`);
      if (one && two && one.x === two.x && one.y === two.y) { ({ x, y } = two); break; }
      if (i >= 50) throw new Error(`${what} did not hold still, uncovered, to be tapped`);
    }
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
    await settle();
  }
  await send("Page.enable"); await send("Runtime.enable"); await send("Log.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", { source: WATCH });
  return {
    errors, evaluate, until, settle,
    // A command of the DevTools Protocol, for what the helpers here do not do (answering a file chooser).
    send,
    // Every event of the browser's own, to `h`, until the function this returns is called (answering paused requests).
    listen(h) { heard.add(h); return () => heard.delete(h); },
    // The next event of the browser's own with this method (such as "Page.fileChooserOpened"), as its params. Ask for
    // it before doing what sends it.
    next(method, ms = 10000) {
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => { heard.delete(h); reject(new Error(`page: the browser did not send ${method} in ${ms / 1000}s`)); }, ms);
        const h = (msg) => { if (msg.method === method) { clearTimeout(timer); heard.delete(h); resolve(msg.params); } };
        heard.add(h);
      });
    },
    async goto(url) { await send("Page.navigate", { url }); await until("document.readyState === 'complete' && !!document.querySelector('#project-add')", "the page to load", 60000); },
    // Loads the page again from the server, at the address it is at; the old document is marked so it is not taken for the new.
    async reload() { await evaluate("window.__beforeReload = true"); await send("Page.reload", {}); await until("!window.__beforeReload && document.readyState === 'complete' && !!document.querySelector('#project-add')", "the page to load again", 60000); },
    wait: (css, ms) => until(`!!document.querySelector(${q(css)})`, css, ms),
    gone: (css, ms) => until(`!document.querySelector(${q(css)})`, `${css} to go away`, ms),
    visible: (css) => evaluate(`(() => { const e = document.querySelector(${q(css)}); return !!e && !e.hidden && e.offsetParent !== null; })()`),
    async click(css, ms) { await until(`(() => { const e = document.querySelector(${q(css)}); return !!e && !e.hidden && !e.disabled; })()`, `${css} to be there to click`, ms); await evaluate(`document.querySelector(${q(css)}).click()`); await settle(); },
    // The value goes in through the field's own setter, as typing puts it there, so a page that keeps the field's value
    // itself (React) sees the change.
    async type(css, text) { await until(`!!document.querySelector(${q(css)})`, css); await evaluate(`(() => { const el = document.querySelector(${q(css)}); el.focus(); Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, ${JSON.stringify(text)}); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); })()`); },
    // A press of the mouse as a person makes it, for controls that answer the pointer and not a bare click (the reply
    // box's menus open on the press).
    tap: (css, ms) => tapAt(`document.querySelector(${q(css)})`, css, ms),
    // The same press, on the first of `css` whose words hold `words`: what a person looks for in a menu.
    tapWords: (css, words, ms) => tapAt(`[...document.querySelectorAll(${q(css)})].find((e) => e.innerText.includes(${q(words)}))`, `${words} in ${css}`, ms),
    // The pointer moved to a place of the window and left there, pressing nothing: where it rests when something
    // comes in under it.
    async point(x, y) { await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y, button: "none", buttons: 0 }); await settle(); },
    // A drag with the mouse as a person makes it: pressed on the middle of `css`, moved in steps to the middle of `to`
    // (a selector) or by { dx, dy }, and let go there. For parts that follow the pointer (a board's cards, a graph's
    // boxes), which a bare click event does not move.
    async drag(css, to, steps = 12) {
      const mid = (sel) => evaluate(`(() => { const e = document.querySelector(${q(sel)}); if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
      await until(`!!document.querySelector(${q(css)})`, `${css} to be there to drag`);
      const from = await mid(css);
      const end = typeof to === "string" ? await mid(to) : { x: from.x + to.dx, y: from.y + to.dy };
      if (!end) throw new Error(`page: there is no ${to} to drag to`);
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x, y: from.y, button: "none", buttons: 0 });
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x: from.x, y: from.y, button: "left", buttons: 1, clickCount: 1 });
      for (let i = 1; i <= steps; i++) {
        await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x + ((end.x - from.x) * i) / steps, y: from.y + ((end.y - from.y) * i) / steps, button: "left", buttons: 1 });
        // A frame's time between moves, as a hand moves: a drag that follows the pointer reads it once a frame.
        await sleep(16);
      }
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x: end.x, y: end.y, button: "left", buttons: 0, clickCount: 1 });
      await settle();
    },
    // Typing into a field the browser edits itself (the reply box): what is there is replaced by the words, typed as
    // a keyboard would, so the box's own / and @ lists open.
    async write(css, text) {
      await until(`!!document.querySelector(${q(css)})`, css);
      await evaluate(`(() => { const el = document.querySelector(${q(css)}); el.focus(); getSelection().selectAllChildren(el); })()`);
      await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 });
      for (const ch of text) await send("Input.insertText", { text: ch });
      await settle();
    },
    async key(key, code = key, keyCode = { Enter: 13, Escape: 27, ArrowDown: 40, ArrowUp: 38, Tab: 9 }[key] ?? 0) {
      await send("Input.dispatchKeyEvent", { type: "keyDown", key, code, windowsVirtualKeyCode: keyCode, ...(key === "Enter" ? { text: "\r" } : {}) });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: keyCode });
      await settle();
    },
    text: (css) => evaluate(`[...document.querySelectorAll(${q(css)})].map((e) => e.innerText.trim()).join('\\n')`),
    async shot(file) { fs.mkdirSync(path.dirname(path.resolve(file)), { recursive: true }); const r = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(file, Buffer.from(r.data, "base64")); return file; },
    // A narrower window, as a phone has; with no size, the window as it was opened.
    // A window of that size, a phone's unless mobile is false; with none, the browser's own again.
    async viewport(width, height, mobile = true) { await send(width ? "Emulation.setDeviceMetricsOverride" : "Emulation.clearDeviceMetricsOverride", width ? { width, height, deviceScaleFactor: 1, mobile } : {}); await settle(); },
    // The person's settings the page reads from the browser, such as [{ name: "prefers-reduced-motion", value: "reduce" }];
    // with none, the browser's own again.
    media: (features = []) => send("Emulation.setEmulatedMedia", { features }),
    // A script run in each page loaded from now on, before the page's own (to hold back an answer the page asks for
    // as it starts); the function returned stops it for the pages loaded after.
    async onLoad(source) {
      const { identifier } = await send("Page.addScriptToEvaluateOnNewDocument", { source });
      return () => send("Page.removeScriptToEvaluateOnNewDocument", { identifier });
    },
    // The browser's own time zone, such as "Pacific/Kiritimati"; with none, the machine's again.
    timezone: (id = "") => send("Emulation.setTimezoneOverride", { timezoneId: id }),
    // At most a second for the browser to close by itself; it is killed after.
    async close() { try { await Promise.race([send("Browser.close"), sleep(1000)]); } catch { /* closing */ } ws.close(); cleanup(); },
  };
}
