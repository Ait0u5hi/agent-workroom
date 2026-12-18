// What the checks of the kit pages share (tests/pages-*.mjs): a Workroom with the stand-in agent, "Before you start"
// accepted, one project; a browser; and the count of checks. Each pages-*.mjs file is one page's checks, run by
// `make test-page` after page.mjs, so pages built side by side do not edit the same file.
//   const w = await startWorkroom("accounts"); ... w.ok(cond, "what holds", detail); ... await w.done();
import { browser, openBrowser, sleep } from "./browser.mjs";
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export { sleep };

// A git command on a throwaway repository, as flowlib.git runs one: the settings of whoever runs the checks (signing,
// hooks, a template) are not read, and the author is fixed.
export const git = (cwd, ...args) => execFileSync("git", ["-C", cwd, ...args], {
  env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.invalid",
    GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.invalid" },
}).toString();

// A Workroom with the stand-in agent, and no browser: a throwaway repository (a README and `files`, one commit), the
// program (argv[2]) started on a free port with a data folder and a settings file of its own, and, unless `accept` is
// false, "Before you start" accepted and the repository added as a project. page.mjs and phone.mjs start from here;
// startWorkroom adds the browser.
export async function bootWorkroom(name, { files = {}, accept = true } = {}) {
  const bin = process.argv[2];
  // Not under /tmp, which the sandbox replaces.
  const base = fs.mkdtempSync(`/var/tmp/workroom-${name}-`);
  const repo = `${base}/repo`; fs.mkdirSync(repo);
  git(repo, "init", "-q", "-b", "main");
  for (const [file, text] of Object.entries({ "README.md": "# x\n", ...files })) fs.writeFileSync(`${repo}/${file}`, text);
  git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "first");
  const env = { ...process.env, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py"), WORKROOM_AGENT_LOGIN_FILE: "none",
    WORKROOM_AGENT_EGRESS: "", WORKROOM_CONFIG: `${base}/settings.toml` };
  let server, out = "", checks = 0, bad = 0;
  // However the check ends (a start that timed out, a refused call, an error nothing caught), the program is stopped
  // and its folder removed: nothing is left running or behind in /var/tmp. `stop` does the same on the way out.
  const leave = () => { try { server?.kill("SIGTERM"); } catch { /* gone */ } try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* busy */ } };
  process.on("exit", leave);
  // Starts the program; a restart takes the same port, so the page and the calls below keep their address.
  const launch = async (port) => {
    const from = out.length;
    server = spawn(path.resolve(bin), ["start", "--home", `${base}/data`, "--port", String(port)], { env });
    server.stdout.on("data", (d) => (out += d)); server.stderr.on("data", (d) => (out += d));
    for (let i = 0; i < 100 && !/is at (\S+)/.test(out.slice(from)); i++) await sleep(100);
    return out.slice(from).match(/is at (\S+)/)?.[1];
  };
  const ok = (c, what, detail = "") => { checks++; console.log(`${c ? "ok    " : "FAILED"} ${what} ${c ? "" : `[${detail}]`}`); if (!c) bad++; };
  const url = await launch(0);
  if (!url) { console.log(`${name}: the program did not start: ${out}`); leave(); process.exit(1); }
  const call = async (method, p, body) => {
    const r = await fetch(new URL(p, url), { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(`${method} ${p}: ${r.status} ${JSON.stringify(data)}`);
    return data;
  };
  const get = (p) => call("GET", p), post = (p, body) => call("POST", p, body);
  let project;
  if (accept) {
    try {
      await post("/api/consent", { hash: (await get("/api/consent")).hash });
      project = await post("/api/projects", { path: repo, start_tracking: false });
    } catch (e) { leave(); throw e; }
  }
  return {
    bin, url, base, repo, env, project, ok, get, post, out: () => out,
    get server() { return server; },
    // Stops the program, runs `between` (on the stopped home: `${base}/data`), and starts it again at the same address.
    async restart(between) {
      const gone = new Promise((r) => server.once("exit", r));
      server.kill("SIGTERM"); await gone;
      if (between) await between(`${base}/data`);
      if ((await launch(new URL(url).port)) !== url) throw new Error(`the program did not start again: ${out.slice(-500)}`);
    },
    // Stops the program and removes its folder.
    async stop() {
      const gone = server.exitCode === null && server.signalCode === null ? new Promise((r) => server.once("exit", r)) : null;
      server.kill("SIGTERM");
      // Its end, or at most 5 s: the folder goes either way.
      await Promise.race([gone, sleep(5000)]);
      try { fs.rmSync(base, { recursive: true, force: true }); } catch { /* busy */ }
    },
    // Prints the count, and ends the process with an exit that says whether every check held.
    end() { console.log(`${name}: ${checks - bad} of ${checks} checks held`); process.exit(bad ? 1 : 0); },
  };
}

// Asks `fn` until it gives something true, and returns that; an error it throws counts as not yet. After `ms`, throws.
export async function waitFor(fn, what, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}

// Nothing runs off the side: the page and its frame are no wider than the window. An expression, for this program's
// browser (b.evaluate) and for Playwright's (page.evaluate) alike.
export const FITS = "document.scrollingElement.scrollWidth <= innerWidth && (document.querySelector('#app')?.scrollWidth ?? 0) <= innerWidth";

const DIALOG_BUTTONS = "[data-slot=dialog-content] button, [data-slot=alert-dialog-content] button";
export const MENU_ITEM = "[data-slot=popover-content] [data-slot=command-item]";

// What the checks do on the page with the design kit's parts, in browser `b` (startWorkroom gives them with its own).
export function kit(b) {
  const q = JSON.stringify;
  // Presses the first of `css` whose words are `words` (by default a button of the open dialog), once it is there.
  const press = async (words, css = DIALOG_BUTTONS) => {
    const find = `[...document.querySelectorAll(${q(css)})].find((e) => e.innerText.trim() === ${q(words)})`;
    await b.until(`!!${find}`, `${words} to be there`);
    await b.evaluate(`${find}.click()`);
    await b.settle();
  };
  // Chooses the item with these words (or these words and "(default)") in the open menu (the kit's Picker), and waits
  // for the menu to close.
  const choose = async (words) => {
    const find = `[...document.querySelectorAll(${q(MENU_ITEM)})].find((e) => ${q([words, `${words} (default)`])}.includes(e.innerText.split('\\n')[0].trim()))`;
    await b.until(`!!${find}`, `${words} in the menu`);
    await b.evaluate(`${find}.click()`);
    await b.gone("[data-slot=popover-content]", 5000);
  };
  return {
    press, choose,
    // A Picker driven as a person does: the button in `css`, then the item with these words.
    async pick(css, words) { await b.click(`${css} button`); await choose(words); },
    // Presses the button of the confirm dialog that says these words.
    answer: (words) => press(words, "[data-slot=alert-dialog-content] button"),
    dialogText: () => b.text("[data-slot=dialog-content]"),
    noDialog: () => b.until("!document.querySelector('[data-slot=dialog-content]')", "the dialog to close"),
    fits: () => b.evaluate(FITS),
    // Puts a picture on the browser's clipboard as a screenshot tool does (Win Shift S, Cmd Ctrl Shift 4): written from
    // the page it is on, which must be a secure one (127.0.0.1 is), with the clipboard allowed for it.
    async copyPicture(width = 120, height = 80) {
      await b.send("Emulation.setFocusEmulationEnabled", { enabled: true });
      await b.send("Browser.grantPermissions", { origin: await b.evaluate("location.origin"), permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });
      const said = await b.evaluate(`(async () => {
        const c = document.createElement('canvas'); c.width = ${width}; c.height = ${height};
        const x = c.getContext('2d'); x.fillStyle = '#d33'; x.fillRect(0, 0, c.width, c.height); x.fillStyle = '#fff'; x.fillRect(10, 10, 40, 20);
        const png = await new Promise((r) => c.toBlob(r, 'image/png'));
        try { await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]); return 'copied'; } catch (e) { return String(e); }
      })()`);
      if (said !== "copied") throw new Error(`the picture could not be put on the clipboard: ${said}`);
    },
    // Ctrl V, as a person presses it, where the focus is: the browser pastes what its clipboard holds.
    async pressPaste() {
      await b.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "v", code: "KeyV", windowsVirtualKeyCode: 86, modifiers: 2, commands: ["paste"] });
      await b.send("Input.dispatchKeyEvent", { type: "keyUp", key: "v", code: "KeyV", windowsVirtualKeyCode: 86, modifiers: 2 });
    },
  };
}

