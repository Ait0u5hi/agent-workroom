// The page in a real browser, with the stand-in agent: no model, no sign-in. It holds what the page does by itself and
// flow.py, which talks to the API, cannot see.
//   node page.mjs WORKROOM [PICTURE-FOLDER]      exit 0 = every check held
import { browser, openBrowser, sleep } from "./browser.mjs";
import { bootWorkroom, git, kit } from "./kitpage.mjs";
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

if (!browser()) {
  console.log("page: NOT RUN, there is no Chromium or Chrome on this machine");
  process.exit(process.env.CI ? 1 : 0);
}
const [bin, pictures] = process.argv.slice(2);
// "Before you start" is left to the page: these checks read it there and accept it.
const w = await bootWorkroom("page", { files: { "app.py": "print(1)\n" }, accept: false });
const { base, repo, ok } = w;
let b, second;
// The reply box's words: a field the browser edits itself, inside the box's #followup.
const ED = "#followup [contenteditable]";
try {
  const url = w.url;
  b = await openBrowser(`${base}/chrome`);
  const ready = () => b.until("document.querySelector('#t-state').textContent === 'ready for you'", "the turn to end", 40000);
  const shot = (name) => (pictures ? b.shot(path.join(pictures, name)) : null);
  const mode = () => b.evaluate("document.querySelector('#task-mode').dataset.value");
  // The page's one menu for a choice (the design kit's Picker), driven as a person does: its button, then the item with
  // these words. `menuOf` opens it, reads each item as [label, help] and closes it again with Escape.
  const ITEM = "[data-slot=popover-content] [data-slot=command-item]";
  const { pick, answer: confirmWith } = kit(b);
  const menuOf = async (css) => {
    await b.click(`${css} button`); await b.wait(ITEM, 5000);
    const items = await b.evaluate(`[...document.querySelectorAll(${JSON.stringify(ITEM)})].map((e) => e.innerText.split('\\n').map((x) => x.trim()))`);
    await b.key("Escape"); await b.gone("[data-slot=popover-content]", 5000);
    return items;
  };

  await b.goto(url);
  // Before you start: shown first, built from the settings, and kept until it is accepted.
  // A first run opens the setup steps; skipping them leaves "Before you start" to be read.
  await b.wait("#setup:not([hidden]) [data-step=welcome]:not([hidden])", 10000);
  ok(/Your agents work, you decide/.test(await b.text("#setup")) && /Step 1 of 8/.test(await b.text("#su-stepno")), "a first run opens the setup steps", await b.text("#setup"));
  await b.click("#setup-skip");
  await b.wait("#consent:not([hidden])", 10000);
  ok(/no network at all/.test(await b.text("#consent-body")) && /not a virtual machine/.test(await b.text("#consent-body")), "\"Before you start\" is shown first and says what is true here", await b.text("#consent-body"));
  ok(await b.evaluate("(() => { const d = document.querySelector('#consent-body details'); return !!d && !d.open && /fake_claude/.test(d.textContent) && !/fake_claude/.test(document.querySelector('#consent-body').innerText); })()"),
    "it opens as a summary: the paths are under Show details, folded", await b.text("#consent-body"));
  ok(!/\bnull\b/.test(await b.evaluate("document.querySelector('#consent-body').textContent")), "a card the text leaves out is not written as \"null\"", await b.text("#consent-body"));
  ok(/sandbox/i.test(await b.text("#consent-body .cs-picture")) && /no door/.test(await b.text("#consent-body .cs-picture")) && /everywhere/.test(await b.text("#consent-body .cs-picture")),
    "\"Before you start\" opens with a picture: the sandbox on this machine, and no door to the network when the list is empty", await b.text("#consent-body .cs-picture"));
  await shot("before-you-start.png");
  await b.click("#consent-later");
  ok(await b.evaluate("!document.querySelector('#consent-banner').hidden"), "put off, the page says that no agent starts until it is read");
  await b.click("#consent-open"); await b.wait("#consent:not([hidden])", 5000);
  await b.click("#consent-accept"); await b.until("document.querySelector('#consent').hidden && document.querySelector('#consent-banner').hidden", "the acceptance");
  await b.goto(url); await b.wait("#project-path", 5000); await b.settle();
  ok(await b.evaluate("document.querySelector('#consent').hidden"), "accepted once, it is not asked again");

  // Settings: seen and changed on the page, saved to the file, used without a restart.
  fs.mkdirSync(`${base}/tools/bin`, { recursive: true });
  await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 5000);
  ok(await b.evaluate("document.querySelectorAll('#settings .setting:not([data-key^=\"browser.\"])').length") === 28 && /given with --port/.test(await b.evaluate("document.querySelector('#settings-body').textContent")), "the Settings panel lists every setting and what decided it", await b.evaluate("document.querySelector('#settings-body').textContent"));
  ok(await b.evaluate("!document.querySelector('[data-key=home] input')"), "the data folder is not changed from the page");
  ok(await b.evaluate("[...document.querySelectorAll('#settings-nav [data-section]')].map((x) => x.textContent.replace(/\\d+$/, '')).join(',')") === "General,Agent,Network,Rules,Files and projects"
    && await b.evaluate("document.querySelectorAll('#settings .settings-sec:not([hidden])').length") === 1, "Settings is in sections, one shown at a time", await b.text("#settings-nav"));
  ok(await b.evaluate(`document.querySelector('[data-key="rules.edits"] .setting-label').textContent.startsWith('Changing a file') && document.querySelector('[data-key="rules.edits"] .setting-key .mono').textContent === 'rules.edits'`)
    && await b.evaluate("document.querySelectorAll('#settings .setting-save').length") === 0, "each setting has a plain label first and its key beneath, and no Save button of its own");
  ok(/Nothing: agents reach no network/.test(await b.evaluate(`document.querySelector('[data-key="agent.egress"]').textContent`)) && /WORKROOM_AGENT_EGRESS decides this/.test(await b.evaluate(`document.querySelector('[data-key="agent.egress"]').textContent`)),
    "the network list shows what agents reach now, and says when the environment decides it over the file", await b.evaluate(`document.querySelector('[data-key="agent.egress"]').textContent`));
  await b.click('#settings-nav [data-section="agent"]');
  await b.type('[data-key="agent.tools"] input', `${base}/tools`); await b.click('[data-key="agent.tools"] .setting-list button[data-fid$=":addbtn"]');
  await b.until("!document.querySelector('#settings-consent').hidden && /Saved/.test(document.querySelector('[data-key=\"agent.tools\"] .setting-label').textContent)", "the setting to be saved");
  ok(fs.readFileSync(`${base}/settings.toml`, "utf8").includes(`${base}/tools`) && /used from the next turn/.test(await b.text('[data-key="agent.tools"] .setting-label'))
    && await b.evaluate("document.querySelector('#settings-restart').hidden") && /Before you start/.test(await b.text("#settings-consent")) && await b.evaluate("document.querySelector('#toast').hidden"),
    "a saved setting is in the file, says on its row that it is used from the next turn, waits for no restart, and one bar says Before you start asks again first; no toast", await b.text("#settings-consent"));
  // The accounts to go on with at a usage limit: a list with nothing in it at first (its default is a word, none), added
  // to one name at a time.
  const fallbackItems = () => b.evaluate(`[...document.querySelectorAll('[data-key="agent.fallback"] .chip')].map((e) => e.dataset.item).join(',')`);
  ok((await fallbackItems()) === "" && /None\./.test(await b.text('[data-key="agent.fallback"] .chips')), "the fallback list starts empty: its default's words are no item of it", await fallbackItems());
  for (const name of ["claude", "b"]) {
    await b.type('[data-key="agent.fallback"] input', name); await b.click('[data-key="agent.fallback"] .setting-list button[data-fid$=":addbtn"]');
    await b.until(`[...document.querySelectorAll('[data-key="agent.fallback"] .chip')].some((e) => e.dataset.item === ${JSON.stringify(name)})`, `${name} in the fallback list`, 10000).catch(() => {});
  }
  ok(/fallback = "claude,b"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")) && (await fallbackItems()) === "claude,b" && !(await b.evaluate(`!!document.querySelector('[data-key="agent.fallback"] .setting-error')`)),
    "two accounts added one at a time are saved as agent.fallback = claude,b, with nothing refused", `${await fallbackItems()} ${await b.text('[data-key="agent.fallback"]')}`);
  // Keeping agents ready between turns: off by default, a number of minutes typed in, used from the next turn, with
  // nothing asked again (a kept program is held still; it can do nothing it could not do in a turn).
  await b.type('[data-key="agent.warm_minutes"] input', "5"); await b.evaluate(`document.querySelector('[data-key="agent.warm_minutes"] input').blur()`);
  await b.until(`/Saved/.test(document.querySelector('[data-key="agent.warm_minutes"] .setting-label').textContent)`, "the minutes to be saved");
  ok(/warm_minutes = "5"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")) && /used from the next turn/.test(await b.text('[data-key="agent.warm_minutes"] .setting-label'))
    && /Keep agents ready between turns for/.test(await b.text('[data-key="agent.warm_minutes"] .setting-label')),
    "agents are kept ready between turns for the minutes typed on the Agent settings, saved to the file and used from the next turn", await b.text('[data-key="agent.warm_minutes"]'));
  await b.click('#settings-nav [data-section="rules"]');
  await b.click('[data-key="rules.commands"] button[data-value="deny"]');
  await b.until(`document.querySelector('[data-key="rules.commands"] button[data-value="deny"]').getAttribute('aria-pressed') === 'true'`, "the rule to be saved");
  await b.until(`/stricter now, looser next turn/.test(document.querySelector('[data-key="rules.commands"] .setting-label').textContent)`, "the rule's row to say when it is used");
  ok(/commands = "deny"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")) && await b.evaluate("document.querySelector('#settings-restart').hidden"),
    "a rule is one click of Allow, Ask or Deny, saved to the file and used at once", await b.text('[data-key="rules.commands"]'));
  await b.until("fetch('/api/state').then((r) => r.json()).then((s) => s.agent.rules.commands === 'deny')", "the running program to use the rule");
  ok(true, "the running program uses the saved rule, with no restart");
  await b.click('#settings-nav [data-section="general"]');
  await b.type('[data-key="port"] input', "not a port"); await b.evaluate(`document.querySelector('[data-key="port"] input').blur()`);
  await b.wait('[data-key="port"] .setting-error', 5000);
  ok(/not a port number/.test(await b.text('[data-key="port"] .setting-error')) && await b.evaluate("document.querySelector('#toast').hidden"), "a refused value is said on its own row, not in a toast", await b.text('[data-key="port"]'));
  await b.click('#settings-nav [data-section="rules"]');
  await shot("settings.png");
  // Only where the page is served from waits for a start. Changed in the file (it is not changed from the page), the
  // restart bar says so, and starts Workroom again, in the same process: the page comes back by itself.
  ok(await b.evaluate("fetch('/api/settings').then((r) => r.json()).then((v) => !v.restart)"), "nothing saved so far waits for a restart");
  fs.writeFileSync(`${base}/settings.toml`, `host = "127.0.0.1"\n${fs.readFileSync(`${base}/settings.toml`, "utf8")}`);
  await b.click("#settings-close"); await b.click("#settings-open"); await b.wait("#settings:not([hidden]) .setting", 5000);
  ok(await b.evaluate("!document.querySelector('#settings-restart').hidden") && /next start/.test(await b.text("#settings-restart")), "a changed page address waits for a restart, and the bar says so", await b.text("#settings-restart"));
  const waited = await b.evaluate("fetch('/api/settings').then((r) => r.json()).then((v) => v.restart)");
  await b.click("#settings-restart .rb-go");
  await b.until("!document.querySelector('#consent').hidden && /changed/.test(document.querySelector('#consent-changed').textContent)", "the page to come back after the restart", 40000);
  ok(waited === true && await b.evaluate("fetch('/api/settings').then((r) => r.json()).then((v) => !v.restart)") && /workroom\.restart/.test(await b.evaluate("fetch('/api/record?limit=50').then((r) => r.text())")),
    "Restart Workroom starts it again, writes it to the record, and \"Before you start\" still asks about the tool folder");
  await b.click("#consent-accept"); await b.until("document.querySelector('#consent').hidden", "the acceptance");
  // The look and notifications are this browser's own, in Settings too: light, dark, or as the system is.
  await b.click("#settings-open"); await b.click('#settings-nav [data-section="general"]');
  await b.click('[data-key="browser.theme"] button[data-value="light"]');
  const lightBg = await b.evaluate("getComputedStyle(document.body).backgroundColor");
  await b.click('[data-key="browser.theme"] button[data-value="dark"]');
  const darkBg = await b.evaluate("getComputedStyle(document.body).backgroundColor");
  ok(lightBg === "rgb(246, 246, 246)" && darkBg === "rgb(18, 18, 18)" && await b.evaluate("localStorage.getItem('workroom.theme')") === "dark", "Settings offers a light and a dark look, kept in this browser", `${lightBg} ${darkBg}`);
  await b.click('[data-key="browser.theme"] button[data-value="system"]');
  ok(await b.evaluate("!document.documentElement.dataset.theme && !localStorage.getItem('workroom.theme')"), "and goes back to following the system");
  ok(await b.evaluate("!!document.querySelector('[data-key=\"browser.notify\"]') && !document.querySelector('#notify-toggle')"), "notifications are turned on in Settings, not from a pill in the top bar");
  await b.click("#settings-close");
  // The top bar says where agents run in words, the detail in a popover.
  ok(/^Sandboxed, no network$/.test(await b.text("#agent-line")) && /Record verified/.test(await b.text("#record-pill")), "the top bar says \"Sandboxed, no network\" and \"Record verified\", not the program's own terms", `${await b.text("#agent-line")} | ${await b.text("#record-pill")}`);
  await b.click("#agent-line"); await b.until("document.querySelector('#wall-pop').matches(':popover-open')", "the sandbox popover");
  ok(/in a sandbox/.test(await b.text("#wall-pop")) && /Rules/.test(await b.text("#wall-pop")) && /none at all/.test(await b.text("#wall-pop")), "its popover has the detail, in plain words", await b.text("#wall-pop"));
  await b.evaluate("document.querySelector('#wall-pop').hidePopover()");

  // A project is checked before it is added: what a task's copy holds, and what would go wrong in it.
  await b.type("#project-path", repo); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) [data-check=repository]", 10000);
  ok(/__pycache__/.test(await b.text("[data-check='build output']")) && /look at this/.test(await b.text("[data-check='build output']")), "the first-project check says that Python build output would be committed", await b.text("#pc-body"));
  ok(await b.evaluate("!document.querySelector('#pc-add').disabled") && (await b.evaluate("document.querySelectorAll('#projects .project').length")) === 0, "the check adds nothing; its Add button does", await b.text("#pc-body"));
  await b.evaluate("document.querySelector('#toast').hidden = true"); await shot("first-project.png");
  await b.click("#pc-add"); await b.until("document.querySelector('#project-check').hidden && document.querySelectorAll('#projects .project').length === 1", "the project to be added");
  // The project's check: the Tasks view's row says there is none and leads to the project's settings, where the person
  // writes it beside the rest of what the project sets of its own.
  await b.evaluate("location.hash = 'overview'"); await b.wait("#no-tasks:not([hidden])", 5000);
  ok(/No tasks yet/.test(await b.text("#no-tasks")) && /Nothing here/.test(await b.text("#board")), "with a project and no task, the Overview says so with a New task button, and the board's columns say they are empty", await b.text("#view-overview"));
  await b.evaluate("location.hash = 'tasks'"); await b.wait("#project-table .check-edit", 5000);
  ok(/No tasks yet/.test(await b.text("#task-table")) && await b.text("#task-table button") === "New task", "the Tasks view with no task says so, with one button", await b.text("#task-table"));
  ok(await b.text("#project-table .p-check") === "none\nSet one" && !(await b.evaluate("!!document.querySelector('#project-table input')")), "the project's row says it has no check, with no box to edit there", await b.text("#project-table .p-check"));
  await b.click("#project-table .check-edit");
  await b.wait("#project-settings:not([hidden]) #ps-check", 10000);
  ok(await b.evaluate("document.activeElement?.id") === "ps-check-command", "Set one opens the project's settings at its check, the command's box ready to type in", await b.evaluate("document.activeElement?.id"));
  await b.type("#ps-check-command", "test -f a.txt"); await b.click("#ps-check-save");
  await b.until("/runs it after each turn/.test(document.querySelector('#toast').textContent)", "the check command to be saved");
  ok(await b.evaluate("document.querySelector('#ps-check-command').value") === "test -f a.txt", "a check command is set in the project's settings");
  await b.type("#ps-check-carry", "node_modules, web/vendor/"); await b.click("#ps-check-save");
  await b.until("document.querySelector('#ps-check-carry')?.value === 'node_modules,web/vendor'", "the folders to carry in to be saved");
  ok(true, "beside it, the folders the check carries in from the work are kept, tidied");
  // When the check runs by itself: after each turn, or only when asked (Run the check on a task).
  await b.click("#ps-check-asked"); await b.click("#ps-check-save");
  await b.until("/runs it when you ask/.test(document.querySelector('#toast').textContent)", "the check to be set to run when asked");
  ok(await b.evaluate("fetch('/api/state').then((r) => r.json()).then((s) => s.projects[0].check_when)") === "asked"
    && /project\.check_when/.test(await b.evaluate("fetch('/api/record?limit=50').then((r) => r.text())")),
    "the check can be set to run only when asked, beside the command, and the record says so");
  await b.click("#ps-check-asked"); await b.click("#ps-check-save");
  await b.until("fetch('/api/state').then((r) => r.json()).then((s) => s.projects[0].check_when === 'turn')", "the check to run after each turn again");
  ok(true, "and back to after each turn");
  await b.click("#ps-close");
  await b.until("/test -f a.txt/.test(document.querySelector('#project-table .p-check')?.innerText ?? '')", "the row to show the check");
  ok(/test -f a\.txt\s*Change/.test(await b.text("#project-table .p-check")) && /carries node_modules,web\/vendor/.test(await b.text("#project-table .p-check")), "the project's row then shows the check in short, with Change", await b.text("#project-table .p-check"));
  ok(!/Check main|not checked yet/.test(await b.text("#project-table")), "the project's base branch is not checked: there is no result and no button beside the project", await b.text("#project-table"));
  await shot("project-check.png");
  await b.click("#record-pill"); await b.until("document.querySelector('#record-pop').matches(':popover-open') && /entries, each chained/.test(document.querySelector('#record-pop').textContent)", "the record popover");
  ok(/It checks out/.test(await b.text("#record-pop")), "the record button's popover says how many entries there are and that they check out", await b.text("#record-pop"));
  await b.click("#record-pop .rec-open"); await b.wait("#verify-all-banner", 10000);
  ok(/checks out/.test(await b.text("#verify-all-banner")) && /Added a project/.test(await b.text("#record-all-body")) && /Set commands to Deny/.test(await b.text("#record-all-body")) && /^You$/m.test(await b.text("#record-all-body .r-who")),
    "the record is read as sentences: who, and what they did", await b.text("#record-all-body"));
  // The server's list of actions comes once; until then an entry the page has no sentence of its own for reads as its name.
  const bare = "[...document.querySelectorAll('#record-all-body tr[data-action]')].filter((r) => r.querySelector('summary').firstChild.textContent.toLowerCase() === r.dataset.action.replace(/[._]/g, ' ')).map((r) => r.dataset.action)";
  await b.until(`${bare}.length === 0`, "every entry to be said in words", 5000).catch(() => {});
  ok((await b.evaluate(bare)).length === 0, "every entry is said in words, none by its bare name", JSON.stringify(await b.evaluate(bare)));
  await b.evaluate("document.querySelector('#record-all-body tr[data-action=\"project.add\"] summary').click()");
  ok(/project\.add/.test(await b.text("#record-all-body tr[data-action=\"project.add\"] .r-raw")), "each entry folds out to show what was written, as written", await b.text("#record-all-body tr[data-action=\"project.add\"]"));

  // A project's own settings: beside the project, saved under it in the same file, used from the next start.
  await b.evaluate("location.hash = 'tasks'"); await b.wait("#project-table .project-settings-open", 5000);
  await b.click("#project-table .project-settings-open"); await b.wait("#project-settings:not([hidden]) .setting", 5000);
  // The settings of the table a project may set, and beside them its check's three boxes (`check.*`).
  ok(await b.evaluate("document.querySelectorAll('#project-settings .setting:not([data-key^=\"check.\"]):not([data-key=\"after_finish\"])').length") === 10
    && await b.evaluate("document.querySelectorAll('#project-settings #ps-check .setting[data-key^=\"check.\"]').length") === 4 && /inherits every project's: Deny/.test(await b.text("#ps-body")),
    "a project's settings list what it may set and, where it sets nothing, what every project has", await b.text("#ps-body"));
  await b.click('#ps-body [data-key="rules.commands"] button[data-value="allow"]');
  await b.until("/this project's own/.test(document.querySelector('#ps-body [data-key=\"rules.commands\"]').textContent)", "the project's rule to be saved");
  const file = fs.readFileSync(`${base}/settings.toml`, "utf8");
  ok(file.includes(`[projects."${repo}"]`) && /rules\.commands = "allow"/.test(file) && /commands = "deny"/.test(file) && /this project's own/.test(await b.text("#ps-body")),
    "a project's own rule is saved under the project, beside the rule every project has", file);
  // The word a workflow's schedule names the project by is set here too, and taken away.
  ok(/No schedule makes items in this project/.test(await b.text("#ps-intake")), "a project's settings say no schedule makes items in it yet", await b.text("#ps-intake"));
  await b.type("#ps-intake-word", "nightly");
  await b.click("#ps-intake-save");
  await b.until("/names the word nightly/.test(document.querySelector('#ps-intake')?.innerText ?? '')", "the word to be saved");
  ok(/intake = "nightly"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")), "the word is saved under the project, as the terminal command saves it");
  // Another word takes the one it carries away: asked first, as Schedules asks.
  await b.type("#ps-intake-word", "weekly");
  await b.click("#ps-intake-save");
  await b.until("!!document.querySelector('[data-slot=alert-dialog-content]')", "the question before the word is replaced");
  const replaceAsked = await b.text("[data-slot=alert-dialog-content]");
  ok(/This project carries the word nightly now/.test(replaceAsked) && /Giving it weekly takes nightly away/.test(replaceAsked),
    "giving the project another word asks first, saying the word it carries now is taken away", replaceAsked);
  await confirmWith("Cancel");
  ok(/intake = "nightly"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")), "Cancel keeps the word it carries");
  await b.click("#ps-intake-save");
  await confirmWith("Give it weekly");
  await b.until("/names the word weekly/.test(document.querySelector('#ps-intake')?.innerText ?? '')", "the new word to be saved");
  ok(/intake = "weekly"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")), "Give it saves the new word");
  await b.click("#ps-intake-clear");
  await b.until("/No schedule makes items/.test(document.querySelector('#ps-intake')?.innerText ?? '')", "the word to be taken away");
  ok(!/intake =/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")), "Take it away takes the word out of the settings file");
  await shot("project-settings.png");
  await b.click("#ps-close");
  // The Sandbox page says what agents can and can't do in the words of "Before you start", with where to change each
  // part, and each project that differs from the rest.
  await b.evaluate("location.hash = 'sandbox'"); await b.wait("#sandbox-all .cs-picture", 5000);
  await b.until("/Running a command: Allow \\(every project: Deny\\)/.test(document.querySelector('#sandbox-projects').textContent)", "the project's own rule on the Sandbox page");
  ok(/Agents can't/.test(await b.text("#sandbox-all")) && /Changed since you accepted it: the settings of a project/.test(await b.text("#sandbox-consent")) && await b.evaluate("document.querySelectorAll('#sandbox-all [data-change]').length") === 3,
    "the Sandbox page shows what agents can and can't do, that a project's rule lets its agents do more than was accepted, and buttons to change each part", await b.text("#sandbox-all"));
  await b.click("#sandbox-consent button"); await b.wait("#consent:not([hidden])", 5000);
  await b.click("#consent-accept"); await b.until("document.querySelector('#consent').hidden && /You accepted this/.test(document.querySelector('#sandbox-consent').textContent)", "the acceptance on the Sandbox page");
  ok(true, "read and accepted from the Sandbox page, it says so, with no restart");
  await b.click('#sandbox-all [data-change="network"]'); await b.wait('#settings:not([hidden]) .settings-sec[data-section="network"]:not([hidden])', 5000);
  ok(true, "its Network button opens Settings at the network");
  await b.click("#settings-close");
  await shot("sandbox.png");

  await b.click("#task-new", 10000);
  // The task's lists are the page's one menu: a line of help under each choice, a check by the chosen one, and no
  // browser's own select anywhere in the form.
  const models = await menuOf("#task-model"), edits = await menuOf("#task-mode");
  ok(models.length === 4 && models.every(([, help]) => !!help) && edits[0][0] === "Ask me each time" && edits.every(([, help]) => !!help)
    && /Ask me each time/.test(await b.text("#task-mode button")) && !(await b.evaluate("!!document.querySelector('#task-dialog select')"))
    && !/\(null\)|null/.test(JSON.stringify([...models, ...edits])),
    "the lists to choose from explain each choice and show no raw value", JSON.stringify([models, edits]));
  // The agent is named even with no other to choose, and the model menu names the agent's default as the agent said it.
  ok(await b.evaluate("document.querySelector('#task-kind').dataset.disabled === '' && !document.querySelector('#task-kind button')") && /Claude Code/.test(await b.text("#task-kind"))
    && /Settings/.test(await b.evaluate("document.querySelector('#task-kind').title"))
    && models[0][0] === "Default (recommended)",
    "the New task form names its agent, says where more come from, and names the agent's default model", JSON.stringify(models));
  await b.type("#task-title", "One"); await b.type("#task-prompt", "say hello"); await pick("#task-mode", "Allow in the sandbox"); await b.click("#task-create");
  await b.until("/Goes ahead\\s*file edits/.test(document.querySelector('#d-facts').textContent)", "the task to open");
  ok(/^One$|One/.test(await b.text("#t-title")) && !/branch|allowed/.test(await b.text("#t-meta")), "a task's header names its project, not its branch or rules", await b.text("#t-meta"));
  await b.click("#task-new");
  ok(await mode() === "ask", "letting an agent edit without asking is not carried over to the next task");
  await pick("#task-mode", "Allow in the sandbox"); await b.click("#task-cancel"); await b.click("#task-new");
  ok(await mode() === "ask", "and not after Cancel either");

  await b.type("#task-title", "Two"); await b.type("#task-prompt", "write a.txt <b>hello</b>\nask Which word?|alpha|beta\nsay <img src=x onerror=alert(1)>"); await b.click("#task-create");
  await b.until("document.querySelector('#t-key').dataset.id === '2' && !document.querySelector('#task').hidden", "the second task to open");
  // Commands are refused by the rules set above, so nothing goes ahead, not even a command that only reads.
  ok(/Goes ahead\s*nothing: it asks first/.test(await b.text("#d-facts")), "a task's details say what goes ahead without asking", await b.text("#d-facts"));
  // What waits on the person: counted in the tab's title, and a notification when the page is not in view.
  await b.evaluate(`(() => { window.__notes = []; window.Notification = class { static permission = "default"; static requestPermission() { Notification.permission = "granted"; return Promise.resolve("granted"); } constructor(t, o) { window.__notes.push([t, o?.body ?? ""]); } }; })()`);
  await b.click("#settings-open"); await b.click('#settings-nav [data-section="general"]');
  await b.click('[data-key="browser.notify"] button[data-value="on"]'); await b.until(`document.querySelector('[data-key="browser.notify"] button[data-value="on"]').getAttribute('aria-pressed') === 'true'`, "notifications to be on");
  await b.click("#settings-close");
  await b.evaluate("Object.defineProperty(document, 'hidden', { configurable: true, get: () => true })");
  await b.click("#act-start");
  // The Overview shows what the agent asks, and answers it without opening the task.
  await b.evaluate("location.hash = 'overview'");
  await b.wait(".need[data-task='2'] .need-always", 30000);
  await b.until("document.title.startsWith('(1) ')", "the title to count the request");
  await b.until("window.__notes.length > 0", "the notification");
  const notes = await b.evaluate("window.__notes");
  ok(/^Two asks to use Write$/.test(notes[0][0]) && /a\.txt/.test(notes[0][1]), "a request that waits is counted in the tab's title, and is a notification while the page is not in view", JSON.stringify(notes));
  await b.evaluate("delete document.hidden");
  ok(/asks to edit/.test(await b.text(".need[data-task='2']")) && /a\.txt/.test(await b.text(".need[data-task='2']")), "the Overview says what a waiting agent asks", await b.text("#needs-cards"));
  ok(/One/.test(await b.text("[data-col=new]")) && await b.evaluate("document.querySelector('#needs-count').textContent") === "1", "the board and the left column say where each task stands", await b.text("#board"));
  await shot("overview.png");
  // On a phone the page opens on what needs you, with a tab bar instead of the left column.
  await b.viewport(390, 844); await b.evaluate("location.hash = 'needs'");
  await b.wait("#needs-list .need[data-task='2'] .need-allow", 10000);
  ok(await b.evaluate("getComputedStyle(document.querySelector('#tabbar')).display === 'grid'") && !(await b.visible("#side")) && /1/.test(await b.text("#tab-needs-n")), "on a phone, a tab bar replaces the left column and counts what needs you");
  await shot("phone.png");
  // Tables are a card a row on a phone: no column squeezed to a few letters a line.
  await b.evaluate("location.hash = 'record'"); await b.wait("#record-all-body table.record tr td.detail", 10000);
  ok(await b.evaluate("(() => { const d = [...document.querySelectorAll('#record-all-body td.detail')].filter((e) => e.textContent.trim()); return d.length > 0 && d.every((e) => e.getBoundingClientRect().width > 300) && document.scrollingElement.scrollWidth <= innerWidth; })()"),
    "on a phone the record is one card an entry, its detail the width of the screen");
  await b.evaluate("location.hash = 'tasks'"); await b.wait("#task-table table.tasks .t-title", 10000);
  ok(await b.evaluate("[...document.querySelectorAll('#task-table .t-title')].every((e) => e.getBoundingClientRect().width > 250)"), "on a phone a task's title has the width of the screen");
  // Starting a task and answering one: New task is in the tab bar, a task's next steps sit under its title, and the
  // reply box stays in view above the tab bar.
  ok(await b.visible("#tab-new"), "on a phone the tab bar offers New task");
  await b.click("#tab-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok(true, "New task in the tab bar opens the new-task dialog");
  await b.click("#task-cancel");
  await b.evaluate("location.hash = 'task-2'"); await b.until("!document.querySelector('#task').hidden", "the task on a phone");
  await b.until("document.querySelectorAll('#t-actions button').length > 0 || document.querySelector('#act-stop').hidden === false", "the task's buttons");
  ok(await b.evaluate("(() => { const shown = ['act-start', 'act-retry', 'act-stop', 'act-merge'].filter((id) => !document.getElementById(id).hidden); const here = [...document.querySelectorAll('#t-actions button')].map((x) => x.dataset.for); return here.length === shown.length && shown.every((id) => here.includes(id)) && document.querySelector('#t-actions').getBoundingClientRect().bottom < innerHeight; })()"),
    "on a phone a task's next steps are under its title, in view", await b.text("#t-actions"));
  ok(await b.evaluate("(() => { const r = document.querySelector('#followup').getBoundingClientRect(), t = document.querySelector('#tabbar').getBoundingClientRect(); return r.top > 0 && r.bottom <= t.top; })()"), "on a phone the reply box is in view above the tab bar");
  // The task's details: a sheet behind Info, not a long scroll below the conversation.
  ok(await b.evaluate("document.querySelector('#details').offsetParent === null") && await b.visible("#t-info"), "on a phone a task's details are behind an Info button");
  await b.click("#t-info");
  ok(await b.evaluate("(() => { const d = document.querySelector('#details').getBoundingClientRect(); return d.height > 100 && d.bottom > innerHeight - 120 && /Branch/.test(document.querySelector('#details').innerText); })()"), "Info opens the details as a sheet from the bottom");
  await shot("phone-info.png");
  await b.click("#details-close");
  // More: the side column as a sheet, with a box to find a task, Settings at its bottom left, and the record and the
  // sandbox in the corner's menu, which the tab bar has no room for.
  const SHEET = "[data-slot=sidebar][data-mobile=true]";
  await b.click("#tab-more"); await b.wait(`${SHEET} #more-find`, 5000);
  await b.type("#more-find", "two");
  ok(await b.evaluate("document.querySelectorAll('#more-found [data-task]').length") === 1 && /Settings/.test(await b.text(SHEET)) && /Needs you/.test(await b.text(SHEET)), "on a phone More opens the side column, which finds a task by its words and offers Settings", await b.text(SHEET));
  await shot("phone-more.png");
  await b.click("#more-found [data-task='2']"); await b.until(`!document.querySelector('${SHEET}') && document.querySelector('#t-key').dataset.id === '2'`, "the task found under More");
  await b.click("#tab-more"); await b.wait(`${SHEET} #corner-more`, 5000); await b.click("#corner-more"); await b.wait("[data-slot=dropdown-menu-content] [data-view=sandbox]", 5000);
  ok(/Record/.test(await b.text("[data-slot=dropdown-menu-content]")) && /Sandbox/.test(await b.text("[data-slot=dropdown-menu-content]")), "its corner menu offers the record and the sandbox", await b.text("[data-slot=dropdown-menu-content]"));
  await b.click("[data-slot=dropdown-menu-content] [data-view=sandbox]"); await b.until(`location.hash === '#sandbox' && !document.querySelector('${SHEET}')`, "the sandbox from the corner menu");
  await b.click("#tab-more"); await b.wait(`${SHEET} #settings-open`, 5000); await b.click("#settings-open"); await b.wait("#settings:not([hidden])", 5000);
  ok(true, "Settings opens from More on a phone"); await b.click("#settings-close");
  await b.viewport(); await b.evaluate("location.hash = 'overview'"); await b.wait(".need[data-task='2'] .need-always", 10000);
  await b.click(".need[data-task='2'] .need-always");
  await b.evaluate("location.hash = 'task-2'"); await b.until("!document.querySelector('#task').hidden", "the task to open from the address");
  await b.wait(".q-own", 20000); await b.type(".q-own", "gamma"); await shot("question.png"); await b.click(".q-send"); await ready();
  await b.until("/the answer was: gamma/.test(document.querySelector('#stream').textContent)", "the answer to reach the agent");
  ok(true, "a question can be answered in the person's own words");
  await b.until("document.title === 'Workroom'", "the title to have nothing waiting");
  ok(true, "with nothing waiting the title is plain again");
  await b.until("/Goes ahead[\\s\\S]*Write/.test(document.querySelector('#d-facts').textContent)", "the details to follow");
  await b.until("/check passed/.test(document.querySelector('#t-check').textContent)", "the check after the turn", 30000);
  ok(/test -f a\.txt/.test(await b.evaluate("document.querySelector('#t-check .pill').title")) && /The check passed/.test(await b.text("#stream")), "after the turn the task shows how the check went, with the command it ran under the pointer", await b.text("#t-check"));
  ok(/<img src=x/.test(await b.text("#stream")) && await b.evaluate("document.querySelectorAll('#stream img, #stream b').length") === 0, "what an agent writes is shown as text, not as markup");
  // The task as a conversation: what you sent under your name, the agent's steps as rows, and a panel of what it changed.
  ok(/write a\.txt/.test(await b.text("#stream .msg.you")) && await b.evaluate("document.querySelectorAll('#stream .step').length") >= 1, "the conversation shows what you sent and the agent's steps", await b.text("#stream"));
  ok(await b.evaluate("(() => { const g = document.querySelector('#stream details.steps'); return !!g && !g.open && !g.querySelector('.step').checkVisibility() && /Wrote a\\.txt/.test(g.querySelector('summary').textContent) && /you allowed it/.test(g.querySelector('.step-tag').textContent); })()")
    && /<img src=x/.test(await b.text("#stream")) && !/asks to use|allowed by you/.test(await b.text("#stream")),
    "the agent's steps fold into one line in words; what it said shows in full; a request and its answer are one step",
    await b.evaluate("JSON.stringify([...document.querySelectorAll('#stream details.steps')].map((g) => [g.open, g.querySelector('summary').textContent, [...g.querySelectorAll('.step')].map((x) => x.textContent)]))"));
  await b.evaluate("document.querySelector('#stream details.steps').open = true");
  await b.click("#stream .step.has-out .step-line");
  ok(/File created/.test(await b.evaluate("document.querySelector('#stream .step.has-out .step-out').textContent")) && await b.evaluate("!document.querySelector('#stream .step.has-out .step-out').hidden"), "a step opens to show what its tool gave back");
  await b.until("/a\\.txt/.test(document.querySelector('#d-files').textContent)", "the details panel to list the changed file");
  ok(/\+1 −0 · 1 file/.test(await b.text("#d-status")) && !/review/i.test(await b.text("#d-status")) && /Write/.test(await b.text("#d-facts")), "the details panel says what changed, and names no review", await b.text("#details"));
  await shot("task.png");

  await b.evaluate("document.querySelector('[data-tab=changes]').click()"); await b.until("/<b>hello/.test(document.querySelector('#diff').textContent)", "the diff");
  ok(/a\.txt/.test(await b.text("#rv-files")) && /Finishing takes/.test(await b.text(".finish-bar")) && await b.evaluate("document.querySelector('#details').offsetParent === null"), "Review & finish lists the files and says what Finish takes", await b.text("#pane-changes"));
  ok(/check passed/.test(await b.text("#rv-tested")) && /test -f a\.txt/.test(await b.text("#rv-tested")) && /the commit you read/.test(await b.text("#rv-tested")), "Review & finish says how the work was tested: the project's check, on the commit read", await b.text("#rv-tested"));
  await shot("changes.png");
  // The branch moves on after the person looked, without the page being told.
  const worktree = `${base}/data/worktrees/t2`;
  fs.writeFileSync(`${worktree}/later.txt`, "later\n");
  git(worktree, "add", "-A"); git(worktree, "commit", "-q", "-m", "later");
  ok(await b.evaluate("!document.querySelector('#fin-merge').hidden && !document.querySelector('#act-merge').hidden && ['act-review', 'act-anyway', 'fin-anyway', 'fin-sendback', 'act-sendback', 'sendback-note', 'rv-verdict', 'review-body'].every((id) => !document.getElementById(id))")
    && !/review|second agent|send back/i.test(await b.text(".rv-review")) && !/Ask for review|Send back/.test(await b.text("#task")),
    "work that rests can be finished at once: there is one Finish, and no button, field or word of a review by a second agent", await b.text(".rv-review"));
  await b.click("#act-merge"); await confirmWith("Add to main"); await b.until("/not the one you were looking at/.test(document.querySelector('#toast').textContent)", "the refusal");
  ok(!fs.existsSync(`${repo}/a.txt`), "a merge is refused when the change moved on after the person looked at it");

  // The base branch moves on in the project folder too: Review & finish says where a finish puts the work now.
  const baseWas = git(repo, "rev-parse", "HEAD").trim();
  fs.writeFileSync(`${repo}/other.txt`, "other\n");
  git(repo, "add", "other.txt"); git(repo, "commit", "-q", "-m", "other work on main");
  const baseNow = git(repo, "rev-parse", "HEAD").trim();

  // The next turn of the agent brings the page up to where the branch is.
  await b.evaluate("document.querySelector('[data-tab=session]').click()");
  await b.write(ED, "say nothing more to change"); await b.click("#followup-send"); await b.until("/nothing more to change/.test(document.querySelector('#stream').textContent)", "the follow-up's answer", 40000); await ready();
  await b.evaluate("document.querySelector('[data-tab=changes]').click()"); await b.until("/later.txt/.test(document.querySelector('#diff').textContent)", "the new diff");
  await b.until("/^Finish [0-9a-f]{7}$/.test(document.querySelector('#fin-merge').textContent)", "the Finish of the commit that is read now");
  ok(true, "read again, Finish names the commit that was read");
  ok((await b.text("#diff-head")).includes(`→ main @ ${baseNow.slice(0, 7)}, where it is now (the task started from ${baseWas.slice(0, 7)})`),
    "Review & finish shows the base branch where it is now, and the commit the task started from", await b.text("#diff-head"));
  await b.evaluate("document.querySelector('#rv-files [data-file=\"later.txt\"]').click()");
  ok(/later/.test(await b.text("#diff")) && !/hello/.test(await b.text("#diff")), "one file's diff is shown on its own", await b.text("#diff"));
  await shot("review.png");
  // Finish asks first, in the page's own confirm, naming what it merges; Not yet merges nothing.
  await b.click("#fin-merge"); await b.wait("[data-slot=alert-dialog-content]", 10000);
  const asked = await b.text("[data-slot=alert-dialog-content]");
  ok(/^Add this task's work to main\?/.test(asked) && /\(\S+ at [0-9a-f]{7}\) goes into main in the project folder: 2 files changed\. In git words: \d+ commits?, a merge of the branch with a merge commit on main/.test(asked)
    && await b.evaluate("document.querySelector('#fin-merge').textContent.endsWith(document.querySelector('[data-slot=alert-dialog-content]').innerText.match(/at ([0-9a-f]{7})/)[1])"),
    "Finish asks first, naming the branch, the commit read, the base branch, and how many commits and files", asked);
  await shot("finish-confirm.png");
  await confirmWith("Not yet");
  ok(!fs.existsSync(`${repo}/later.txt`), "Not yet merges nothing");
  await b.click("#fin-merge"); await confirmWith("Add to main"); await b.until("document.querySelector('#t-state').textContent === 'finished'", "the finish");
  ok(fs.existsSync(`${repo}/a.txt`) && fs.existsSync(`${repo}/later.txt`) && fs.existsSync(`${repo}/other.txt`), "looked at again, it is merged, onto the base branch as it is now");
  await b.evaluate("document.querySelector('[data-tab=record]').click()"); await b.wait("#verify-banner.ok", 10000);
  await shot("record.png");
  await b.reload(); await b.until("document.readyState === 'complete' && document.querySelector('#t-key').dataset.id === '2' && !document.querySelector('#task').hidden", "the task to open again");
  ok(true, "a reload opens the same task again");
  ok(await b.evaluate("document.querySelector('#t-key').textContent") === await b.evaluate("document.querySelector('#t-meta').textContent.split('  ·  ')[0]"),
    "the task is called by its project and title, not by a number");
  await b.evaluate("document.querySelector('[data-tab=session]').click()");
  await b.until(`/keep going/.test(document.querySelector("${ED}")?.getAttribute('aria-placeholder') ?? '')`, "the finished task's reply box");
  ok(await b.evaluate(`document.querySelector("${ED}").getAttribute('contenteditable')`) === "true",
    "a finished task's reply box stays open: a message picks the work up again");

  // Jump: a command menu under the box. Typing narrows tasks and commands; arrows move; Enter takes the marked one.
  const key = (k) => b.evaluate(`document.querySelector('#jump').dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)}, bubbles: true, cancelable: true }))`);
  await b.evaluate("location.hash = 'overview'"); await b.type("#jump", "");
  await b.wait("#jump-menu:not([hidden]) .jump-item", 5000);
  ok(await b.evaluate("document.querySelectorAll('#jump-menu [data-command]').length") >= 8 && /Settings/.test(await b.text("#jump-menu")), "the jump box opens a menu of tasks and commands", await b.text("#jump-menu"));
  await b.type("#jump", "one");
  ok(await b.evaluate("document.querySelector('#jump-menu .jump-item.on')?.dataset.task") === "1" && await b.evaluate("document.querySelector('#jump').getAttribute('aria-activedescendant')") === "jump-0",
    "typing narrows it to the tasks that match, the first one marked", await b.text("#jump-menu"));
  await b.type("#jump", "zzzz");
  ok(/No task or command matches "zzzz"/.test(await b.text("#jump-menu")), "with nothing matching it says so", await b.text("#jump-menu"));
  await b.type("#jump", "sett"); await key("ArrowDown"); await key("ArrowUp");
  ok(await b.evaluate("document.querySelector('#jump-menu .jump-item.on')?.dataset.command") === "Settings", "the arrow keys move the mark", await b.text("#jump-menu"));
  await shot("jump.png");
  await key("Enter"); await b.wait("#settings:not([hidden])", 5000);
  ok(await b.evaluate("document.querySelector('#jump-menu').hidden && document.querySelector('#jump').value === ''"), "Enter runs the marked command and closes the menu");
  await b.click("#settings-close");
  await b.type("#jump", "t2"); await key("Enter");
  await b.until("document.querySelector('#t-key').dataset.id === '2' && !document.querySelector('#task').hidden", "the task taken from the menu");
  ok(true, "a task's number and Enter open that task");

  // The setup steps again, from Settings, on a machine that is set up: each step says what is true now.
  await b.click("#settings-open"); await b.click("#setup-open"); await b.wait("#setup:not([hidden])", 5000);
  await b.click("#su-next"); await b.wait(".su-check[data-check=bubblewrap]", 30000);
  ok(/agent program/.test(await b.text("#su-checks")) && !/\bport\b/.test(await b.text("#su-checks")), "setup shows the machine's checks", await b.text("#su-checks"));
  await shot("setup-checks.png");
  await b.click("#su-next"); await b.wait("#su-accounts li[data-account=claude]", 20000);
  ok(await b.evaluate("!!document.querySelector('#su-accounts li[data-account=claude][data-new-work=yes]')"), "setup lists the accounts, and says which one new work runs as", await b.text("#su-accounts"));
  await b.click("#su-next"); await b.wait("#su-rules [data-key='rules.other_tools'] button", 5000);
  ok(await b.evaluate("document.querySelectorAll('#su-rules .su-rule').length") === 4 && /Running a command/.test(await b.text("#su-rules")), "setup asks for the person's rules, in words", await b.text("#su-rules"));
  await pick("#su-rules [data-key='rules.other_tools']", "Deny");
  await b.until("/other_tools = \"deny\"/.test(document.querySelector('#su-file').textContent)", "the rule to be saved");
  ok(/other_tools = "deny"/.test(fs.readFileSync(`${base}/settings.toml`, "utf8")), "a rule chosen in setup is saved to the settings file");
  await b.click("#su-next"); await b.wait("#su-egress", 5000);
  await b.type("#su-egress", "example.org"); await b.click("#su-egress-add"); await b.wait("#su-network [data-item='example.org:443']", 5000);
  ok(/agent\.egress = "example\.org:443"/.test(await b.text("#su-file")) && /wins over the file/.test(await b.text("#su-network")) && !/\bnull\b/.test(await b.text("#su-network")), "the network step adds a place to the list, and says what wins over the file", await b.text("#su-network"));
  await shot("setup-network.png");
  await b.click("#su-next"); await b.until("/You have accepted this/.test(document.querySelector('#su-consent').textContent) && !document.querySelector('#su-consent-later').hidden", "the consent step");
  await b.click("#su-next"); await b.wait("#su-picker [data-pick=clone]", 5000);
  ok(await b.evaluate("document.querySelectorAll('#su-picker [data-pick]').length") === 4, "the project step offers found repositories, browsing, a clone and a new folder");
  await b.type("#su-path", repo); await b.click("#su-check"); await b.wait("#su-add", 10000);
  ok(/Already a project/.test(await b.text("#su-add")) && await b.evaluate("document.querySelector('#su-add').disabled"), "the project step checks a folder and knows it is already a project");
  await b.click("#su-next"); await b.click(".su-idea"); await b.until("document.querySelector('#su-next').textContent === 'Start the task'", "an idea to fill the prompt");
  await b.click("#su-next"); await b.until("document.querySelector('#t-key').dataset.id === '3' && /^Explain/.test(document.querySelector('#t-title').textContent)", "the first task to open");
  ok(await b.evaluate("document.querySelector('#setup').hidden"), "the last step makes the task and opens it");

  // The model menu is full before a task's first turn: Workroom asked the agent when it started.
  const fresh = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1, title: "Fresh", prompt: "say hi" }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`location.hash = 'task-${fresh}'`); await b.wait("#cm-model", 5000);
  await b.tap("#cm-model"); await b.wait("#cm-menu[data-menu=model] [data-model=opus]", 10000);
  ok(await b.evaluate(`fetch("/api/state").then((r) => r.json()).then((s) => s.agent_reports.claude.probed === true)`) && /Haiku/.test(await b.text("#cm-menu")),
    "before a task's first turn the model menu lists what the agent said when Workroom started", await b.text("#cm-menu"));
  await b.tap("#cm-model"); await b.gone("#cm-menu", 5000);

  // A turn that fails is not shown as one that finished: no "ready for you", nothing to finish, a way to retry.
  const failing = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1, title: "Fails", prompt: "fail" }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`fetch("/api/tasks/${failing}/start", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }).then((r) => r.status)`);
  await b.evaluate(`location.hash = 'task-${failing}'`);
  await b.until("document.querySelector('#t-state').textContent === 'turn failed'", "the failed turn", 40000);
  await b.until("!document.querySelector('#act-retry').hidden && document.querySelector('#act-merge').hidden", "the buttons of a failed turn");
  ok(/ended with code 3/.test(await b.text("#t-note")) && !/ready for you/.test(await b.text("#details")), "a failed turn says so, and offers Retry instead of Finish", await b.text("#details"));
  await b.evaluate("location.hash = 'overview'"); await b.wait(`.need[data-task='${failing}'] .need-retry`, 10000);
  ok(/turn failed/.test(await b.text(`.need[data-task='${failing}']`)) && !/Finish/.test(await b.text(`.need[data-task='${failing}']`)), "the Overview card of a failed turn says so and offers Retry", await b.text(`.need[data-task='${failing}']`));
  await b.click(`.need[data-task='${failing}'] .need-retry`);
  await b.until(`fetch("/api/tasks/${failing}").then((r) => r.json()).then((v) => v.turns.length === 2 && v.turns[1].prompt === "fail" && v.turns[1].state !== "running")`, "the retried turn", 40000);
  ok(true, "Retry sends the failed turn's prompt again");
  // The page hears of the retried turn's end from the live connection and reads its state again: wait for that.
  await b.evaluate("location.hash = 'overview'");
  await b.until(`document.querySelector('#board .bcard[data-task="${failing}"]')?.dataset.stage === "failed"`, "the board to show the retried turn's end", 10000);
  ok(await b.evaluate(`document.querySelector('#board .bcard[data-task="${failing}"]')?.dataset.stage`) === "failed" && /turn failed/.test(await b.text(`#board .bcard[data-task="${failing}"]`)), "on the board a failed turn is marked as failed, not as your turn", await b.text("#board"));

  // A running agent looks alive: a last row in the conversation with what it does, for how long, and Stop; the tab's
  // title counts what runs.
  const slow = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1, title: "Slow", prompt: "say thinking it over\\nsleep 120" }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`location.hash = 'task-${slow}'`); await b.click("#act-start");
  await b.until("!document.querySelector('#working').hidden && /is working/.test(document.querySelector('#working .w-what').textContent) && /\\ds$/.test(document.querySelector('#working .w-time').textContent)", "the working row", 30000);
  await b.until("/1 running · Workroom/.test(document.title)", "the title to count what runs");
  ok(true, "while the agent works, the conversation ends with a row that says so and how long, and the title counts it");
  // The details beside it count the same time, by the same clock: not the time when the panel was last drawn.
  await b.until("parseInt(document.querySelector('#working .w-time')?.textContent ?? '', 10) >= 3", "the working line to count 3 s", 15000);
  const clocks = await b.evaluate("[document.querySelector('#working .w-time').textContent, [...document.querySelectorAll('#d-facts dt')].find((e) => e.textContent === 'Runtime')?.nextElementSibling?.textContent ?? '']");
  ok(/^\d+s$/.test(clocks[0]) && parseInt(clocks[0], 10) >= 3 && clocks[1].split(" · ")[0] === clocks[0],
    "the details' Runtime and the working line say the same time worked, and both count up", JSON.stringify(clocks));
  // The reply box: its menus come from what the agent reported, and a message written while it works waits.
  await b.tap("#cm-model"); await b.wait("#cm-menu[data-menu=model] [data-model=opus]", 5000);
  ok(/Opus/.test(await b.text("#cm-menu")) && /Haiku/.test(await b.text("#cm-menu")) && !/Max/.test(await b.text("#cm-menu")),
    "the model menu lists the models the agent reported", await b.text("#cm-menu"));
  // A star keeps a model at the top of the list, in this browser, and the menu stays open for the next one.
  const order = () => b.evaluate("[...document.querySelectorAll('#cm-menu [data-model]')].map((e) => e.dataset.model).filter(Boolean)");
  const listed = await order();
  const last = listed[listed.length - 1];
  await b.click(`#cm-menu [data-model="${last}"] [data-star]`);
  await b.until(`document.querySelector('#cm-menu [data-model="${last}"] [data-star]')?.dataset.star === 'on'`, "the star");
  const after = await order();
  ok(listed.length > 1 && after[0] === last && await b.evaluate("!!document.querySelector('#cm-menu')") && JSON.parse(await b.evaluate("localStorage.getItem('workroom.models.favourite')")).includes(last),
    "a starred model is listed first, is kept in this browser, and starring it leaves the menu open", JSON.stringify({ listed, after }));
  await b.click(`#cm-menu [data-model="${last}"] [data-star]`);
  await b.until(`document.querySelector('#cm-menu [data-model="${last}"] [data-star]')?.dataset.star === 'off'`, "the star to go");
  ok(JSON.stringify(await order()) === JSON.stringify(listed), "taking the star off puts it back in its place", JSON.stringify(await order()));
  await shot("model-menu.png");
  await b.click("#cm-menu [data-model=opus]"); await b.until("/Opus/.test(document.querySelector('#cm-model').textContent)", "the model to change");
  await b.gone("#cm-menu", 5000);
  // How hard it thinks is a small menu of its own, beside the model.
  await b.tap("#cm-effort"); await b.wait("#cm-menu[data-menu=effort] [data-effort=max]", 5000);
  ok(/Thinking/.test(await b.text("#cm-menu")) && /Max/.test(await b.text("#cm-menu")) && /Default/.test(await b.text("#cm-menu")),
    "the thinking menu lists the levels the agent reported", await b.text("#cm-menu"));
  await b.click("#cm-menu [data-effort=max]"); await b.until("/Max/.test(document.querySelector('#cm-effort').textContent)", "the thinking level to change");
  ok(true, "a thinking level picked in its menu is the task's, and its button says it");
  await b.until("/You set the model to Opus/.test(document.querySelector('#stream').textContent)", "the change in the conversation");
  ok(true, "a model picked in the menu is the task's from the next turn, and the conversation says so");
  await b.tap("#cm-mode"); await b.wait("#cm-menu[data-menu=mode] [data-mode=plan]", 5000);
  ok(/Asks before edits/.test(await b.text("#cm-menu")) && /Edits go ahead/.test(await b.text("#cm-menu")) && /Plan first/.test(await b.text("#cm-menu")),
    "the mode is a menu: asks before edits, edits go ahead, plan first", await b.text("#cm-menu"));
  await b.tap("#cm-mode"); await b.gone("#cm-menu", 5000);
  await b.write(ED, "/"); await b.wait("#cm-menu[data-menu=slash]", 5000);
  ok(/\/stop/.test(await b.text("#cm-menu")) && /\/compact/.test(await b.text("#cm-menu")) && /\/fix-tests/.test(await b.text("#cm-menu")),
    "/ lists Workroom's own commands and the ones the agent reported", await b.text("#cm-menu"));
  ok(/Workroom/.test(await b.text("#cm-menu")) && !/review|second agent/i.test(await b.text("#cm-menu")), "none of Workroom's own commands asks for a review", await b.text("#cm-menu"));
  await b.write(ED, "@READ"); await b.wait("#cm-menu[data-menu=at] [data-path='README.md']", 5000);
  await b.click("#cm-menu [data-path='README.md']");
  ok(await b.text("#followup .cm-dir") === "README.md" && !(await b.evaluate("!!document.querySelector('#cm-menu')")), "@ finds a file of the work copy and puts it in the message as a chip", await b.text("#followup"));
  // Attaching from +, as a person does it: the menu's item opens the browser's file chooser, and a file picked there
  // is in the message. A person's file chooser takes the window's focus and the menu closes behind it; here it is
  // closed with Escape while the chooser is open, and the file must still come.
  const chip = (name) => `[...document.querySelectorAll('#cm-chips .cm-chip')].some((e) => e.innerText.includes(${JSON.stringify(name)}))`;
  fs.writeFileSync(`${base}/notes-to-attach.txt`, "a note to attach\n");
  fs.writeFileSync(`${base}/not-words.bin`, Buffer.from([0x50, 0x00, 0x01, 0x02]));
  const choose = async (file) => {
    await b.tap("#cm-plus"); await b.wait("#cm-menu[data-menu=plus]", 5000);
    const chooser = b.next("Page.fileChooserOpened");
    await b.tapWords("#cm-menu [role=menuitem]", "Attach files or images");
    const { backendNodeId, mode } = await chooser;
    if (await b.evaluate("!!document.querySelector('#cm-menu')")) { await b.key("Escape"); await b.gone("#cm-menu", 5000); }
    await b.send("DOM.setFileInputFiles", { files: [file], backendNodeId });
    return mode;
  };
  await b.send("Page.setInterceptFileChooserDialog", { enabled: true });
  const chooserMode = await choose(`${base}/notes-to-attach.txt`);
  await b.until(chip("notes-to-attach.txt"), "the attached file's chip", 5000).catch(() => {});
  ok(await b.evaluate(chip("notes-to-attach.txt")) && await b.evaluate("!document.querySelector('#cm-chips').hidden") && chooserMode === "selectMultiple",
    "Attach files or images in + opens the file chooser (for one file or more), and the file picked there is attached as a chip after the menu has closed", `${chooserMode} ${await b.text("#cm-chips")}`);
  // One that is neither words nor a picture goes too: the server saves it in the work copy for the agent (issue 250).
  await choose(`${base}/not-words.bin`);
  await b.until(chip("not-words.bin"), "the binary file's chip", 5000).catch(() => {});
  ok(await b.evaluate(chip("not-words.bin")), "a picked file that is neither words nor a picture is attached, as a file for the work copy", await b.text("#cm-chips"));
  await b.send("Page.setInterceptFileChooserDialog", { enabled: false });
  // A picture pasted into the box (Ctrl+V of a screenshot) is attached too, and the box gets no words from it.
  const wordsBefore = await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).textContent`);
  await b.evaluate(`(async () => {
    const c = document.createElement('canvas'); c.width = 4; c.height = 4; c.getContext('2d').fillRect(0, 0, 4, 4);
    const png = await new Promise((r) => c.toBlob(r, 'image/png'));
    const dt = new DataTransfer(); dt.items.add(new File([png], 'pasted-picture.png', { type: 'image/png' }));
    const ed = document.querySelector(${JSON.stringify(ED)}); ed.focus();
    ed.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  })()`);
  await b.until(chip("pasted-picture.png"), "the pasted picture's chip", 5000).catch(() => {});
  ok(await b.evaluate("[...document.querySelectorAll('#cm-chips .cm-chip')].some((e) => e.innerText.includes('pasted-picture.png') && !!e.querySelector('img'))")
    && await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).textContent`) === wordsBefore,
    "a picture pasted into the box is attached to the message, shown as the picture, and adds no words", `${await b.text("#cm-chips")} | ${wordsBefore}`);
  // Taken off again with their ×: the messages below go without them.
  for (let i = 0; i < 4 && await b.evaluate("!!document.querySelector('#cm-chips .cm-chip button[aria-label^=Take]')"); i++) { await b.evaluate("document.querySelector('#cm-chips .cm-chip button[aria-label^=Take]').click()"); await b.settle(); }
  ok(await b.evaluate("!document.querySelector('#cm-chips .cm-chip') && document.querySelector('#cm-chips').hidden"), "an attachment is taken off the message with its ×", await b.text("#cm-chips"));
  await b.write(ED, "say from the queue"); await b.click("#followup-send");
  await b.wait("#queue .qi", 5000);
  ok(/goes in after this step/.test(await b.text("#queue")) && await b.visible("#cm-stop") && !(await b.visible("#followup-send")), "a message sent while the agent works waits in the box, and Stop takes Send's place", await b.text("#queue"));
  // More can wait: they show in their order, and can be moved, changed in place and removed.
  for (const words of ["say second in line", "say third in line"]) { await b.write(ED, words); await b.click("#followup-send"); await b.until(`/${words.slice(4)}/.test(document.querySelector("#queue").textContent)`, "the message to wait"); }
  await b.until("document.querySelectorAll('#queue .qi').length === 3", "three waiting messages");
  ok(/3 waiting/.test(await b.text("#queue .q-head")), "several waiting messages are listed with how many there are", await b.text("#queue"));
  await b.click("#queue .qi:nth-of-type(4) .q-up");
  await b.until("/third in line/.test(document.querySelector('#queue .qi:nth-of-type(3) .t').textContent)", "the third message to move up");
  await b.click("#queue .qi:nth-of-type(4) .q-edit"); await b.wait("#queue .qi.editing .q-text", 5000);
  // Typed as a person would: the box keeps its own copy of the words, which a bare change of the field's value skips.
  await b.evaluate("(() => { const t = document.querySelector('#queue .qi.editing .q-text'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(t, 'say second, changed'); t.dispatchEvent(new Event('input', { bubbles: true })); })()");
  await b.click("#queue .qi.editing .q-save");
  await b.until("/second, changed/.test(document.querySelector('#queue').textContent)", "the change to show");
  await b.click("#queue .qi:nth-of-type(4) .q-drop");
  await b.until("document.querySelectorAll('#queue .qi').length === 2", "the removed message to go");
  ok(!/second, changed/.test(await b.text("#queue")) && /third in line/.test(await b.text("#queue")), "a waiting message is moved with its arrow, changed in place and removed", await b.text("#queue"));
  await b.click("#queue .qi:nth-of-type(3) .q-drop"); await b.until("document.querySelectorAll('#queue .qi').length === 1", "one message left");
  await shot("task-running.png");
  // Where the reply box and the chat are on a phone: what runs off the side, the box's top and bottom, the tab bar's top,
  // how much of the chat shows above the box, and whether it is at its end.
  const phoneLayout = () => b.evaluate(`(() => {
    const r = (s) => document.querySelector(s).getBoundingClientRect(), W = innerWidth, H = innerHeight;
    const shown = (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
    // Text cut short with an ellipsis lies past the edge but is clipped by a box that is inside the screen: that is fine.
    const clipped = (e) => { for (let a = e.parentElement; a; a = a.parentElement) { const c = getComputedStyle(a); if (c.overflowX !== "visible") { const x = a.getBoundingClientRect(); return c.textOverflow === "ellipsis" && x.left >= -1 && x.right <= W + 1; } } return false; };
    const out = [...document.querySelectorAll("#composer *, #working, #working *, .task-head *")].filter(shown)
      .filter((e) => { const x = e.getBoundingClientRect(); return x.width > 0 && (x.left < -1 || x.right > W + 1) && !clipped(e); }).map((e) => e.id || e.className || e.tagName);
    const box = r("#composer"), tab = getComputedStyle(document.querySelector("#tabbar")).display === "none" ? H : r("#tabbar").top;
    const s = document.querySelector("#stream"), chat = s.getBoundingClientRect();
    return { sideways: document.scrollingElement.scrollWidth > W, out, boxTop: Math.round(box.top), boxBottom: Math.round(box.bottom), tab: Math.round(tab),
      chatHeight: Math.round(Math.min(chat.bottom, box.top) - Math.max(chat.top, 0)), underBox: chat.bottom > box.top + 1 && getComputedStyle(s).overflowY !== "visible" && chat.bottom - box.top,
      atEnd: s.scrollHeight - s.scrollTop - s.clientHeight < 4 };
  })()`);
  // The same running task on phones, small to large, each opened at its size, then the keyboard going up and down (the
  // window gets short and tall again): nothing runs off the side, the reply box sits on the tab bar instead of floating
  // or hiding under it, the chat is at its end and not under the box, and the box's menus open inside the screen. A
  // layout break here fails the check instead of reaching a phone.
  const phones = [[320, 568, "small"], [360, 740, "Android"], [430, 932, "large"], [390, 844, "iPhone"], [390, 480, "keyboard-up"], [390, 844, "keyboard-down"]];
  for (const [w, h, name] of phones) {
    await b.viewport(w, h);
    if (!name.startsWith("keyboard")) { await b.goto(`${url}#task-${slow}`); await b.until("!document.querySelector('#task').hidden && !!document.querySelector('#queue .qi')", "the running task"); }
    // A toast is a passing note: it is put away here so it does not count as the box's place.
    await b.evaluate("document.querySelector('#toast').hidden = true");
    // The keyboard comes up for the reply box: it has the focus while the window is short, and not after.
    await b.evaluate(name === "keyboard-up" ? "document.querySelector('#followup [contenteditable]').focus()" : "document.activeElement?.blur()"); await b.settle();
    const lay = await phoneLayout();
    const detail = `${w}x${h} ${JSON.stringify(lay)}`;
    ok(!lay.sideways && lay.out.length === 0, `on a ${name} screen (${w}x${h}) nothing in the task's head or reply box runs off the side`, detail);
    ok(lay.boxTop >= 0 && lay.boxBottom <= lay.tab + 1 && lay.tab - lay.boxBottom < 40, `on a ${name} screen the reply box is in view and sits on the tab bar, not floating`, detail);
    ok(!lay.underBox && lay.atEnd && lay.chatHeight >= (name === "keyboard-up" ? 40 : Math.max(56, h * 0.15)), `on a ${name} screen the chat is at its end, above the box, with room to read`, detail);
    for (const [open, menu] of [["#cm-model", "model"], ["#cm-effort", "effort"], ["#cm-mode", "mode"], [null, "slash"]]) {
      if (open) await b.tap(open); else await b.write(ED, "/");
      await b.wait(`#cm-menu[data-menu=${menu}]`, 5000); await b.settle();
      const m = await b.evaluate("(() => { const x = document.querySelector('#cm-menu').getBoundingClientRect(); return { left: Math.round(x.left), right: Math.round(x.right), top: Math.round(x.top), bottom: Math.round(x.bottom), W: innerWidth, H: innerHeight }; })()");
      ok(m.left >= 0 && m.right <= m.W && m.top >= 0 && m.bottom <= m.H, `on a ${name} screen the ${menu} menu opens inside the screen`, `${w}x${h} ${JSON.stringify(m)}`);
      if (pictures && menu === "model") await shot(`phone-${name}-model-menu.png`);
      if (open) await b.tap(open); else await b.write(ED, "");
      await b.gone("#cm-menu", 5000);
    }
    await shot(`phone-${name}-running.png`);
  }
  // Safari on an iPhone zooms the page in for a field with text under 16px, and keeps the zoom after a reload: on a
  // phone no field on the page is smaller.
  const small = await b.evaluate(`[...document.querySelectorAll("input:not([type=checkbox]):not([type=radio]):not([type=range]), select, textarea, [contenteditable=true]")]
    .filter((e) => parseFloat(getComputedStyle(e).fontSize) < 16).map((e) => e.id || e.className || e.tagName)`);
  ok(small.length === 0, "on a phone every field is at least 16px, so Safari does not zoom the page in", JSON.stringify(small));
  // Safari's keyboard leaves the window as tall as it was and covers its bottom; the page learns the part that shows from
  // window.visualViewport. With the part that shows set as Safari reports it, the box sits just above the keyboard.
  // visualViewport is made to report what Safari does with its keyboard up (420 px showing, from the top), and the page
  // reads it as it does on a phone, on every event that comes, so a late one reads the same.
  await b.evaluate(`(() => { const vv = window.visualViewport; Object.defineProperty(vv, "height", { get: () => 420, configurable: true });
    Object.defineProperty(vv, "offsetTop", { get: () => 0, configurable: true }); document.querySelector('#followup [contenteditable]').focus();
    vv.dispatchEvent(new Event("resize")); })()`);
  await b.until("Math.round(document.querySelector('#app').getBoundingClientRect().height) === 420 && document.documentElement.dataset.keyboard === 'up'", "the page to take the keyboard's height", 5000);
  await b.settle();
  const kb = await phoneLayout();
  ok(kb.boxTop >= 0 && kb.boxBottom <= 421 && kb.boxBottom > 360 && kb.chatHeight >= 40 && kb.atEnd, "with Safari's keyboard up, the reply box sits above the keyboard and the chat shows above it", JSON.stringify(kb));
  await b.evaluate(`(() => { const vv = window.visualViewport; delete vv.height; delete vv.offsetTop; document.activeElement?.blur(); vv.dispatchEvent(new Event("resize")); })()`);
  await b.until("Math.round(document.querySelector('#app').getBoundingClientRect().height) === innerHeight", "the page to take the whole height again", 5000); await b.settle();
  // The phone frame (page.css #app): nothing on any phone screen runs off the side. A task with words too long for the
  // screen (one unbroken word, a long title, a changed file with a long line) is opened on every view, sheet and dialog
  // at the smallest and a common phone width. A box that scrolls up and down (a view, the conversation, a dialog) must not
  // scroll sideways; anything else past the edge must be inside a box made to scroll or cut it (a diff, a row of buttons,
  // a title with an ellipsis) that is itself on the screen. The page itself never scrolls.
  const word = "x".repeat(300), line = Array.from({ length: 40 }, (_, i) => `field_${i}`).join(",");
  const wide = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1,
    title: "A title much longer than a phone is wide, about the release notes and every one of their sections", prompt: ${JSON.stringify(`writenow wide.csv ${line}\nsay ${word}\nmd ## Plan\\n\\nThe **change** is in \`src/a.rs\`:\\n\\n- first\\n  - nested *one*\\n- [a link](https://example.com/x), [a script](javascript:alert(1)), [a file](src/a.rs) and ![a picture](https://example.com/p.png)\\n\\n| field | value |\\n|---|---|\\n| ${line} | two |\\n\\n\`\`\`sh\\necho ${line}\\n\`\`\`\\n\\nline one\\nline two <b>stays text</b>`)} }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`fetch("/api/tasks/${wide}/start", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }).then((r) => r.status)`);
  await b.until(`fetch("/api/tasks/${wide}").then((r) => r.json()).then((v) => v.turns.length === 1 && v.turns[0].state !== "running")`, "the wide task's turn", 40000);
  // The agent's words are Markdown, drawn as chat programs draw them: headings, bold, code, nested lists, tables and code
  // blocks. Only http(s) links are links, and open in a new tab; a picture is not fetched; HTML shows as the text it is.
  await b.evaluate(`location.hash = 'task-${wide}'`); await b.wait("#stream .md table", 10000);
  const md = await b.evaluate(`(() => { const m = [...document.querySelectorAll("#stream .md")].find((e) => e.querySelector("table")); const q = (s) => m.querySelector(s);
    return { h: q("h2")?.textContent, strong: q("p strong")?.textContent, code: q("p code")?.textContent, nested: q("ul > li > ul > li em")?.textContent,
      links: [...m.querySelectorAll("a")].map((a) => [a.textContent, a.getAttribute("href"), a.target, a.rel]), imgs: m.querySelectorAll("img").length,
      th: q("thead th")?.textContent, pre: q("pre.md-pre > code")?.textContent.startsWith("echo field_0"), br: !!q("p br"), b: m.querySelectorAll("b").length, text: m.textContent,
      stars: /\\*\\*|##|\\|---/.test(m.textContent) }; })()`);
  ok(md.h === "Plan" && md.strong === "change" && md.code === "src/a.rs" && md.nested === "one" && md.th === "field" && md.pre && md.br && !md.stars,
    "the agent's Markdown shows as formatted text: heading, bold, code, a nested list, a table, a code block and kept line breaks", JSON.stringify(md));
  ok(JSON.stringify(md.links) === JSON.stringify([["a link", "https://example.com/x", "_blank", "noopener noreferrer nofollow"], ["[a picture]", "https://example.com/p.png", "_blank", "noopener noreferrer nofollow"]])
    && md.imgs === 0 && md.b === 0 && /a script/.test(md.text) && /a file/.test(md.text) && /<b>stays text<\/b>/.test(md.text),
    "in the agent's Markdown only http(s) links are links, a picture is a link and not fetched, and HTML shows as text", JSON.stringify(md));
  // Scrolled as a person would (the conversation stays at its end unless a person moves it).
  await b.evaluate(`document.querySelector("#stream").dispatchEvent(new WheelEvent("wheel")); [...document.querySelectorAll("#stream .md")].find((e) => e.querySelector("table"))?.scrollIntoView({ block: "center" })`); await b.settle(); await shot("markdown.png");
  const sideways = () => b.evaluate(`(() => {
    const W = document.documentElement.clientWidth, name = (e) => e.id ? "#" + e.id : e.tagName.toLowerCase() + [...e.classList].map((c) => "." + c).join("");
    const shown = (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
    const frames = "#main, .task-main, #stream, .overlay, .overlay > .panel, .details, .setup-screen, .more-found, .su-main";
    const wider = [...document.querySelectorAll(frames)].filter(shown).filter((e) => e.scrollWidth > e.clientWidth + 1).map(name);
    const held = (e) => { for (let a = e.parentElement; a && a !== document.body; a = a.parentElement) { if (a.matches(frames)) continue;
      if (getComputedStyle(a).overflowX !== "visible") { const x = a.getBoundingClientRect(); return x.left >= -1 && x.right <= W + 1; } } return false; };
    const out = [...document.querySelectorAll("body *")].filter(shown).filter((e) => { const x = e.getBoundingClientRect(); return x.width > 0 && x.height > 0 && (x.left < -1 || x.right > W + 1) && !held(e); }).map(name);
    return { page: document.scrollingElement.scrollWidth > W || document.scrollingElement.scrollTop !== 0, wider: [...new Set(wider)], out: [...new Set(out)].slice(0, 8) };
  })()`);
  const closeAll = "document.querySelectorAll('.overlay').forEach((o) => (o.hidden = true)); document.querySelector('#task')?.classList.remove('info-open'); document.querySelector('#toast').hidden = true; document.activeElement?.blur()";
  for (const [w, h] of [[320, 568], [390, 844]]) {
    await b.viewport(w, h);
    const places = [["needs", "location.hash = 'needs'"], ["overview", "location.hash = 'overview'"], ["tasks", "location.hash = 'tasks'"],
      ["record", "location.hash = 'record'"], ["sandbox", "location.hash = 'sandbox'"],
      ["the task's conversation", `location.hash = 'task-${wide}'`], ["the task's review", "document.querySelector('#tabs [data-tab=changes]').click()"],
      ["the task's record", "document.querySelector('#tabs [data-tab=record]').click()"], ["the task's details", "document.querySelector('#tabs [data-tab=session]').click(); document.querySelector('#t-info').click()"],
      ["More", "document.querySelector('#tab-more').click()"], ["New task", "document.querySelector('#tab-new').click()"], ["Settings", "document.querySelector('#settings-open').click()"]];
    for (const [where, go] of places) {
      if (!where.startsWith("the task's") || where === "the task's conversation") await b.evaluate(closeAll);
      await b.evaluate(go); await b.settle(5000);
      const x = await sideways();
      ok(!x.page && x.wider.length === 0 && x.out.length === 0, `at ${w}x${h} nothing on ${where} runs off the side, and the page itself does not scroll`, JSON.stringify(x));
      if (w === 390 && ["the task's conversation", "the task's review", "the task's details"].includes(where)) await shot(`phone-wide-${where.split(" ").pop()}.png`);
    }
    await b.evaluate(closeAll);
  }
  // A task's tabs, tapped as a finger taps (a touch at the middle of the tab, which lands on the words inside it), at a
  // small and a common phone size: each shows its pane and is marked as the one open.
  for (const [w, h] of [[320, 568], [390, 844]]) {
    await b.viewport(w, h); await b.evaluate(closeAll); await b.evaluate(`location.hash = 'task-${wide}'`);
    await b.until("!document.querySelector('#task').hidden && document.querySelector('#t-key').dataset.id", "the wide task"); await b.settle();
    for (const [tab, pane] of [["changes", "#pane-changes"], ["record", "#pane-record"], ["session", "#pane-session"]]) {
      await b.tap(`#tabs [data-tab=${tab}]`);
      const st = await b.evaluate(`({ shown: !document.querySelector(${JSON.stringify(pane)}).hidden, on: document.querySelector("#tabs [data-tab=${tab}]").classList.contains("on") })`);
      ok(st.shown && st.on, `at ${w}x${h} tapping the task's ${tab} tab opens it`, JSON.stringify(st));
    }
  }
  await b.evaluate(`location.hash = 'task-${wide}'`);
  await b.until("/x{300}/.test(document.querySelector('#stream')?.textContent ?? '')", "the unbroken word in the conversation", 10000).catch(() => {});
  ok(/x{300}/.test(await b.text("#stream")), "the unbroken word was in the conversation the check looked at");
  // A stand-in for Safari's keyboard, which no Chromium has: window.visualViewport reports the part of the window that
  // shows (as Safari does, 336px of an 844px window under the keyboard, then slid down 120px), and the page must fit its
  // frame to that part on its own: the header and the whole reply box with its Send in view, the tab bar out of the way,
  // the conversation at its end, the page not scrolled. Put away, the frame is the whole window again.
  await b.viewport(390, 844); await b.evaluate(`location.hash = 'task-${slow}'`); await b.until("!document.querySelector('#task').hidden && !!document.querySelector('#composer [contenteditable]')", "the running task");
  await b.evaluate(closeAll); await b.settle();
  await b.evaluate(`(() => { const vv = visualViewport;
    window.__keyboard = (h, top) => { Object.defineProperty(vv, "height", { get: () => h, configurable: true }); Object.defineProperty(vv, "offsetTop", { get: () => top, configurable: true }); vv.dispatchEvent(new Event("resize")); };
    window.__noKeyboard = () => { delete vv.height; delete vv.offsetTop; vv.dispatchEvent(new Event("resize")); }; })()`);
  const fitted = () => b.evaluate(`(() => { const r = (s) => document.querySelector(s).getBoundingClientRect(), s = document.querySelector("#stream");
    const send = document.querySelector("#composer .cm-send");
    return { kb: document.documentElement.dataset.keyboard, head: Math.round(r("#top").top), box: Math.round(r("#composer").bottom), send: send ? Math.round(send.getBoundingClientRect().bottom) : null,
      tab: getComputedStyle(document.querySelector("#tabbar")).display, app: Math.round((document.querySelector("#app") || document.body).getBoundingClientRect().height), page: document.scrollingElement.scrollTop, atEnd: s.scrollHeight - s.scrollTop - s.clientHeight < 4 }; })()`);
  await b.evaluate(`document.querySelector(${JSON.stringify(ED)}).focus(); window.__keyboard(508, 0)`); await b.settle();
  let k = await fitted();
  ok(k.kb === "up" && k.head >= 0 && k.box <= 509 && k.box >= 440 && k.send !== null && k.send <= 509 && k.tab === "none" && k.page === 0 && k.atEnd,
    "with a keyboard over the bottom of the window, the frame fits what shows: header, reply box and Send in view, no tab bar", JSON.stringify(k));
  await shot("phone-keyboard-stand-in.png");
  await b.evaluate("window.__keyboard(508, 120)"); await b.settle();
  k = await fitted();
  ok(k.head >= 119 && k.box <= 629 && k.box >= 560 && k.page === 0, "when Safari slides the page up to show the field, the frame moves with what shows", JSON.stringify(k));
  await b.evaluate("document.activeElement?.blur(); window.__noKeyboard()"); await b.settle();
  k = await fitted();
  ok(k.kb === "down" && k.app === 844 && k.head === 0 && k.tab !== "none", "with the keyboard put away the frame is the whole window and the tab bar is back", JSON.stringify(k));
  // A task with nothing said yet: the box still sits on the tab bar, with no gap under an empty conversation.
  await b.viewport(390, 844); await b.goto(`${url}#task-${fresh}`); await b.until("!document.querySelector('#task').hidden && document.querySelector('#t-key').dataset.id", "the fresh task");
  await b.evaluate("document.querySelector('#toast').hidden = true; document.activeElement?.blur()"); await b.settle();
  const empty = await phoneLayout();
  ok(empty.out.length === 0 && empty.boxBottom <= empty.tab + 1 && empty.tab - empty.boxBottom < 40, "on a phone the reply box of a task with an empty conversation sits on the tab bar", JSON.stringify(empty));
  await shot("phone-empty-task.png");
  await b.viewport(); await b.goto(`${url}#task-${slow}`); await b.until("!document.querySelector('#task').hidden && !!document.querySelector('#queue .qi')", "the running task again");
  await b.click("#working-stop"); await b.until("document.querySelector('#working').hidden", "the stop", 20000);
  ok(true, "the working row's Stop stops the agent");
  await b.until("/waits/.test(document.querySelector('#queue').textContent)", "the message to wait after the stop", 10000);
  await b.click("#queue .q-now"); await b.until("/from the queue/.test(document.querySelector('#stream').textContent)", "the waiting message to go", 30000);
  await b.until("document.querySelector('#queue').children.length === 0", "the queue to empty", 10000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#queue').children.length") === 0, "after a stop a waiting message is held, and Send now sends it", await b.text("#queue"));
  // How full the conversation is: numbers by a ring, and words in its menu.
  // The ring is drawn from the newest turn's numbers, so it can go and come back while the sent message's turn starts;
  // and the turn's result (the model's whole window) comes before the answer about where it compacts, so wait for that.
  await b.until("/K \\/ 400K/.test(document.querySelector('#cm-ctx')?.innerText ?? '')", "the context ring", 30000).catch(() => {});
  ok(/K \/ 400K/.test(await b.text("#cm-ctx")), "the context ring says the tokens in the conversation and the model's window", await b.text("#cm-ctx"));
  await b.tap("#cm-ctx"); await b.wait("#cm-menu[data-menu=ctx] [data-compact]", 5000);
  ok(/of 400,000 tokens/.test(await b.text("#cm-menu")) && /by itself at about 367,000/.test(await b.text("#cm-menu")),
    "the context menu says the numbers, where the agent compacts by itself, and offers the agent's /compact", await b.text("#cm-menu"));
  await b.tap("#cm-ctx"); await b.gone("#cm-menu", 5000);
  ok(await b.evaluate(`fetch("/ui.js").then(async (r) => { const tag = r.headers.get("etag"); const again = await fetch("/ui.js", { headers: { "if-none-match": tag } }); return r.headers.get("cache-control") === "no-cache" && !!tag && again.status === 304; })`),
    "the reply box's program is kept by the browser, and fetched again only when it changed");

  // A question with one answer to pick is answered with one click.
  const asking = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1, title: "Asks", prompt: "ask Round how?|half up|half even" }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`location.hash = 'task-${asking}'`); await b.click("#act-start");
  await b.wait(".question .q-option[data-label='half up']", 30000);
  await b.click(".question .q-option[data-label='half up']");
  await b.until("/the answer was: half up/.test(document.querySelector('#stream').textContent)", "the one-click answer", 30000);
  ok(true, "clicking an option of a question sends it, with no Send to press");

  // Finding a project's folder without typing it: the repositories found on this machine, clicking through folders,
  // a clone, a new folder. A folder git does not track becomes a project by starting to track it, after the check
  // says what its first commit would take.
  const other = `${base}/code/other`; fs.mkdirSync(other, { recursive: true });
  git(other, "init", "-q", "-b", "trunk"); fs.writeFileSync(`${other}/notes.txt`, "x\n"); git(other, "add", "-A"); git(other, "commit", "-q", "-m", "first");
  const writing = `${base}/writing`; fs.mkdirSync(writing);
  fs.writeFileSync(`${writing}/chapter1.md`, "It begins.\n"); fs.writeFileSync(`${writing}/.env`, "KEY=1\n");
  await b.evaluate("location.hash = 'overview'"); await b.click("#project-new");
  await b.wait("#project-dialog:not([hidden]) #project-picker [data-role=look]", 5000);
  // Opening the dialog scans where it looked last; Scan is off until that scan ends, and its answer draws the Look in
  // box again. A person waits for it before typing another folder, and so does this.
  await b.until("!!document.querySelector('#project-picker [data-role=scan]:not([disabled])')", "the dialog's first scan to end", 15000);
  await b.evaluate(`(() => { const i = document.querySelector('#project-picker [data-role=look]'); i.value = ${JSON.stringify(base)}; document.querySelector('#project-picker [data-role=scan]').click(); })()`);
  await b.until(`/in ${base.replace(/\//g, "\\/")},/.test(document.querySelector('#project-picker .ap-status').textContent)`, "the scan of the test folder", 15000);
  const found = await b.text("#project-picker-found");
  ok(/other/.test(found) && /trunk/.test(found) && /repo[\s\S]*added/.test(found) && !/writing/.test(found),
    "the scan finds the git repositories under a folder, with their branch, and marks the one that is a project already", found);
  await b.type("#project-picker [data-role=filter]", "oth");
  ok(await b.evaluate("document.querySelectorAll('#project-picker-found .ap-item').length") === 1, "the filter narrows what was found");
  await b.evaluate("document.querySelector('#toast').hidden = true"); await shot("add-project-found.png");
  await b.click("#project-picker-found .ap-item"); await b.wait("#project-check:not([hidden]) [data-check=repository]", 10000);
  ok(/git, branch trunk/.test(await b.text("[data-check=repository]")) && /^Add project$/.test(await b.text("#pc-add")), "a found repository goes to the same first-project check", await b.text("#pc-body"));
  await b.click("#pc-back");
  // Browse to a plain folder.
  await b.click("#project-picker [data-pick=browse]"); await b.wait("#project-picker [data-role=where]", 5000);
  await b.evaluate(`(() => { const i = document.querySelector('#project-picker [data-role=where]'); i.value = ${JSON.stringify(base)}; i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); })()`);
  await b.until(`[...document.querySelectorAll('#project-picker-folders .ap-item')].some((e) => /writing/.test(e.textContent))`, "the test folder's listing");
  ok(/repo[\s\S]*git[\s\S]*added/.test(await b.text("#project-picker-folders")), "browsing marks git repositories and projects", await b.text("#project-picker-folders"));
  await b.evaluate("[...document.querySelectorAll('#project-picker-folders .ap-item')].find((e) => /writing/.test(e.textContent)).click()");
  await b.until("/Use writing \\(not tracked with git yet\\)/.test(document.querySelector('#project-picker [data-role=use]').textContent)", "the plain folder to open");
  await shot("add-project-browse.png");
  await b.click("#project-picker [data-role=use]"); await b.wait("#project-check:not([hidden]) [data-check=files]", 10000);
  ok(/look at this/.test(await b.text("[data-check=repository]")) && /starts tracking/.test(await b.text("[data-check=repository]")) && /\.env/.test(await b.text("[data-check=secrets]"))
    && await b.text("#pc-add") === "Start tracking and add" && !fs.existsSync(`${writing}/.git`),
    "a plain folder can be added: the check says it starts tracking it, names files that look secret, and changes nothing yet", await b.text("#pc-body"));
  await b.evaluate("document.querySelector('#toast').hidden = true"); await shot("add-project-plain-folder.png");
  const nBefore = await b.evaluate("document.querySelectorAll('#projects .project').length");
  await b.click("#pc-add"); await b.until(`document.querySelectorAll('#projects .project').length === ${nBefore + 1}`, "the plain folder to be added");
  ok(git(writing, "ls-files").includes("chapter1.md") && git(writing, "status", "--porcelain") === "", "starting to track a folder commits its files, leaving nothing uncommitted");
  // A clone takes https and ssh addresses only.
  await b.click("#project-new"); await b.click("#project-picker [data-pick=clone]");
  await b.type("#project-picker [data-role=url]", "/etc"); await b.click("#project-picker [data-role=clone]");
  await b.until("/not a repository address/.test(document.querySelector('#toast').textContent)", "the clone of a local path to be refused");
  ok(true, "a clone of a local path is refused, in words");
  await b.type("#project-picker [data-role=url]", "https://example.com/team/field-guide.git");
  ok(await b.evaluate("document.querySelector('#project-picker [data-role=name]').placeholder") === "field-guide", "the clone's folder name comes from the address");
  await b.evaluate("document.querySelector('#toast').hidden = true"); await shot("add-project-clone.png");
  // A new folder.
  await b.click("#project-picker [data-pick=new]");
  await b.type("#project-picker [data-role=name]", "field-notes"); await b.type("#project-picker [data-role=parent]", base);
  await b.click("#project-picker [data-role=create]"); await b.wait("#project-check:not([hidden]) [data-check=repository]", 10000);
  ok(/git, branch main/.test(await b.text("[data-check=repository]")) && fs.existsSync(`${base}/field-notes/.git`), "a new folder is made, tracked with git, and checked", await b.text("#pc-body"));
  await b.click("#pc-add"); await b.until(`document.querySelectorAll('#projects .project').length === ${nBefore + 2}`, "the new folder to be added");
  await b.click("#project-new"); await b.until("/field-notes[\\s\\S]*added/.test(document.querySelector('#project-picker-found')?.textContent ?? '')", "the scan to know the new project", 15000);
  ok(true, "opened again, the dialog scans again and knows what was added");
  await b.click("#project-cancel");
  const rec = fs.readFileSync(`${base}/data/record/ledger.ndjson`, "utf8");
  ok(/project\.track/.test(rec) && /project\.new_folder/.test(rec), "starting to track a folder and making a new one are in the record");
  ok(b.errors.length === 0, "no script error, and nothing the page's content rules refused", b.errors.join("; "));

  // An agent that changes one file after another asks for each, and a new request looks like the last one coming back.
  // A request that follows one answered in the same turn says it is new and its number, in the task and in Needs you.
  const cmds = await b.evaluate(`fetch("/api/tasks", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ project_id: 1, title: "One file after another",
    prompt: "write c1.txt one\\nwrite c2.txt two\\nsay done" }) }).then((r) => r.json()).then((t) => t.id)`);
  await b.evaluate(`fetch("/api/tasks/${cmds}/start", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }).then((r) => r.status)`);
  await b.evaluate(`location.hash = 'task-${cmds}'`); await b.wait("#asks .ask-card .perm-allow", 30000);
  const firstAsk = await b.evaluate("document.querySelector('#asks .ask-card').dataset.perm");
  ok(!(await b.evaluate("!!document.querySelector('#asks .ask-new')")), "the turn's first request is not called new", await b.text("#asks .ask-card"));
  await b.until("/Asks to write c1\\.txt/.test(document.querySelector('#stream').textContent)", "the waiting step's words", 10000).catch(() => {});
  ok(/Asks to write c1\.txt/.test(await b.text("#stream")) && !/Wrote c1\.txt/.test(await b.text("#stream")), "a step that waits for your answer says what it asks to do, not that it was done", await b.text("#stream"));
  await b.click("#asks .perm-allow");
  await b.until(`!!document.querySelector('#asks .ask-card') && document.querySelector('#asks .ask-card').dataset.perm !== ${JSON.stringify(firstAsk)}`, "the turn's next request", 30000);
  ok(/New request, the second in this turn/.test(await b.text("#asks .ask-new")), "the next request in the same turn says it is new, so the Allow does not look ignored", await b.text("#asks .ask-card"));
  await b.evaluate("location.hash = 'needs'"); await b.wait(`.need[data-task='${cmds}'] .ask-new`, 10000);
  ok(/second in this turn/.test(await b.text(`.need[data-task='${cmds}'] .ask-new`)), "the Needs you card says so too", await b.text(`.need[data-task='${cmds}']`));
  await b.evaluate(`location.hash = 'task-${cmds}'`); await b.wait("#asks .perm-allow", 10000); await b.click("#asks .perm-allow");
  await b.until(`fetch("/api/tasks/${cmds}").then((r) => r.json()).then((v) => v.permissions.length === 0 && v.task.state !== "working")`, "the turn to end", 30000);
  // Discard asks first in the page's own dialog (the browser's own confirm counts as a page error): Keep it keeps the
  // task, Discard task discards it, and a toast says so, read out by a screen reader.
  const DLG = "[data-slot=alert-dialog-content]";
  const answer = async (words) => {
    const btn = `[...document.querySelectorAll('${DLG} button')].find((e) => e.innerText.trim() === ${JSON.stringify(words)})`;
    await b.until(`!!${btn}`, `the ${words} button`); await b.evaluate(`${btn}.click()`); await b.gone(DLG, 5000);
  };
  await b.until("!document.querySelector('#act-discard').hidden", "Discard to be offered", 10000);
  await b.click("#act-discard"); await b.wait(DLG, 5000);
  ok(/Discard this task\?/.test(await b.text(DLG)) && /work copy is removed\. Its work stays in the project, on the task's branch/.test(await b.text(DLG)) && /Keep it/.test(await b.text(DLG)),
    "Discard asks first in the page's own dialog, says what is removed and what stays, and offers to keep it", await b.text(DLG));
  await shot("discard-confirm.png");
  await answer("Keep it");
  ok(await b.evaluate(`fetch("/api/tasks/${cmds}").then((r) => r.json()).then((v) => v.task.state !== "discarded")`) && !(await b.evaluate("document.querySelector('#task').hidden")), "Keep it keeps the task");
  await b.click("#act-discard"); await answer("Discard task");
  await b.until(`fetch("/api/tasks/${cmds}").then((r) => r.json()).then((v) => v.task.state === "discarded")`, "the task to be discarded", 10000);
  await b.until("/Task discarded/.test(document.querySelector('#toast').textContent) && !document.querySelector('#toast').hidden", "the toast");
  ok(/Task discarded/.test(await b.text("#toast-say [role=status]")) && await b.evaluate("location.hash") === "#overview",
    "Discard task discards it, opens the Overview, and the toast that says so is read out", await b.text("#toast-say"));
  await shot("toast.png");
  // A named agent from the Agents page starts a task: the form takes its program, model and mode, and the task says so.
  await b.evaluate(`fetch("/api/orgs/default/agents", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ name: "Planner", kind: "claude", model: "opus", mode: "plan", instructions: "Plan, then wait." }) }).then((r) => r.status)`);
  await b.evaluate("location.hash = 'agents'"); await b.wait('[data-agent="planner"] .ag-task:not([disabled])', 10000);
  await b.click('[data-agent="planner"] .ag-task'); await b.wait("#task-dialog:not([hidden])", 5000);
  await b.until("document.querySelector('#task-named')?.dataset.value === 'planner' && document.querySelector('#task-model').dataset.value === 'opus' && document.querySelector('#task-mode').dataset.value === 'plan'", "the form to take the named agent's choices");
  ok(/Planner's instructions/.test(await b.text("#task-named-note")), "New task from a named agent takes its model and mode, and says its instructions go with it", await b.text("#task-form"));
  await shot("new-task-named.png");
  await b.type("#task-title", "Planned"); await b.type("#task-prompt", "say planned"); await b.click("#task-create");
  await b.until("document.querySelector('#t-title').textContent === 'Planned' && /Started as\\s*Planner/.test(document.querySelector('#d-facts').textContent)", "the task started as the named agent");
  ok(true, "the task's details name the named agent it was started as");
  // "Always allow" for every task of a project: offered on the request, listed in the project's settings, taken back there.
  const first = await b.evaluate("fetch('/api/state').then((r) => r.json()).then((s) => s.projects[0].name)");
  await b.click("#task-new"); await b.type("#task-title", "Three"); await b.type("#task-prompt", 'write b.txt three\nsay Done.\nsay DECISION: {"area": "naming", "options": ["call it b.txt", "call it three.txt"], "choice": "call it b.txt", "reason": "short", "reversible": true}\nsay DECISION: {"area": "data", "options": ["remove the old file", "keep it"], "choice": "remove the old file", "reason": "unused", "reversible": false}'); await pick("#task-project", first); await b.click("#task-create");
  await b.until("document.querySelector('#t-title').textContent === 'Three' && !document.querySelector('#task').hidden", "the third task to open");
  await b.click("#act-start");
  await b.wait("#asks .perm-more", 30000);
  ok(/wants to write a file/.test(await b.text("#asks .ask-card h4")) && /Only this task's own copy/.test(await b.text("#asks .ask-card .note")) && await b.evaluate("document.querySelector('#asks .always-row').hidden"), "a request says what the agent wants in words, and keeps the standing answers folded", await b.text("#asks"));
  await b.click("#asks .perm-more");
  ok(/change files without asking/.test(await b.text("#asks .always-row")) && await b.text("#asks .perm-always") === "In this task" && /^In every task of /.test(await b.text("#asks .perm-always-project")), "Always allow offers this task or every task of the project", await b.text("#asks .always-row"));
  await shot("always-allow.png");
  await b.click("#asks .perm-always-project"); await ready();
  await b.until("/Write \\(this project\\)/.test(document.querySelector('#d-facts').textContent)", "the details to name the project's always-allow");
  const three = await b.evaluate("document.querySelector('#t-key').dataset.id");
  const own = await b.evaluate("fetch(`/api/tasks/${document.querySelector('#t-key').dataset.id}`).then((r) => r.json()).then((v) => v.task.project_id)");
  await b.evaluate("location.hash = 'tasks'"); await b.wait(`#project-table tr[data-project="${own}"] .project-settings-open`, 5000);
  await b.click(`#project-table tr[data-project="${own}"] .project-settings-open`); await b.wait("#ps-allowed .allowed-row", 5000);
  ok(/Write/.test(await b.text("#ps-allowed .allowed-row")), "the project's settings list what it always allows", await b.text("#ps-allowed"));
  await b.click("#ps-allowed .allowed-remove");
  await b.until("!document.querySelector('#ps-allowed .allowed-row') && /Nothing yet/.test(document.querySelector('#ps-allowed').textContent)", "the rule to be taken back");
  ok(/project\.rule_removed/.test(await b.evaluate("fetch('/api/record?limit=50').then((r) => r.text())")), "taking it back is in the record");
  // Workroom keeps no decisions of its own: a project's settings ask for no areas, there is no Decisions page, and a
  // line an agent starts with DECISION: is shown as the agent said it.
  ok(await b.evaluate("!document.querySelector('#ps-areas') && !document.querySelector('[data-section=decision-areas]')") && !/decision/i.test(await b.text("#project-settings")),
    "a project's settings ask for no decision areas", await b.text("#project-settings"));
  await b.click("#ps-close");
  await b.evaluate("location.hash = 'decisions'"); await b.settle();
  ok(await b.evaluate("!document.querySelector('#view-decisions') && !document.querySelector('[data-view=decisions]') && !/Decisions/.test(document.querySelector('#side')?.textContent ?? document.body.textContent)"),
    "there is no Decisions page: no entry in the left column, and no view behind its old address");
  await b.evaluate(`location.hash = 'task-${three}'`); await b.until("!document.querySelector('#task').hidden && /Done\\./.test(document.querySelector('#stream').textContent)", "the task again");
  ok(await b.evaluate("document.querySelectorAll('#stream .event.decision, #stream [data-kind=decision]').length") === 0 && /DECISION: \{"area": "data"/.test(await b.text("#stream .msg.agent")) && /Done\./.test(await b.text("#stream")),
    "a line an agent starts with DECISION: is shown as it said it, in its reply, and is no row of its own", await b.text("#stream"));
  // A quick chat: no project, started at once from the left column, with nothing to finish; it becomes a task later.
  await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok(await b.evaluate("document.querySelector('#task-project').dataset.value") === "chat" && /New quick chat/.test(await b.text("#task-dialog-title")) && await b.text("#task-create") === "Start chat",
    "New quick chat opens the dialog with no project chosen", await b.text("#task-dialog"));
  await b.type("#task-prompt", "writenow notes.md hi\nsay Here is the answer."); await shot("quick-chat-new.png"); await b.click("#task-create");
  await b.until("document.querySelector('#t-key')?.textContent === 'Quick chat' && !document.querySelector('#task').hidden", "the chat to open");
  await b.until("document.querySelector('#t-state').textContent === 'answered'", "the chat to answer", 40000);
  const chatId = await b.evaluate("document.querySelector('#t-key').dataset.id");
  ok(/Here is the answer/.test(await b.text("#stream")) && await b.evaluate("['act-merge', 'act-update', 'act-check'].every((id) => document.getElementById(id).hidden)")
    && /Files/.test(await b.text("#tabs")) && !!(await b.evaluate(`!!document.querySelector('#chats [data-task="${chatId}"]')`)),
    "a chat starts at once, answers, offers nothing to finish, and is listed under Quick chats", await b.text("#t-actions"));
  await shot("quick-chat.png");
  await b.click("#act-carry"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok(/Make a task from this chat/.test(await b.text("#task-dialog-title")) && /Here is the answer/.test(await b.evaluate("document.querySelector('#task-prompt').value"))
    && !(await menuOf("#task-project")).some(([label]) => /quick chat/.test(label)) && !(await b.evaluate("document.querySelector('#task-dialog').hidden")),
    "Make it a task opens New task on the person's projects, with what was said in the chat", await b.evaluate("document.querySelector('#task-prompt').value"));
  // The prompt ends by asking what to do now: made with nothing after that, the task would start with nothing to do.
  // Create refuses it on the page, says what is missing and puts the cursor where the words go; nothing is made.
  const carried = await b.evaluate("document.querySelector('#task-prompt').value");
  const taskCount = () => b.evaluate("fetch('/api/state').then((r) => r.json()).then((s) => s.tasks.length)");
  const tasksBefore = await taskCount();
  await b.click("#task-create");
  await b.until("!!document.querySelector('#task-prompt-missing')", "the refusal of a carried chat with nothing to do", 5000).catch(() => {});
  ok(/What to do now, in this project:\n$/.test(carried) && /Say what to do now/.test(await b.text("#task-prompt-missing")) && !(await b.evaluate("document.querySelector('#task-dialog').hidden"))
    && await b.evaluate("document.activeElement?.id === 'task-prompt' && document.activeElement.selectionStart === document.activeElement.value.length") && await taskCount() === tasksBefore,
    "a chat carried into a task with nothing written after \"What to do now\" is refused on the page: it says so, the cursor is put at the end of the prompt, and no task is made",
    `${await b.text("#task-dialog")} | tasks ${tasksBefore} -> ${await taskCount()}`);
  await b.type("#task-prompt", `${carried}say carried on`);
  ok(await b.evaluate("!document.querySelector('#task-prompt-missing')"), "the refusal goes once the person writes", await b.text("#task-dialog"));
  await b.click("#task-create");
  await b.until(`document.querySelector('#t-key')?.dataset.id !== '${chatId}' && document.querySelector('#t-key')?.textContent !== 'Quick chat' && !document.querySelector('#task').hidden`, "the carried task to open");
  ok(await b.evaluate(`fetch('/api/tasks/${chatId}').then((r) => r.json()).then((v) => v.events.some((e) => e.kind === 'note' && /Carried into/.test(e.data.text)))`), "the chat says which task it was carried into");
  await b.click("#corner-more"); await b.wait("[data-slot=dropdown-menu-content] #news-open", 5000);
  ok(!(await b.evaluate("!!document.querySelector('#sign-out')")), "this user's own browser on the machine, which never signs in, is offered no Sign out");
  await b.key("Escape");
  // The sign-in page. A page password is set while the program runs, and the browser asks by another name than
  // 127.0.0.1 (Chromium sends *.localhost to this machine), so it is not taken as this user's own.
  execFileSync(path.resolve(bin), ["password", "set"], { input: "a page password for the browser\n", env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } });
  const away = url.replace("127.0.0.1", "workroom.localhost");
  const before = b.errors.length;
  await b.evaluate(`location.href = ${JSON.stringify(away)}`);
  await b.until("!!document.querySelector('#signin')", "the sign-in page", 20000);
  ok(/Page password/.test(await b.text("main")), "a browser that is not this user's own on the machine gets the sign-in page", await b.text("main"));
  await b.viewport(390, 844);
  ok(await b.evaluate("parseFloat(getComputedStyle(document.querySelector('#password')).fontSize) >= 16"), "on a phone the sign-in field is at least 16px, so Safari does not zoom the page in");
  await b.viewport();
  await b.type("#password", "not the password");
  await b.click("#signin button");
  await b.until("/not the page password/.test(document.querySelector('#error').textContent)", "the refusal", 20000);
  ok(true, "a wrong password is refused on the page");
  await b.type("#password", "a page password for the browser");
  await b.click("#signin button");
  // The page's frame is there before its state is read: wait for the tasks themselves.
  await b.until("/Two/.test(document.querySelector('#side')?.textContent ?? '')", "the page itself after the sign-in, with its tasks", 30000);
  await shot("signed-in.png");
  ok(/Two/.test(await b.text("#side")), "the right one brings the page itself, with its tasks");
  // A browser that signed in is offered Sign out, in the corner's menu: it ends the session, and the sign-in page is
  // back. This user's own browser on the machine never signs in, and is offered none.
  await b.click("#corner-more"); await b.wait("[data-slot=dropdown-menu-content] #sign-out", 5000);
  await b.click("[data-slot=dropdown-menu-content] #sign-out");
  await b.until("!!document.querySelector('#signin') && !document.querySelector('#signin-part').hidden", "the sign-in page after Sign out", 20000);
  ok(await b.evaluate("fetch('/api/state').then((r) => r.status)") !== 200, "Sign out ends the browser's session: the sign-in page is back, and the API answers it no more");
  await b.type("#password", "a page password for the browser");
  await b.click("#signin button");
  await b.until("/Two/.test(document.querySelector('#side')?.textContent ?? '')", "the page itself after signing in again", 30000);
  ok(b.errors.slice(before).every((e) => !/Content Security Policy|Refused/.test(e)), "the sign-in page breaks none of the page's content rules", b.errors.slice(before).join("; "));

  // The one-time setup link. A second Workroom listens on every address with no password: it prints a link, and the
  // browser that opens it chooses the password.
  let out2 = "";
  second = spawn(path.resolve(bin), ["start", "--home", `${base}/data2`, "--host", "0.0.0.0", "--port", "0"], { env: { ...process.env, WORKROOM_AGENT_PROGRAM: path.join(import.meta.dirname, "fake_claude.py"), WORKROOM_AGENT_LOGIN_FILE: "none", WORKROOM_AGENT_EGRESS: "", WORKROOM_CONFIG: `${base}/settings2/settings.toml`, WORKROOM_HTTPS: "off" } });
  second.stdout.on("data", (d) => (out2 += d)); second.stderr.on("data", (d) => (out2 += d));
  for (let i = 0; i < 100 && !/#setup=[0-9a-f]+/.test(out2); i++) await sleep(100);
  const link = out2.match(/http:\/\/\S+#setup=[0-9a-f]+/)?.[0];
  ok(!!link, "with no password, a start on every address prints a setup link", out2);
  const port2 = out2.match(/is at http:\/\/127\.0\.0\.1:(\d+)/)[1];
  const away2 = `http://workroom.localhost:${port2}/`;
  const before2 = b.errors.length;
  await b.evaluate(`location.href = ${JSON.stringify(away2)}`);
  await b.until("!!document.querySelector('#waiting-part') && !document.querySelector('#waiting-part').hidden", "the page that waits for the link", 20000);
  ok(/setup link/.test(await b.text("#waiting-part")), "without the link, a browser elsewhere is told where the link is", await b.text("main"));
  await b.evaluate(`location.href = ${JSON.stringify(away2 + link.slice(link.indexOf("#")))}; location.reload()`);
  await b.until("!!document.querySelector('#setup-part') && !document.querySelector('#setup-part').hidden", "the page that chooses the password", 20000);
  await shot("choose-password.png");
  await b.type("#new-password", "a password chosen in the browser");
  await b.type("#again", "a different one, by mistake");
  await b.click("#setup button");
  await b.until("/differ/.test(document.querySelector('#setup-error').textContent)", "the mismatch", 10000);
  ok(true, "two passwords that differ are caught on the page");
  await b.evaluate("document.querySelector('#again').value = ''");
  await b.type("#again", "a password chosen in the browser");
  await b.click("#setup button");
  await b.until("!!document.querySelector('#project-add')", "the page itself after choosing", 30000);
  ok(fs.existsSync(`${base}/settings2/page-password`) && !(await b.evaluate("location.href")).includes("setup="),
    "the password is kept, the browser is signed in, and the link leaves the address bar", await b.evaluate("location.href"));
  ok(b.errors.slice(before2).every((e) => !/Content Security Policy|Refused/.test(e)), "choosing the password breaks none of the page's content rules", b.errors.slice(before2).join("; "));
} catch (e) {
  ok(false, "the walk through the page ran to its end", e.message);
  if (process.env.PAGE_DUMP) console.log(await b?.evaluate("'HASH ' + location.hash + ' STATE ' + document.querySelector('#t-state')?.textContent + ' ASKS ' + document.querySelector('#asks')?.textContent + ' TASK ' + document.querySelector('#task')?.innerHTML.length").catch(() => ""), b?.errors.join("\n"));
} finally {
  await b?.close(); second?.kill("SIGTERM"); await w.stop();
}
w.end();
