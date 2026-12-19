// Setup's account step: it lists what agents can run as and says whether each can run a turn now, adds a model server
// with Accounts' own form and makes new work run as it, gives new work back to the program's own login, offers an
// account that was not offered when it is picked, and fits a phone. Setup's side panel shows the settings file as it
// is, also while the add-account dialog is open, with a number as the file writes it. With new work on a model server,
// the network step, "Before you start" and Settings name its server as the one place it reaches. The first task's model
// menu offers the server's one model, with no price. "Start the task" starts the task, and its side panel names the
// server. A note that comes in under a pointer at rest goes after its time. Settings names the program's row as the
// default login's, and says what new work runs as there.
//   node pages-setup.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import fs from "node:fs";
import { MENU_ITEM, startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-setup");
const { b, ok, get, post, press, dialogText, noDialog, fits } = w;
// A model server of the person's own, as far as the account's check asks: GET /v1/models answers.
// Two of them: two accounts may not be the same login.
const servers = [0, 1].map(() => http.createServer((req, res) => { res.writeHead(200, { "content-type": "application/json" }); res.end('{"data":[{"id":"qwen"}]}'); }));
for (const s of servers) await new Promise((r) => s.listen(0, "127.0.0.1", r));
const [server, other] = servers.map((s) => `http://127.0.0.1:${s.address().port}`);
const close = () => { for (const s of servers) s.close(); };
const row = (id) => `#su-accounts li[data-account='${id}']`;
const runsAs = (id) => `!!document.querySelector("#su-accounts li[data-account='${id}'][data-new-work=yes]")`;
const file = () => fs.readFileSync(`${w.base}/settings.toml`, "utf8");
try {
  // The steps again, from Settings: the account step is the third, after the machine's checks.
  await w.open("overview");
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  ok(/Step 1 of 8/.test(await b.text("#su-stepno")) && /Your accounts/.test(await b.text("#su-steps")), "setup has eight steps, one of them the accounts", await b.text("#su-steps"));
  await b.click("#su-next"); await b.wait(".su-check", 30000);
  await b.click("#su-next"); await b.wait(row("claude"), 20000);
  ok(/Step 3 of 8/.test(await b.text("#su-stepno")) && /What your agents run as/.test(await b.text("#setup [data-step=accounts]")), "the third step asks what agents run as");

  // Agents here get no sign-in of Claude Code's own login (agent.login_file is none): it is what new work runs as, and
  // the step says it cannot run a turn yet, in Accounts' words.
  ok(await b.evaluate(runsAs("claude")) && /No sign-in for agents/.test(await b.text(row("claude"))),
    "the program's own login is listed, as what new work runs as, with its state", await b.text("#su-accounts"));
  ok(await b.evaluate("document.querySelector('#su-accounts-now').dataset.ready") === "no" && /cannot run a turn yet/.test(await b.text("#su-accounts-now")),
    "the step says that what new work runs as cannot run a turn yet", await b.text("#su-accounts-now"));
  await w.shot("setup-accounts-none-ready.png");

  // A model server added from the step with Accounts' own form: new work runs as it, since what it ran as could not run.
  await b.click("#su-account-add"); await b.wait("#account-form");
  await b.click("[data-way=server]");
  await b.type("#account-form input[name=label]", "Qwen here");
  await b.type("#account-form input[name=base_url]", server);
  await b.type("#account-form input[name=model]", "qwen");
  ok(await b.evaluate("!!document.querySelector('label[for=account-default] [data-slot=switch]')?.hasAttribute('data-checked')"),
    "the form offers to make it what new work runs as, already on", await dialogText());
  await b.click("#account-form-save");
  await b.until("/Account added/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the account to be added");
  // The side panel shows the file as it is now while the dialog still says the account was added.
  await b.until("/agent\\.default = \"qwen-here\"/.test(document.querySelector('#su-file').textContent)", "the side panel to show the new default while the dialog is open", 10000);
  ok(await b.evaluate("!!document.querySelector('[data-slot=dialog-content]')"), "the side panel follows the file while the add-account dialog is still open", await b.text("#su-file"));
  await press("Done"); await noDialog();
  await b.until(runsAs("qwen-here"), "the new account to be what new work runs as");
  await b.until("/Server answers/.test(document.querySelector(\"#su-accounts li[data-account='qwen-here']\")?.innerText ?? '')", "its server to answer");
  ok(await b.evaluate("document.querySelector('#su-accounts-now').dataset.ready") === "yes" && /Qwen here/.test(await b.text("#su-accounts-now")),
    "the step says new work runs as the server, and that it is ready", await b.text("#su-accounts-now"));
  ok(/default = "qwen-here"/.test(file()), "the choice is saved to the settings file", file());
  await b.until("/agent\\.default = \"qwen-here\"/.test(document.querySelector('#su-file').textContent)", "the side panel to show the setting");
  ok(await b.evaluate("[...document.querySelectorAll('#su-file .mark')].some((e) => /agent\\.default/.test(e.textContent))"), "the side panel marks agent.default as this step's setting", await b.text("#su-file"));
  // A number in the file is shown as the file has it, with no quotes.
  const port = new URL(w.url).port;
  await post("/api/settings", { key: "port", value: port });
  await b.click("#su-accounts-again");
  await b.until(`/^port = ${port}$/m.test(document.querySelector('#su-file').innerText)`, "the side panel to show the port", 10000);
  ok(!/port = "/.test(await b.text("#su-file")) && new RegExp(`port = ${port}\\n`).test(file()), "the side panel shows the port as the file writes it, a number with no quotes", await b.text("#su-file"));
  await w.shot("setup-accounts-server.png");

  // New work given back to the program's own login: agent.default is taken out of the file, not set to it.
  await b.click("#su-use-claude");
  await b.until(runsAs("claude"), "the program's own login to be what new work runs as again");
  ok(!/default = /.test(file()) && (await get("/api/accounts")).accounts.find((a) => a.id === "qwen-here").offered === true,
    "picking the program's own login takes agent.default out of the file, and the server stays offered", file());

  // An account that was not offered for new tasks is offered when it is picked: only an offered one can be the default.
  await post("/api/accounts", { id: "spare", kind: "claude", label: "Spare server", base_url: other, model: "qwen", offer: false });
  await b.click("#su-accounts-again");
  await b.wait(`${row("spare")} #su-use-spare`, 20000);
  ok(!(await get("/api/accounts")).accounts.find((a) => a.id === "spare").offered, "an account added with offer false is not offered");
  await b.click("#su-use-spare");
  await b.until(runsAs("spare"), "the spare account to be what new work runs as");
  const spare = (await get("/api/accounts")).accounts.find((a) => a.id === "spare");
  ok(spare.offered === true && spare.new_work_default === true && /default = "spare"/.test(file()),
    "picking one that was not offered offers it and makes new work run as it", JSON.stringify(spare));

  // On a phone, nothing runs off the side.
  await b.viewport(390, 844);
  ok(await fits(), "on a phone, the account step is no wider than the screen");
  await w.shot("setup-accounts-phone.png");
  await b.viewport();

  // The next step is the rules, as before.
  await b.click("#su-next"); await b.wait("#su-rules .su-rule", 5000);
  ok(/Step 4 of 8/.test(await b.text("#su-stepno")), "after the accounts come the rules");

  // The network step says what each account reaches, what new work runs as first: the spare server, and only it.
  const otherPlace = new URL(other).host;
  const esc = (x) => x.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  await b.click("#su-next"); await b.wait("#su-reach", 5000);
  await b.until(`${new RegExp(`New work runs as Spare server, which reaches ${esc(otherPlace)}\\.`)}.test(document.querySelector('#su-reach').innerText)`, "the network step to name the server", 10000);
  const reach = await b.text("#su-reach");
  ok(!/Agents reach now/.test(reach) && /Claude Code, in a task you choose it for, reaches nothing\./.test(reach) && /An account on a model server reaches only that server/.test(reach),
    "the network step says new work reaches its own server only, and the program's own login its list", reach);

  // "Before you start" says the same: new work runs on the server, connecting to it and nowhere else, the account
  // named as the person named it.
  await b.click("#su-next"); await b.wait("#su-consent", 5000);
  await b.until("/for new work/.test(document.querySelector('#su-consent').innerText)", "the consent text", 10000);
  const consent = (await b.text("#su-consent")).replace(/\s+/g, " ");
  ok(new RegExp(`Run Spare server \\(Claude Code\\) for new work, which is any task, quick chat or item that names no other agent: on a model server of your own, with no sign-in and no key, connecting to ${esc(other)} and nowhere else`).test(consent)
    && !/Spare server \(Claude Code\) instead/.test(consent) && !/account spare/.test(consent),
    "\"Before you start\" says new work runs on the server, reaching it and nowhere else", consent.slice(0, 900));
  // Its picture draws the same: new work's one door goes to the spare server alone, and the other accounts are drawn
  // with their own places, as the text says them, not the program's own list as if it were every agent's.
  const pic = (sel) => b.evaluate(`document.querySelector('#su-consent .cs-picture ${sel}')?.innerText ?? ''`);
  const drawnFirst = (await pic("[data-reach=new-work]:not(.cs-who)")).trim(), drawnOthers = await pic("[data-reach=others]");
  ok(drawnFirst === otherPlace && /New work, as Spare server/.test(await pic(".cs-out")) && /one door: a proxy/.test(await pic(".cs-door")),
    "the picture's door from new work goes to the spare server, and only there", JSON.stringify([drawnFirst, await pic(".cs-out")]));
  ok(/Claude Code: no network/.test(drawnOthers) && new RegExp(`Qwen here \\(Claude Code\\): ${esc(new URL(server).host)}`).test(drawnOthers) && !/Spare server/.test(drawnOthers),
    "the picture names each other account with the places it reaches", drawnOthers);
  ok(new RegExp(`^New work runs as Spare server \\(Claude Code\\)\\. Agents work in a sandbox .*proxy to ${esc(otherPlace)}\\. In a task you choose it for, Claude Code reaches no network\\.`).test(await b.evaluate("document.querySelector('#su-consent .cs-picture').getAttribute('aria-label')")),
    "the picture's words for a screen reader say the same", await b.evaluate("document.querySelector('#su-consent .cs-picture').getAttribute('aria-label')"));
  await b.evaluate("document.querySelector('#su-consent .cs-picture').scrollIntoView()");
  await w.shot("setup-consent-picture.png");
  await b.viewport(390, 844);
  ok(await fits(), "on a phone, the picture is no wider than the screen");
  await b.evaluate("document.querySelector('#su-consent .cs-picture').scrollIntoView()");
  await w.shot("setup-consent-picture-phone.png");
  await b.viewport();
  await b.click("#su-agree"); await b.click("#su-next");
  await b.wait("#setup [data-step=project]:not([hidden])", 10000);
  await b.click("#su-next"); await b.wait("#su-prompt", 5000);

  // The first task's model menu offers the server's one model, with no price and no Claude model.
  await b.click("#su-model button");
  await b.until(`document.querySelectorAll(${JSON.stringify(MENU_ITEM)}).length > 0`, "the model menu");
  const models = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(MENU_ITEM)})].map((e) => e.innerText.replace(/\\s+/g, " ").trim())`);
  ok(models.length === 1 && /^qwen /.test(models[0]) && /free, nothing is billed|no other can be chosen/.test(models[0]) && !models.some((m) => /\$|Opus|Sonnet|Haiku|Fable/.test(m)),
    "the model menu of a task on a model server offers its one model, with no price", JSON.stringify(models));
  await b.key("Escape");

  // "Start the task" makes the task and starts it, as new work runs: on the server.
  await b.type("#su-prompt", "say hello");
  ok(/Start the task/.test(await b.text("#su-next")), "the last step's button says it starts the task");
  await b.click("#su-next");
  await b.until("/^#task-\\d+$/.test(location.hash)", "the task to open", 20000);
  const made = Number((await b.evaluate("location.hash")).slice(6));
  let started = null;
  for (let i = 0; i < 100 && !started; i++) { const t = (await get(`/api/tasks/${made}`)).task; if (t.state !== "new") started = t; else await sleep(200); }
  ok(started && started.kind === "spare", "\"Start the task\" starts the task, as what new work runs as", JSON.stringify(started));
  const view = await get(`/api/tasks/${made}`);
  ok(JSON.stringify(view.network) === JSON.stringify([otherPlace]), "the task's view says the one place its account reaches", JSON.stringify(view.network));
  await b.until(`${new RegExp(esc(otherPlace))}.test(document.querySelector('#d-network')?.innerText ?? '')`, "the task's side panel to name the server", 10000);
  ok(!/anthropic/.test(await b.text("#d-network")), "the task's side panel says its network is the server, not the program's own list", await b.text("#d-network"));
  // The address is read whole: its host and its port on one line, not split in the middle of the port.
  const lines = await b.evaluate(`(() => { const d = document.querySelector('#d-network'), walk = document.createTreeWalker(d, NodeFilter.SHOW_TEXT), at = ${JSON.stringify(otherPlace)};
    for (let n = walk.nextNode(); n; n = walk.nextNode()) { const i = n.data.indexOf(at); if (i < 0) continue;
      const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + at.length); return new Set([...r.getClientRects()].map((x) => Math.round(x.top))).size; }
    return 0; })()`);
  ok(lines === 1, "the side panel writes the server's address, host and port, on one line", `${lines} lines: ${await b.text("#d-network")}`);

  // A note comes in at the foot of the window, under a pointer resting there (it pushes the page up, so it lands where
  // the button just pressed was), and still goes after its time: the person has not pointed at it.
  await b.until("!document.querySelector('#act-update')?.hidden && document.querySelector('#act-update')?.textContent === 'Update from main'", "the task's turn to end", 60000);
  await b.until("document.querySelector('#toast').hidden", "the start's note to go", 9000);
  const foot = await b.evaluate("({ x: Math.round(innerWidth / 2), y: innerHeight - 6 })");
  await b.point(foot.x, foot.y);
  await b.click("#act-update");
  await b.until("!document.querySelector('#toast').hidden", "the note to come in", 10000);
  await b.settle();
  ok(await b.evaluate(`document.elementFromPoint(${foot.x}, ${foot.y})?.closest('#toast') !== null`) && /Checked main: see the conversation for what changed/.test(await b.text("#toast")),
    "the update's note says main was checked, and came in under the resting pointer", await b.text("#toast"));
  await b.until("document.querySelector('#toast').hidden", "a note under a pointer at rest to go after its time", 9000);
  ok(true, "a note that came in under a pointer at rest went after its time");

  // Settings says the same as setup: the default login's program is that login's, and new work runs as the server.
  await b.click("#settings-open"); await b.wait("#settings-nav", 10000);
  await b.click("#settings-nav [data-section=agent]");
  await b.until("/New work runs as Spare server/.test(document.querySelector('.setting[data-key=\"agent.kind\"]')?.innerText ?? '')", "the default login's row to say what new work runs as", 10000);
  const kindRow = await b.text('.setting[data-key="agent.kind"]');
  ok(/Default login's program/.test(kindRow) && !/Kind of agent/.test(kindRow) && /A task runs this login only when it is chosen for it/.test(kindRow),
    "Settings names the program row as the default login's, and says new work runs as the account on the server", kindRow);
  await b.click("#settings-nav [data-section=network]");
  const reachRows = await b.text("#settings-reach");
  ok(new RegExp(`New work runs as Spare server, which reaches ${esc(otherPlace)}\\.`).test(reachRows), "Settings' network section says what each account reaches, new work first", reachRows);
  await b.click("#settings-close");
} catch (e) { close(); await w.done(e); }
close();
await w.done();
