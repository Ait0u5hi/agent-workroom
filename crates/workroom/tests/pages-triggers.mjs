// The Schedules and webhooks page: a schedule written in a workflow file shows, with schedules off and then on, and
// "Run now" makes its item; a webhook is made through the page and found in the API, its key is shown once and is
// gone from the page once the dialog is closed, a request signed with it makes a held item that the page lets go,
// the key is replaced, the hook is changed and removed; and a phone's width with nothing pushed out sideways.
//   node pages-triggers.mjs WORKROOM [PICTURE-FOLDER]
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import path from "node:path";
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-triggers");
const { b, ok, get, post } = w;
const press = async (words, within = "[data-slot=dialog-content], [data-slot=alert-dialog-content]") => {
  await b.until(`[...document.querySelectorAll(${JSON.stringify(within)})].some((d) => [...d.querySelectorAll('button')].some((x) => x.innerText.trim() === ${JSON.stringify(words)}))`, `a button "${words}"`);
  await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(within)})].flatMap((d) => [...d.querySelectorAll('button')]).find((x) => x.innerText.trim() === ${JSON.stringify(words)}).click()`);
  await sleep(300);
};
const dialogText = () => b.text("[data-slot=dialog-content]");
const noDialog = () => b.until("!document.querySelector('[data-slot=dialog-content]')", "the dialog to close");
async function pick(css, words) {
  await b.click(css);
  await b.until(`[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)})`, `${words} in the menu`);
  await b.evaluate(`[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)}).click()`);
  await sleep(200);
}
const again = async () => post("/api/consent", { hash: (await get("/api/consent")).hash });
const WORKFLOW = `schema: 1
id: daily-sort
name: Daily sort
start: todo
schedules:
  - id: morning
    cron: "0 9 * * 1-5"
    tz: Europe/Berlin
    title: Morning look at the inbox
    prompt: Read what came in overnight and sort it.
    project: letters
steps:
  - id: todo
    name: To do
    category: backlog
  - id: done
    name: Done
    category: done
