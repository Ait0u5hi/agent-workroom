// Drives the page in an installed Chromium or Chrome, headless, over the DevTools Protocol, with only what Node 22
// provides. It clicks the page's buttons, types into its fields and reads its text.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export const browser = () => ["chromium-browser", "chromium", "google-chrome"].find((b) => (process.env.PATH ?? "").split(":").some((d) => fs.existsSync(path.join(d, b))));

export async function openBrowser(profileParent) {
  fs.mkdirSync(profileParent, { recursive: true });
  const profile = fs.mkdtempSync(path.join(profileParent, "chromium-"));
  const bin = browser();
  if (!bin) throw new Error("no Chromium found on this machine; cannot show the page");
  // --password-store=basic: without it the browser can wait a long time for the desktop's keyring.
  const child = spawn(bin, ["--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--no-proxy-server", "--disable-background-networking", "--disable-component-update", "--disable-sync", "--disable-default-apps", "--disable-extensions", "--password-store=basic", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1440,1000", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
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
  ws.addEventListener("message", (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) { waiting.get(msg.id)(msg); waiting.delete(msg.id); }
    if (msg.method === "Runtime.exceptionThrown") errors.push(msg.params.exceptionDetails?.exception?.description ?? msg.params.exceptionDetails?.text ?? "page error");
    if (msg.method === "Log.entryAdded" && msg.params.entry.source === "security") errors.push(msg.params.entry.text);
    if (msg.method === "Page.javascriptDialogOpening") void send("Page.handleJavaScriptDialog", { accept: true });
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
    while (Date.now() < end) { if (await evaluate(expression).catch(() => false)) return; await sleep(100); }
    throw new Error(`page: timed out waiting for ${what}`);
  }
  const q = (css) => JSON.stringify(css);
  await send("Page.enable"); await send("Runtime.enable"); await send("Log.enable");
  return {
    errors, evaluate, until,
    async goto(url) { await send("Page.navigate", { url }); await until("document.readyState === 'complete' && !!document.querySelector('#project-add')", "the page to load", 60000); },
    wait: (css, ms) => until(`!!document.querySelector(${q(css)})`, css, ms),
    gone: (css, ms) => until(`!document.querySelector(${q(css)})`, `${css} to go away`, ms),
    visible: (css) => evaluate(`(() => { const e = document.querySelector(${q(css)}); return !!e && !e.hidden && e.offsetParent !== null; })()`),
    async click(css, ms) { await until(`(() => { const e = document.querySelector(${q(css)}); return !!e && !e.hidden && !e.disabled; })()`, `${css} to be there to click`, ms); await evaluate(`document.querySelector(${q(css)}).click()`); await sleep(200); },
    async type(css, text) { await until(`!!document.querySelector(${q(css)})`, css); await evaluate(`(() => { const el = document.querySelector(${q(css)}); el.focus(); el.value = ${JSON.stringify(text)}; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); })()`); },
    text: (css) => evaluate(`[...document.querySelectorAll(${q(css)})].map((e) => e.innerText.trim()).join('\\n')`),
    async shot(file) { fs.mkdirSync(path.dirname(path.resolve(file)), { recursive: true }); const r = await send("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(file, Buffer.from(r.data, "base64")); return file; },
    // A narrower window, as a phone has; with no size, the window as it was opened.
    async viewport(width, height) { await send(width ? "Emulation.setDeviceMetricsOverride" : "Emulation.clearDeviceMetricsOverride", width ? { width, height, deviceScaleFactor: 1, mobile: true } : {}); await sleep(200); },
    async close() { try { await Promise.race([send("Browser.close"), sleep(1000)]); } catch { /* closing */ } ws.close(); cleanup(); },
  };
}
