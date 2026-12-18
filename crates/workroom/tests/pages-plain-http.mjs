// The page on a plain-http address that is not this machine's own name: another computer on the network, a Tailscale
// name or a host name, after the page password. The browser counts such an address as not secure, and leaves out what
// it keeps for secure pages: crypto.randomUUID and navigator.clipboard are missing there. Attaching a file called
// randomUUID, and with nothing to catch the error the whole page went blank. Every other check opens the page at
// 127.0.0.1, which the browser counts as secure, so none of them could see it. Here the browser maps a made-up name,
// lan.test, to this machine, and the page is used from there as a person would: files attached in New task and in the
// reply box, a screenshot pasted with Ctrl V into New task, the reply box and a team chat (and seen by the agent as a
// picture), the Screenshot button saying which keys to use where the browser allows no screen capture, a Copy button
// pressed, and a part of the page that fails to draw.
//   node pages-plain-http.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const w = await startWorkroom("pages-plain-http", { browserArgs: ["--host-resolver-rules=MAP lan.test 127.0.0.1"] });
const { b, ok, get, post, url, base, bin } = w;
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
  // A screenshot on the clipboard, as the computer's own keys put one there. The browser lets only a secure page write
  // the clipboard, so it is written from this machine's own address; it is pasted at lan.test.
  await b.send("Page.navigate", { url });
  await b.until("document.readyState === 'complete' && location.hostname === '127.0.0.1'", "a page at this machine's own address", 20000);
  await w.copyPicture(120, 80);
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

  // Ctrl V of the screenshot in the prompt: a picture chip, named by when it was pasted (browsers call every pasted
  // picture image.png), and no words added. Pressed, it opens larger.
  const prompt = await b.evaluate("document.querySelector('#task-prompt').value");
  await b.evaluate("document.querySelector('#task-prompt').focus()");
  await w.pressPaste();
  await b.until("document.querySelectorAll('#task-chips .cm-chip.pic img').length === 1", "the pasted screenshot's chip", 5000).catch(() => {});
  const pasted = await b.evaluate("document.querySelector('#task-chips .cm-chip.pic')?.title ?? ''");
  ok(/^pasted-\d{4}-\d{2}-\d{2}-\d{6}\.png$/.test(pasted) && await b.evaluate("document.querySelector('#task-prompt').value") === prompt && await b.evaluate(drawn),
    "Ctrl V of a screenshot in New task at that address attaches it as a picture, named by when it was pasted, and adds no words", `${pasted} | ${await b.text("#task-chips")}`);
  await b.click("#task-chips .cm-thumb");
  await b.wait("[data-slot=dialog-content] img", 5000).catch(() => {});
  ok(await b.evaluate(`(() => { const i = document.querySelector('[data-slot=dialog-content] img'); return !!i && i.alt === ${JSON.stringify(pasted)} && i.naturalWidth === 120; })()`),
    "pressing the picture's chip shows the picture larger, to check what goes", await b.evaluate("document.querySelector('[data-slot=dialog-content]')?.innerText ?? 'no dialog'"));
  await w.shot("plain-http-pasted-preview.png");
  await b.click("[data-slot=dialog-content] [data-slot=dialog-close]");
  await b.gone("[data-slot=dialog-content]", 5000);
  ok(await b.visible("#task-prompt"), "closing the larger picture leaves New task open");
  // The Screenshot button: no screen capture on this address, so it says which keys take one and paste it.
  await b.click("#task-shot");
  await b.until("/secure address/.test(document.querySelector('#toast-text')?.innerText ?? '')", "the Screenshot button's words", 5000).catch(() => {});
  ok(await b.evaluate("typeof navigator.mediaDevices?.getDisplayMedia") === "undefined"
    && /secure address \(https or localhost\)/.test(await b.text("#toast-text")) && /then Ctrl V here|then ⌘ V here/.test(await b.text("#toast-text")),
    "at that address, where the browser gives no screen capture, Screenshot says how to take one and paste it", await b.text("#toast-text"));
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
  ok(/notes\.txt/.test(await b.text("#prompt-attachments")) && /more-notes\.txt/.test(await b.text("#prompt-attachments"))
    && (await b.text("#prompt-attachments")).includes(pasted),
    "the task made at that address keeps both files and the pasted screenshot with its prompt", await b.text("#prompt-attachments"));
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
  // Ctrl V of the screenshot in the reply box: a picture chip beside the file's, and the agent gets it as a picture.
  await b.evaluate("document.querySelector('#followup [contenteditable=true]').focus()");
  await w.pressPaste();
  await b.until("document.querySelectorAll('#cm-chips .cm-chip.pic img').length === 1", "the reply box's picture chip", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelectorAll('#cm-chips .cm-chip.pic img').length") === 1 && await b.evaluate(drawn),
    "Ctrl V of a screenshot in the reply box at that address is a picture chip", await b.text("#cm-chips"));
  await w.shot("plain-http-reply-box.png");
  const turns = (await get(`/api/tasks/${t}`)).turns.length;
  await b.write("#followup [contenteditable=true]", "blocks");
  await b.click("#followup-send");
  const sent = await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.turns.length > turns && v.task.state === "idle" && v; }, "the reply's turn", 60000);
  const line = sent.events.filter((e) => e.kind === "say").map((e) => e.data.text).filter((x) => x.startsWith("text parts")).at(-1) ?? "";
  ok(/images: image\/png/.test(line), "the agent is given the pasted screenshot as a picture", line);
  // The + menu's Take a screenshot says the same as New task's button here.
  await b.tap("#cm-plus"); await b.wait("#cm-menu[data-menu=plus]", 5000);
  ok(/Take a screenshot/.test(await b.text("#cm-menu")) && /then (Ctrl|⌘) V here/.test(await b.text("#cm-menu")),
    "the reply box's + menu offers Take a screenshot, and says which keys take one here", await b.text("#cm-menu"));
  await b.key("Escape"); await b.gone("#cm-menu", 5000);

  // A team chat: Ctrl V of the screenshot in its box, sent with words, reaches the agent it names as a picture, and the
  // room shows the person's line with the picture's name.
  for (const name of ["Alpha", "Beta"]) await post("/api/orgs/default/agents", { name, kind: "claude", instructions: `${name.toLowerCase()}-rule` });
  const room = (await post("/api/rooms", { agents: ["alpha", "beta"], name: "Screens" })).room.id;
  await b.goto(`${lan}#team/${room}`);
  await b.wait("#room-text", 20000);
  await b.evaluate("document.querySelector('#room-text').focus()");
  await w.pressPaste();
  await b.until("document.querySelectorAll('#room-chips .cm-chip.pic img').length === 1", "the team chat's picture chip", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelectorAll('#room-chips .cm-chip.pic img').length") === 1 && await b.evaluate(drawn),
    "Ctrl V of a screenshot in a team chat at that address is a picture chip", await b.text("#room-chips"));
  await b.type("#room-text", "@alpha\nblocks");
  await b.click("#room-send");
  const roomSaid = await waitFor(async () => { const v = await get(`/api/rooms/${room}`); return v.lines.some((l) => l.who === "agent") && v.answering === null && v; }, "Alpha's answer", 60000);
  const person = roomSaid.lines.find((l) => l.who === "person");
  const alphaChat = await get(`/api/tasks/${roomSaid.agents.find((a) => a.id === "alpha").task}`);
  const alphaSaid = alphaChat.events.filter((e) => e.kind === "say").map((e) => e.data.text).filter((x) => x.startsWith("text parts")).at(-1) ?? "";
  ok(/^pasted-.*\.png$/.test(person?.extra?.attachments?.[0]?.name ?? "") && /images: image\/png/.test(alphaSaid),
    "the team chat's message goes with the pasted screenshot, and the agent it names gets it as a picture", JSON.stringify([person?.extra, alphaSaid]));
  await b.until("!!document.querySelector('#view-team [data-attached] .cm-chip')", "the sent picture's name in the room", 10000).catch(() => {});
  ok(/pasted-.*\.png/.test(await b.text("#view-team [data-attached]")) && await b.evaluate("document.querySelectorAll('#room-chips .cm-chip').length") === 0,
    "the room shows the picture's name with the person's line, and the box is empty again", await b.text("#view-team [data-attached]"));
  await w.shot("plain-http-team-chat.png");
  await b.goto(`${lan}#task-${t}`);
  await b.wait("#t-key", 20000);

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