`;
const SCHED = "default/daily-sort/morning";
try {
  // ---------------------------------------------------------------------------------------------- schedules, off
  await post("/api/orgs/default/workflows", { text: WORKFLOW });
  await w.open("triggers");
  ok((await b.text("#view-triggers")).startsWith("Schedules and webhooks"), "the page opens with its title");
  await b.wait(`#schedule-list li[data-schedule="${SCHED}"]`, 20000);
  ok(await b.evaluate("document.querySelector('#schedules-state')?.dataset.on === 'false'"), "with schedules off the page says they are off");
  ok(/intake\.schedules/.test(await b.text("#schedules-state")) && !!(await b.evaluate("!!document.querySelector('#schedules-settings')")),
    "it names the setting and offers Settings to turn them on", await b.text("#schedules-state"));
  const row = await b.text(`#schedule-list li[data-schedule="${SCHED}"]`);
  ok(/Morning look at the inbox/.test(row) && /daily-sort/.test(row) && /in \d/.test(row), "the schedule shows its title, workflow and when it would fire next", row);
  ok(/carries the word/.test(row), "a schedule whose project word is on no project says so", row);
  // Turned on in Settings, from the page's own button: the page reads it again when the setting is saved.
  execFileSync(path.resolve(process.argv[2]), ["config", "project", w.repo, "set", "intake", "letters"], { env: { ...process.env, WORKROOM_CONFIG: `${w.base}/settings.toml`, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py") } });
  await b.click("#schedules-settings");
  await b.until("!!document.querySelector('.settings-sec[data-section=general]:not([hidden]) [data-key=\"intake.schedules\"] button')", "Settings open on the schedules setting");
  ok(/Schedules/.test(await b.text('[data-key="intake.schedules"]')), "Open Settings opens Settings on the schedules setting, in words");
  // The setting's menu: opened, and "On" picked from it as a person picks it.
  const ITEM = "[data-slot=popover-content] [data-slot=command-item]";
  await b.click('[data-key="intake.schedules"] button'); await b.wait(ITEM, 5000);
  await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(ITEM)})].find((e) => e.innerText.split('\\n')[0].trim() === "On").click()`);
  await b.until("document.querySelector('#schedules-state')?.dataset.on === 'true'", "the schedules to show as on");
  ok(true, "once the setting is saved the page says schedules fire, without a reload");
  ok((await get("/api/schedules")).on, "GET /api/schedules says they are on");
  // "Before you start" asks again, since work can now start by itself: accepted, and the page loaded afresh.
  await again();
  await b.goto(w.url); await w.open("triggers");
  await b.until(`/Next/.test(document.querySelector('#schedule-list li[data-schedule="${SCHED}"]')?.innerText ?? '')`, "the next time");
  await b.click(`[data-fire="${SCHED}"]`);
  await b.wait("[data-slot=alert-dialog-content]");
  await press("Run now", "[data-slot=alert-dialog-content]");
  await b.until(`/Made last/.test(document.querySelector('#schedule-list li[data-schedule="${SCHED}"]')?.innerText ?? '')`, "the item it made");
  const fired = (await get("/api/schedules")).schedules.find((s) => s.id === "morning");
  ok(fired?.last?.title === "Morning look at the inbox", "Run now made the schedule's item", JSON.stringify(fired?.last));
  await w.shot("triggers-schedules.png");

  // ---------------------------------------------------------------------------------------------- a webhook
  await b.click("#hook-add"); await b.wait("#hook-form");
  await b.type("#hook-form input[name=id]", "Not An Id");
  await b.click("#hook-form-save");
  ok(/lower-case letter/.test(await dialogText()), "an id that cannot be one is said before anything is sent");
  await b.type("#hook-form input[name=id]", "inbox");
  await pick("#hook-form button[aria-label=Workflow]", "Daily sort");
  await b.type("#hook-form input[name=title]", "/issue/title");
  await w.shot("triggers-new-hook.png");
  await b.click("#hook-form-save"); await noDialog();
  let hook = (await get("/api/hooks")).hooks.find((h) => h.id === "inbox");
  ok(hook && hook.workflow === "daily-sort" && hook.title === "/issue/title" && hook.project_id === w.project.id && !hook.has_key,
    "a webhook made through the page is in GET /api/hooks with its project, workflow and title, and no key", JSON.stringify(hook));
  await b.wait("#hook-list li[data-hook=inbox]");
  const hookRow = await b.text("#hook-list li[data-hook=inbox]");
  ok(hookRow.includes(`${w.url.replace(/\/$/, "")}/hooks/inbox`), "its row shows the full address to post to", hookRow);
  ok(/No key yet/.test(hookRow), "its row says it has no key yet");

  // The same id again: the server's refusal, in its own words, in the form.
  await b.click("#hook-add"); await b.wait("#hook-form");
  await b.type("#hook-form input[name=id]", "inbox");
  await b.click("#hook-form-save");
  await b.until("/already/.test(document.querySelector('[data-slot=dialog-content]')?.innerText ?? '')", "the refusal");
  ok(/there is a hook "inbox" already/.test(await dialogText()), "a second hook of the same id is refused in the server's words", await dialogText());
  await press("Cancel"); await noDialog();

  // Its key: shown once, then nowhere.
  await b.click("[data-make-key=inbox]");
  await b.wait("#hook-secret-value");
  const secret = (await b.text("#hook-secret-value")).trim();
  ok(/^whsec_[A-Za-z0-9+/=]{40,}$/.test(secret), "the key is shown in the dialog", secret.slice(0, 8));
  ok(/shown once/.test(await b.text("#hook-secret")), "with the API's words that it is shown once");
  ok((await get("/api/hooks")).hooks.find((h) => h.id === "inbox")?.has_key, "GET /api/hooks now says it has a key");
  await w.shot("triggers-secret.png");
  await press("I have kept it"); await noDialog();
  ok(!(await b.evaluate("document.body.innerHTML")).includes(secret), "once the dialog is closed the key is nowhere on the page");
  await b.until("/Has a key/.test(document.querySelector('#hook-list li[data-hook=inbox]')?.innerText ?? '')", "the row to say it has a key");

  // A request signed with that key makes an item that waits; the page lets it go.
  const body = JSON.stringify({ issue: { title: "Login broken", number: 7 } });
  const id = `msg_${crypto.randomUUID()}`, sent = String(Math.floor(Date.now() / 1000));
  const sig = crypto.createHmac("sha256", Buffer.from(secret.slice(6), "base64")).update(`${id}.${sent}.${body}`).digest("base64");
  const r = await fetch(new URL("/hooks/inbox", w.url), { method: "POST", body, headers: { "content-type": "application/json", "webhook-id": id, "webhook-timestamp": sent, "webhook-signature": `v1,${sig}` } });
  const made = await r.json();
  ok(r.status === 200 && made.held === true, "a request signed with the shown key is taken and held", JSON.stringify(made));
  await b.wait(`#held-list li[data-held="${made.task}"]`, 10000);
  ok(/Login broken/.test(await b.text("#held-list")), "the held item is listed under Waiting for you");
  // It waits on the person, so it is in Needs you, and its own page shows what it brought, with no Start to go round
  // the hold.
  await w.open("overview");
  await b.wait(`.need[data-task="${made.task}"]`, 10000);
  ok(/let it in/.test(await b.text(`.need[data-task="${made.task}"]`)), "the held item is in the Overview's Needs you", await b.text(`.need[data-task="${made.task}"]`));
  await b.goto(`${w.url}#task-${made.task}`);
  await b.wait("#t-flow-release", 20000);
  ok(/Login broken/.test(await b.text("#stream .prompt-preview")) && /waits for you to let it in/.test(await b.text("#stream .chat-empty")),
    "the held item's page shows the request's data to read before letting it in", await b.text("#stream"));
  ok(await b.evaluate("document.querySelector('#act-start').hidden && document.querySelector('#act-here').hidden"), "and offers no start while it is held");
  await w.open("triggers");
  await b.wait(`#held-list li[data-held="${made.task}"]`, 10000);
  await b.click(`[data-release="${made.task}"]`);
  await b.wait("[data-slot=alert-dialog-content]");
  await press("Let it go", "[data-slot=alert-dialog-content]");
  await b.until(`!document.querySelector('#held-list li[data-held="${made.task}"]')`, "the item to leave the list");
  const task = await get(`/api/tasks/${made.task}`);
  ok(task.workflow?.held === false, "Let go lets the item go", JSON.stringify(task.workflow?.held));
  await b.until("/1\\s*taken/.test(document.querySelector('#hook-list li[data-hook=inbox]')?.innerText ?? '')", "the count of requests taken");
  ok(/Login broken/.test(await b.text("#hook-list li[data-hook=inbox]")), "the hook's row links the item it made last");

  // Replace the key, after a confirm: a new one, shown once.
  await b.tap("#hook-list li[data-hook=inbox] button[aria-label^='More for']");
  await b.click("#hook-key-inbox");
  await b.wait("[data-slot=alert-dialog-content]");
  await press("Replace key", "[data-slot=alert-dialog-content]");
  await b.wait("#hook-secret-value");
  const second = (await b.text("#hook-secret-value")).trim();
  ok(second.startsWith("whsec_") && second !== secret, "Replace key shows a new key");
  await b.key("Escape"); await noDialog();
  ok(!(await b.evaluate("document.body.innerHTML")).includes(second), "closed with Escape, the new key is gone from the page too");

  // Edit: no title pointer, the project's usual workflow.
  await b.tap("#hook-list li[data-hook=inbox] button[aria-label^='More for']");
  await b.click("#hook-edit-inbox"); await b.wait("#hook-form");
  await b.type("#hook-form input[name=title]", "");
  await pick("#hook-form button[aria-label=Workflow]", "The project’s usual workflow");
  await b.click("#hook-form-save"); await noDialog();
  hook = (await get("/api/hooks")).hooks.find((h) => h.id === "inbox");
  ok(hook?.title === "" && hook.workflow === "" && hook.has_key, "an edit through the page is in GET /api/hooks, and the key stays", JSON.stringify(hook));

  // Remove, with the kit's confirm.
  await b.tap("#hook-list li[data-hook=inbox] button[aria-label^='More for']");
  await b.click("#hook-remove-inbox");
  await b.wait("[data-slot=alert-dialog-content]");
  await press("Remove webhook", "[data-slot=alert-dialog-content]");
  await b.until("!document.querySelector('#hook-list li[data-hook=inbox]')", "the removed hook to go");
  ok(!(await get("/api/hooks")).hooks.some((h) => h.id === "inbox"), "a webhook removed through the page is gone from the API");
  ok(/No webhook yet/.test(await b.text("#hook-list")), "with none left, the list says how to start");

  // ---------------------------------------------------------------------------------------------- a hook whose project moved
  // A hook made for the project in the built-in organization, with no key yet; the project then moves to another
  // organization. Its row says what is wrong, not only that it has no key, and its edit asks for a project again
  // instead of putting it in the first one it finds.
  await post("/api/orgs", { name: "Elsewhere desk" });
  await post("/api/hooks", { id: "moved", project_id: w.project.id });
  await post(`/api/projects/${w.project.id}/org`, { org: "elsewhere-desk" });
  // A list read between the two requests above shows the hook with no word of the move: the page is read again.
  await b.reload();
  await w.open("triggers");
  await b.until("/its project is in/.test(document.querySelector('#hook-list li[data-hook=moved]')?.textContent || '')",
    "the moved hook's row to say where its project is", 10000).catch(() => {});
  const movedRow = await b.text("#hook-list li[data-hook=moved]");
  ok(/No key yet/.test(movedRow) && /its project is in "elsewhere-desk" now/.test(movedRow),
    "a hook with no key whose project moved says what is wrong, beside the missing key", movedRow);
  await b.tap("#hook-list li[data-hook=moved] button[aria-label^='More for']");
  await b.click("#hook-edit-moved"); await b.wait("#hook-form");
  ok(/Choose a project/.test(await b.text("#hook-form button[aria-label=Project]")) && !!(await b.evaluate("!!document.querySelector('[data-hook-project-lost]')")),
    "editing it leaves the project to choose, and says why", await b.text("#hook-form"));
  await b.click("#hook-form-save");
  ok(/Choose the project its items are made in/.test(await dialogText()), "Save says a project is missing, and sends nothing", await dialogText());
  ok((await get("/api/hooks")).hooks.find((h) => h.id === "moved")?.org === "default", "the hook was not moved anywhere");
  await press("Cancel"); await noDialog();
  await post("/api/hooks/moved/remove");
  await post(`/api/projects/${w.project.id}/org`, { org: "default" });

  // ---------------------------------------------------------------------------------------------- a phone
  await post("/api/hooks", { id: "monitor-alerts-from-the-staging-machines", project_id: w.project.id });
  await b.viewport(390, 844);
  await w.open("overview"); await w.open("triggers"); await b.wait("#hook-list li[data-hook]"); await sleep(800);
  const over = await b.evaluate("Math.max(document.documentElement.scrollWidth - document.documentElement.clientWidth, document.querySelector('#view-triggers').scrollWidth - document.querySelector('#view-triggers').clientWidth)");
  ok(over <= 0, "on a phone, the page is not wider than the screen", `${over}px too wide`);
  await w.shot("triggers-phone.png");
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
