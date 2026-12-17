// What the checks of the kit pages share (tests/pages-*.mjs): a Workroom with the stand-in agent, "Before you start"
// accepted, one project; a browser; and the count of checks. Each pages-*.mjs file is one page's checks, run by
// `make test-page` after page.mjs, so pages built side by side do not edit the same file.
//   const w = await startWorkroom("accounts"); ... w.ok(cond, "what holds", detail); ... await w.done();
import { browser, openBrowser, sleep } from "./browser.mjs";
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export { sleep };

export async function startWorkroom(name) {
  if (!browser()) {
    console.log(`${name}: NOT RUN, there is no Chromium or Chrome on this machine`);
    process.exit(process.env.CI ? 1 : 0);
  }
  const bin = process.argv[2];
  const pictures = process.argv[3];
  // Not under /tmp, which the sandbox replaces.
  const base = fs.mkdtempSync(`/var/tmp/workroom-${name}-`);
  const repo = `${base}/repo`; fs.mkdirSync(repo);
  const g = (...a) => execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid", ...a]).toString();
  g("init", "-q", "-b", "main"); fs.writeFileSync(`${repo}/README.md`, "# x\n"); g("add", "-A"); g("commit", "-q", "-m", "first");
  const env = { ...process.env, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py"), WORKROOM_AGENT_LOGIN_FILE: "none",
    WORKROOM_AGENT_EGRESS: "", WORKROOM_CONFIG: `${base}/settings.toml` };
  let server, out = "", checks = 0, bad = 0;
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
  if (!url) { console.log(`${name}: the program did not start: ${out}`); process.exit(1); }
  const call = async (method, p, body) => {
    const r = await fetch(new URL(p, url), { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
    const data = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(`${method} ${p}: ${r.status} ${JSON.stringify(data)}`);
    return data;
  };
  const get = (p) => call("GET", p), post = (p, body) => call("POST", p, body);
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const project = await post("/api/projects", { path: repo, start_tracking: false });
  const b = await openBrowser(`${base}/chrome`);
  // The first-run steps are done in this browser.
  await b.goto(url);
  await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  return {
    url, base, repo, project, b, ok, get, post, out: () => out,
    get server() { return server; },
    // Stops the program, runs `between` (on the stopped home: `${base}/data`), and starts it again at the same address.
    async restart(between) {
      const gone = new Promise((r) => server.once("exit", r));
      server.kill("SIGTERM"); await gone;
      if (between) await between(`${base}/data`);
      if ((await launch(new URL(url).port)) !== url) throw new Error(`the program did not start again: ${out.slice(-500)}`);
    },
    shot: (file) => (pictures ? b.shot(path.join(pictures, file)) : null),
    // Opens a view by its address, freshly loaded, and waits for its section.
    async open(view) { await b.goto(`${url}#${view}`); await b.wait(`#view-${view}:not([hidden])`, 20000); await sleep(300); },
    // Ends the run: the errors the page made count as a failed check, then the count is printed and the exit says it.
    async done(error) {
      if (error) ok(false, `the walk through ${name} ran to its end`, error.stack ?? String(error));
      ok(b.errors.every((e) => !/Content Security Policy|Refused/.test(e)), `${name}: nothing broke the page's content rules`, b.errors.join(" | "));
      await b.close(); server.kill("SIGTERM"); await sleep(500); fs.rmSync(base, { recursive: true, force: true });
      console.log(`${name}: ${checks - bad} of ${checks} checks held`);
      process.exit(bad ? 1 : 0);
    },
  };
}