// `browserArgs`: more switches for the browser (openBrowser), or a function of the program's folder that gives them,
// for switches that name what the program made at its start.
export async function startWorkroom(name, { browserArgs = [] } = {}) {
  if (!browser()) {
    console.log(`${name}: NOT RUN, there is no Chromium or Chrome on this machine`);
    process.exit(process.env.CI ? 1 : 0);
  }
  const pictures = process.argv[3];
  const w = await bootWorkroom(name);
  const { url, base, ok } = w;
  let b;
  try {
    b = await openBrowser(`${base}/chrome`, typeof browserArgs === "function" ? browserArgs(base) : browserArgs);
    // The first-run steps are done in this browser.
    await b.goto(url);
    await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  } catch (e) { await b?.close(); await w.stop(); throw e; }
  return {
    ...w, b, ...kit(b),
    // After the spread, so that it reads the program of now, after a restart too.
    get server() { return w.server; },
    shot: (file) => (pictures ? b.shot(path.join(pictures, file)) : null),
    // Opens a view by its address, freshly loaded, and waits for its section.
    async open(view) { await b.goto(`${url}#${view}`); await b.wait(`#view-${view}:not([hidden])`, 20000); await b.settle(); },
    // Ends the run: the errors the page made count as a failed check, then the count is printed and the exit says it.
    async done(error) {
      if (error) ok(false, `the walk through ${name} ran to its end`, error.stack ?? String(error));
      ok(b.errors.every((e) => !/Content Security Policy|Refused/.test(e)), `${name}: nothing broke the page's content rules`, b.errors.join(" | "));
      await b.close(); await w.stop();
      w.end();
    },
  };
}
