// The page on a plain-http address that is not this machine's own name: another computer on the network, a Tailscale
// name or a host name, after the page password. The browser counts such an address as not secure, and leaves out what
// it keeps for secure pages: crypto.randomUUID and navigator.clipboard are missing there. Attaching a file called
// randomUUID, and with nothing to catch the error the whole page went blank. Every other check opens the page at
// 127.0.0.1, which the browser counts as secure, so none of them could see it. Here the browser maps a made-up name,
// lan.test, to this machine, and the page is used from there as a person would: files attached in New task and in the
// reply box, a Copy button pressed, and a part of the page that fails to draw.
//   node pages-plain-http.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const w = await startWorkroom("pages-plain-http", { browserArgs: ["--host-resolver-rules=MAP lan.test 127.0.0.1"] });
const { b, ok, get, url, base, bin } = w;
const chip = (where, name) => `[...document.querySelectorAll(${JSON.stringify(`${where} .cm-chip`)})].some((e) => e.innerText.includes(${JSON.stringify(name)}))`;
// The page draws something: its frame is there and not empty.
const drawn = "!!document.querySelector('#app') && document.querySelector('#app').childElementCount > 0 && !document.querySelector('[data-wb-crash]')";

try {
  fs.writeFileSync(`${base}/notes.txt`, "remember the fern\n");
  fs.writeFileSync(`${base}/more-notes.txt`, "and the moss\n");

  // Signed in with the page password at lan.test, as from another computer.
  const secret = ["a page", "password", "for lan.test"].join(" ");
  execFileSync(path.resolve(bin), ["password", "set"], { input: `${secret}\n`, env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } });
  const lan = url.replace("127.0.0.1", "lan.test");
  await b.evaluate(`location.href = ${JSON.stringify(lan)}`);
  // Loaded to its end: signin.js, the last thing on the page, sends the form; pressed before it runs, the browser would.
  await b.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page at lan.test", 20000);
  await b.type("#password", secret);
  await b.click("#signin button");
  await b.until("!!document.querySelector('#project-add')", "the page itself after the sign-in", 30000);
  await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await b.goto(`${lan}#overview`); await b.wait("#view-overview:not([hidden])", 20000); await b.settle();
  ok(await b.evaluate("location.hostname") === "lan.test" && await b.evaluate("window.isSecureContext") === false
    && await b.evaluate("typeof crypto.randomUUID") === "undefined" && await b.evaluate("typeof navigator.clipboard") === "undefined",
    "at a plain-http address that is not this machine's own name the page is not a secure one: the browser gives it no randomUUID and no Clipboard API",
    `${await b.evaluate("location.href")} secure=${await b.evaluate("window.isSecureContext")} ${await b.evaluate("typeof crypto.randomUUID")} ${await b.evaluate("typeof navigator.clipboard")}`);

  // New task: files picked through Attach files are chips, and the page stays.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.type("#task-prompt", "attached\nblocks");
  await b.type("#task-title", "Read the notes");
  await b.send("Page.setInterceptFileChooserDialog", { enabled: true });
  const chooser = b.next("Page.fileChooserOpened");
  await b.tap("#task-attach");
  const { backendNodeId } = await chooser;
  await b.send("DOM.setFileInputFiles", { files: [`${base}/notes.txt`, `${base}/more-notes.txt`], backendNodeId });
  await b.send("Page.setInterceptFileChooserDialog", { enabled: false });
  await b.until(`${chip("#task-chips", "notes.txt")} && ${chip("#task-chips", "more-notes.txt")}`, "the picked files' chips", 5000).catch(() => {});
  ok(await b.evaluate(chip("#task-chips", "notes.txt")) && await b.evaluate(chip("#task-chips", "more-notes.txt")) && await b.evaluate(drawn),
    "files attached in New task at that address are chips, and the page is still there", `${await b.text("#task-chips")} | ${await b.evaluate("document.querySelector('#app')?.innerText.slice(0, 200)")}`);
  const keys = await b.evaluate("[...document.querySelectorAll('#task-chips .cm-chip')].length");
  ok(keys === 2, "each attached file is one chip", String(keys));
  await w.shot("plain-http-new-task.png");

  // The microphone: the browser keeps it from a page that is not a secure one, so pressing it says so, and how to get
  // a secure address, instead of failing with no word.
  await b.click("#task-mic");
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'insecure'", "the microphone's panel", 5000).catch(() => {});
  ok(/needs a secure address/.test(await b.text("[data-mic-panel]")) && /lan\.test/.test(await b.text("[data-mic-panel]")) && /https/.test(await b.text("[data-mic-panel]")),
    "at that address the microphone says the browser keeps it from a plain-http page, names the address, and says to open it through https", await b.text("[data-mic-panel]"));
  await b.key("Escape");
  await b.gone("[data-mic-panel]", 5000).catch(() => {});

  // The task is made with them and started.
  await b.click("#task-create");
  await b.until("document.querySelector('#task-dialog').hidden && !!document.querySelector('#prompt-attachments')", "the new task's page", 20000);
  const t = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  ok(/notes\.txt/.test(await b.text("#prompt-attachments")) && /more-notes\.txt/.test(await b.text("#prompt-attachments")),
    "the task made at that address keeps both files with its prompt", await b.text("#prompt-attachments"));
  await b.click("#act-start");
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state === "idle" && v.task.worktree && v; }, "the first turn", 60000);

  // The reply box: a file picked from + is a chip too.
  await b.wait("#followup [contenteditable=true]", 20000);
  await b.send("Page.setInterceptFileChooserDialog", { enabled: true });
  await b.tap("#cm-plus"); await b.wait("#cm-menu[data-menu=plus]", 5000);
  const chooser2 = b.next("Page.fileChooserOpened");
  await b.tapWords("#cm-menu [role=menuitem]", "Attach files or images");
  const picked = await chooser2;
  if (await b.evaluate("!!document.querySelector('#cm-menu')")) { await b.key("Escape"); await b.gone("#cm-menu", 5000); }
  await b.send("DOM.setFileInputFiles", { files: [`${base}/notes.txt`], backendNodeId: picked.backendNodeId });
  await b.send("Page.setInterceptFileChooserDialog", { enabled: false });
  await b.until(chip("#cm-chips", "notes.txt"), "the reply box's chip", 5000).catch(() => {});
  ok(await b.evaluate(chip("#cm-chips", "notes.txt")) && await b.evaluate(drawn),
    "a file attached in the reply box at that address is a chip, and the page is still there", `${await b.text("#cm-chips")} | ${await b.evaluate("document.querySelector('#app')?.innerText.slice(0, 200)")}`);
  await w.shot("plain-http-reply-box.png");

  // Copy: with no Clipboard API, the folder's Copy button still copies, and says so.
  await b.wait("#d-worktree", 10000);
  const wt = (await get(`/api/tasks/${t}`)).task.worktree;
  await b.evaluate("window.__copied = null; document.addEventListener('copy', (e) => { const a = document.activeElement; window.__copied = (a && 'value' in a ? a.value : '') || String(getSelection()); }, { once: true })");
  await b.tap("#d-facts [aria-label=\"Copy the work copy's folder\"]");
  await b.until("window.__copied !== null", "the copy", 5000).catch(() => {});
  ok(await b.evaluate("window.__copied") === wt && /Copied the work copy's folder/.test(await b.evaluate("document.body.innerText")),
    "the Copy button copies the folder's path at that address too, and says it did", `${await b.evaluate("window.__copied")} | ${wt}`);

  // A part of the page that cannot be drawn (here the task's answer is changed on its way to the page so its events
  // are missing) shows a panel with Try again and Reload, not an empty page.
  const real = await get(`/api/tasks/${t}`);
  await b.send("Fetch.enable", { patterns: [{ urlPattern: `*/api/tasks/${t}`, requestStage: "Request" }] });
  const answering = (msg) => {
    if (msg.method !== "Fetch.requestPaused") return;
    const body = Buffer.from(JSON.stringify({ ...real, events: null })).toString("base64");
    void b.send("Fetch.fulfillRequest", { requestId: msg.params.requestId, responseCode: 200, responseHeaders: [{ name: "content-type", value: "application/json" }], body });
  };
  const stopAnswering = b.listen(answering);
  const errorsBefore = b.errors.length;
  await b.send("Page.reload", {});
  await b.until("!!document.querySelector('[data-wb-crash]')", "the crash panel", 20000).catch(() => {});
  const panel = await b.evaluate("document.querySelector('[data-wb-crash]')?.innerText ?? ''");
  ok(/Something went wrong/.test(panel) && /Try again/.test(panel) && /Reload the page/.test(panel),
    "a part of the page that cannot be drawn shows a panel that says so, with Try again and Reload the page, not an empty page", panel || await b.evaluate("document.querySelector('#app')?.outerHTML.slice(0, 300) ?? ''"));
  await w.shot("plain-http-crash-panel.png");
  stopAnswering();
  await b.send("Fetch.disable");
  // The errors that drew the panel are this check's own, not the page's.
  b.errors.splice(errorsBefore);
  await b.tapWords("[data-wb-crash] button", "Reload the page");
  await b.until(`${drawn} && document.querySelector('#t-key')?.dataset.id === '${t}'`, "the task's page after Reload", 30000).catch(() => {});
  ok(await b.evaluate(drawn) && await b.evaluate(`document.querySelector('#t-key')?.dataset.id === '${t}'`),
    "Reload the page brings the task's page back once it can be drawn", await b.evaluate("document.querySelector('#app')?.innerText.slice(0, 200) ?? ''"));
} catch (e) { await w.done(e); }
await w.done();
