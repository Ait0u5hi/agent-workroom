// The page. Plain browser JavaScript, no build step. It reads the local API and listens to the live event
// stream. Everything an agent wrote is put on the page as text, never as markup.
const S = { state: null, open: null, looked: null, view: null, tab: "session", seen: new Set(), steps: new Map(), permCall: new Map(), lastEvent: 0, roles: {} };
const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

// Line icons, drawn here so the page needs no image file. Each is one or more SVG path strings on a 24 by 24 grid.
const ICONS = {
  logo: ["M12 3v4", "M12 17v4", "M3 12h4", "M17 12h4", "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8"],
  search: ["M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14", "M20 20l-4-4"],
  plus: ["M12 5v14", "M5 12h14"],
  grid: ["M4 4h6v6H4z", "M14 4h6v6h-6z", "M4 14h6v6H4z", "M14 14h6v6h-6z"],
  inbox: ["M4 13l3-8h10l3 8", "M4 13v6h16v-6h-5l-1 2h-4l-1-2z"],
  check: ["M4 5h16v14H4z", "M8 12l3 3l5-6"],
  link: ["M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1", "M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1"],
  shield: ["M12 3l7 3v6c0 4-3 7-7 9c-4-2-7-5-7-9V6z"],
  gear: ["M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M12 2v3", "M12 19v3", "M2 12h3", "M19 12h3", "M5 5l2 2", "M17 17l2 2", "M5 19l2-2", "M17 7l2-2"],
  yes: ["M5 12.5l4.5 4.5L19 7"],
  no: ["M7 7l10 10", "M17 7L7 17"],
  info: ["M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M12 11v6", "M12 7.5v.5"],
  more: ["M5 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2", "M12 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2", "M19 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2"],
  compass: ["M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M15.5 8.5l-2 5l-5 2l2-5z"],
  branch: ["M6 3v12", "M6 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M18 4a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M18 10c0 5-6 4-12 6"],
};
function icon(name) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24"); svg.setAttribute("class", "i"); svg.setAttribute("aria-hidden", "true");
  for (const d of ICONS[name] ?? []) { const path = document.createElementNS(NS, "path"); path.setAttribute("d", d); svg.append(path); }
  return svg;
}
for (const el of $$("[data-icon]")) el.replaceChildren(icon(el.dataset.icon));

// The look: light or dark as the system is, unless this browser chose one in Settings.
const THEME_KEY = "workroom.theme";
function themeChoice() { try { return localStorage.getItem(THEME_KEY) ?? "system"; } catch { return "system"; } }
function setTheme(v) {
  try { if (v === "system") localStorage.removeItem(THEME_KEY); else localStorage.setItem(THEME_KEY, v); } catch { /* private mode */ }
  if (v === "light" || v === "dark") document.documentElement.dataset.theme = v; else delete document.documentElement.dataset.theme;
}
setTheme(themeChoice());
// The small window under a button of the top bar, put under that button when it opens.
for (const pop of $$(".pop")) pop.addEventListener("toggle", (e) => {
  if (e.newState !== "open") return;
  const r = document.querySelector(`[popovertarget="${pop.id}"]`).getBoundingClientRect();
  pop.style.top = `${Math.round(r.bottom + 6)}px`;
  pop.style.left = `${Math.round(Math.max(8, Math.min(r.left, innerWidth - pop.offsetWidth - 8)))}px`;
});

function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs ?? {})) {
    if (v === false || v === null || v === undefined) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else if (k === "value") el.value = v;
    else if (k === "disabled" || k === "selected" || k === "hidden") el[k] = !!v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat(Infinity)) if (kid !== null && kid !== undefined && kid !== false) el.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
  return el;
}

// A list to choose from: the browser's own <select>, drawn in the page's colours where the browser can
// (appearance: base-select), with a line of help under each choice and a check by the chosen one. Elsewhere (Firefox
// today) it is the browser's plain list of the short names. `options` are [value, label, help].
const BASE_SELECT = typeof CSS !== "undefined" && CSS.supports?.("appearance", "base-select");
function fillPicker(sel, options, current = sel.value) {
  sel.classList.add("pick");
  const kids = options.map(([value, label, help]) => h("option", { value, selected: String(value) === String(current) },
    BASE_SELECT ? [h("span", { class: "opt-label" }, label), help ? h("span", { class: "opt-help" }, help) : null] : label));
  if (BASE_SELECT) kids.unshift(h("button", { type: "button", class: "pick-button", tabindex: "-1" }, document.createElement("selectedcontent")));
  sel.replaceChildren(...kids);
  if (current !== undefined && options.some(([v]) => String(v) === String(current))) sel.value = String(current);
  return sel;
}
const choiceList = (attrs, options, current) => fillPicker(h("select", attrs), options, current);

async function api(method, path, body) {
  const res = await fetch(path, { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) { const e = new Error(data.error ?? `${res.status}`); e.status = res.status; throw e; }
  return data;
}

// What the program says back: one short line in a strip at the bottom of the window, which pushes the page up instead
// of covering it. It goes after 4 seconds; a refusal or an error stays, whole, until it is closed or replaced, since it
// says what to do next. An action ({ label, run }) adds one link, such as Open.
let toastTimer;
function toast(text, bad = false, action = null) {
  const t = $("#toast");
  clearTimeout(toastTimer);
  t.className = bad ? "bad" : "";
  t.setAttribute("role", bad ? "alert" : "status");
  $("#toast-text").textContent = text; $("#toast-text").title = bad ? "" : text;
  $("#toast-act").hidden = !action;
  if (action) { $("#toast-act").textContent = action.label; $("#toast-act").onclick = () => { t.hidden = true; action.run(); }; }
  t.hidden = false;
  if (!bad) toastTimer = setTimeout(() => (t.hidden = true), 4000);
}
// Dialogs and setup end where the strip begins, so it covers none of their buttons either.
function toastRoom() {
  const t = $("#toast");
  document.documentElement.style.setProperty("--toast-room", t.hidden ? "0px" : `${Math.max(0, Math.round(window.innerHeight - t.getBoundingClientRect().top))}px`);
}
new MutationObserver(toastRoom).observe($("#toast"), { attributes: true, attributeFilter: ["hidden"], childList: true, subtree: true, characterData: true });
// On a phone the toast moves down over the tab bar while a dialog or setup is open, so its room changes with them.
new MutationObserver(() => requestAnimationFrame(toastRoom)).observe(document.body, { attributes: true, attributeFilter: ["hidden"], subtree: true });
window.addEventListener("resize", toastRoom);
// Run an action; show what the program answered, refusals included, in its own words.
async function act(fn, okText) {
  try { const r = await fn(); if (okText) toast(okText); return r; }
  catch (e) { toast(e.message, true); if (e.status === 409 && /Before you start/.test(e.message)) loadConsent().catch(() => {}); return null; }
  finally { reloadSoon(); refreshSoon(); }
}

// Finishing a task ends its work; in a git project it merges the task's branch into the base branch.
const STATE_WORDS = { new: ["not started", ""], working: ["agent working", "info"], reviewing: ["under review", "info"], idle: ["ready for you", "warn"], reviewed: ["reviewed", "ok"], merged: ["finished", "ok"], discarded: ["discarded", ""] };
// Where a task stands for the person: what the Cockpit and the left column sort by. A task whose agent asks something
// waits on the person, whatever its state says. A turn that failed leaves the task waiting too, but with nothing new in
// it to review or finish: it is told apart from a turn that ended well.
const turnFailed = (t) => ["idle", "reviewed"].includes(t.state) && t.last_turn?.state === "failed";
function stageOf(t) {
  if (t.pending > 0) return "asks";
  if (t.state === "new") return "new";
  if (["working", "reviewing"].includes(t.state)) return "running";
  if (turnFailed(t)) return "failed";
  if (t.state === "idle" || t.state === "reviewed") return t.review && t.review_current ? "reviewed" : "yours";
  if (t.state === "merged") return "finished";
  return "other";
}
const STAGE_DOT = { asks: "warn", failed: "bad", yours: "warn", running: "info", reviewed: "ok", finished: "", new: "", other: "" };
function statePill(task) {
  if (task.pending > 0) return h("span", { class: "pill bad" }, "needs your answer");
  if (turnFailed(task)) return h("span", { class: "pill bad", title: task.last_turn.outcome ?? "" }, "turn failed");
  const [word, cls] = STATE_WORDS[task.state] ?? [task.state, ""];
  return h("span", { class: `pill ${cls} ${["working", "reviewing"].includes(task.state) ? "live" : ""}` }, word);
}
const when = (ts) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
const short = (sha) => (sha ?? "").slice(0, 10);
const seconds = (ms) => `${Math.round((ms ?? 0) / 100) / 10} s`;
const money = (x) => (x ? `$${Number(x).toFixed(4)}` : "");

// ------------------------------------------------------------------ before you start

// What Workroom does, in plain words, read once before any agent starts. The server builds the text from the settings it
// runs with and refuses to start an agent until this text, as it reads now, is accepted.
async function loadConsent(show = true) {
  S.consent = await api("GET", "/api/consent");
  $("#consent-banner").hidden = S.consent.accepted;
  if (!S.consent.accepted) { if (show && $("#setup").hidden) showConsent(); }
  else $("#consent").hidden = true;
}
// The text as a person reads it: what agents can and can't do side by side, their rules, what is good to know, and
// the paths and per-project settings it rests on folded under "Show details".
// The same text as a picture: this machine, the sandbox in it with the agent and its copy, and the one way out to
// the network, a proxy that lets through only the places on the list. Drawn from the text's own details.
function wallPicture(t) {
  const items = (label) => t.details.find((d) => d.label === label)?.items ?? [];
  const net = t.details.find((d) => d.label === "Network");
  const places = net?.code ? net.items : [];
  const extra = [...items("Tool folders, read-only"), ...items("Other folders, read-only")].length;
  return h("div", { class: "cs-picture", role: "img", "aria-label": places.length ? `Agents work in a sandbox on a copy of your project, on this machine. Their only way out is a proxy to ${places.join(", ")}.` : "Agents work in a sandbox on a copy of your project, on this machine, with no network at all." },
    h("div", { class: "cs-machine" }, h("div", { class: "cs-label" }, "Your machine"),
      h("div", { class: "cs-unseen" }, icon("no"), "Your home folder, keys and other projects: not seen"),
      h("div", { class: "cs-box" }, h("div", { class: "cs-label" }, icon("shield"), "Sandbox"),
        h("div", { class: "cs-agent" }, h("b", {}, "The agent"), h("span", {}, "a copy of the project"), extra ? h("span", {}, "folders you added, read-only") : null))),
    h("div", { class: `cs-door ${places.length ? "" : "shut"}` }, h("span", { class: "cs-arrow" }), h("span", {}, places.length ? "one door: a proxy" : "no door")),
    h("div", { class: "cs-out" }, h("div", { class: "cs-label" }, "The network"),
      places.length ? h("ul", { class: "cs-list ok" }, places.map((x) => h("li", {}, h("span", { class: "cs-mark" }, icon("yes")), h("span", { class: "mono" }, x.replace(/:443$/, ""))))) : null,
      h("ul", { class: "cs-list no" }, h("li", {}, h("span", { class: "cs-mark" }, icon("no")), h("span", {}, places.length ? "everything else" : "everywhere, the model's service too")))));
}
function consentNodes(t) {
  const list = (items, mark, cls) => h("ul", { class: `cs-list ${cls}` }, items.map((x) => h("li", {}, h("span", { class: "cs-mark" }, icon(mark)), h("span", {}, x))));
  return [
    wallPicture(t),
    h("div", { class: "cs-card cs-two" },
      h("div", {}, h("div", { class: "cs-head ok" }, "Agents can"), list(t.can, "yes", "ok")),
      h("div", {}, h("div", { class: "cs-head no" }, "Agents can't"), list(t.cannot, "no", "no"))),
    h("div", { class: "cs-card" }, h("div", { class: "cs-head" }, "Your rules"),
      h("div", { class: "cs-rules" }, t.rules.map((r) => h("div", { class: "cs-rule" }, h("span", {}, r.label), h("span", { class: `pill ${{ ok: "ok", no: "bad", ask: "info" }[r.tone] ?? ""}` }, r.value)))),
      t.rules_note.map((n) => h("p", { class: "dim small cs-note" }, n))),
    t.projects ? h("div", { class: "cs-card" }, h("div", { class: "cs-head" }, "Projects with their own settings"), h("p", { class: "cs-note" }, t.projects)) : null,
    h("div", { class: "cs-card" }, h("div", { class: "cs-head" }, "Good to know"), list(t.good_to_know, "info", "info")),
    h("details", { class: "cs-details" }, h("summary", {}, "Read the details"),
      h("dl", {}, t.details.map((d) => [h("dt", {}, d.label), h("dd", {}, d.items.map((x) => h("div", { class: d.code ? "mono" : "" }, x)))]))),
  ].filter(Boolean); // replaceChildren would write a left-out card as the word "null"
}
function showConsent() {
  const c = S.consent;
  $("#consent-intro").textContent = c.text.intro;
  const changed = $("#consent-changed");
  changed.hidden = !c.changed?.length;
  changed.textContent = c.changed?.length ? `You accepted this before. Since then, this changed: ${c.changed.join(", ")}.` : "";
  $("#consent-body").replaceChildren(...consentNodes(c.text));
  $("#consent").hidden = false;
  $("#consent-accept").focus();
}
async function acceptConsent() {
  const r = await act(() => api("POST", "/api/consent", { hash: S.consent.hash }), "Accepted. It is in the record.");
  if (r) { S.consent = r; $("#consent").hidden = true; $("#consent-banner").hidden = true; checkRecord(); }
  else await loadConsent().catch(() => {});
}

// ------------------------------------------------------------------ settings

// The settings file, as the server reads it now, in sections a person reads: a plain label and one line of help first,
// the file's own key small beneath, and the control that fits the setting (Allow / Ask / Deny for a rule, a list for
// places and folders, a box for a name). A change saves at once and says "Saved" beside itself; what waits for a
// restart is gathered in one bar with a Restart button. Errors are shown on the row that caused them.
const SECTIONS = [["general", "General"], ["agent", "Agent"], ["network", "Network"], ["rules", "Rules"], ["advanced", "Advanced"]];
// Each setting's section, label and help. A setting this page does not know yet goes by its key's first word.
const SETTING_WORDS = {
  host: ["general", "Page address", "Where the page listens. Any address other than this computer's own asks other browsers for the page password."],
  port: ["general", "Port", "The port of the page."],
  "agent.program": ["agent", "Agent program", "The program each agent runs."],
  "agent.login_file": ["agent", "Sign-in file", "The agent program's sign-in, shown to it read-only. none: no sign-in."],
  "agent.tools": ["agent", "Tool folders", "Folders of tools every agent may use, read-only."],
  "agent.extra_ro": ["agent", "More read-only folders", "Other folders an agent sees, read-only, each as SOURCE=WHERE IT SEES IT."],
  "agent.egress": ["network", "Places agents may reach", "Through a proxy run for each session. Everything else is refused."],
  "rules.edits": ["rules", "Changing a file", "When an agent wants to change a file in its copy of the project."],
  "rules.commands": ["rules", "Running a command", "Tests, installs and scripts, inside the sandbox."],
  "rules.read_commands": ["rules", "A command that only reads", "Listing, reading and searching files (ls, cat, grep and the like). Ask: these follow the rule on commands."],
  "rules.other_tools": ["rules", "Other tools", "Anything else an agent asks to use."],
  "rules.finish_unreviewed": ["rules", "Finishing without an approving review", "Finishing a change that no review approved as it is."],
  home: ["advanced", "Data folder", "Where tasks, their copies and the record are kept."],
  "agent.kind": ["agent", "Kind of agent", "Which agent program runs, and how Workroom talks to it."],
  "agent.args": ["agent", "Words that start its ACP mode", "For an agent that speaks ACP. Split at spaces."],
};
// The words to show for a setting's choices, with a line of help each, where the file's own word would say little.
const CHOICE_LABELS = {
  "agent.kind": { claude: ["Claude Code", "The claude program, in its stream mode"], antigravity: ["Antigravity", "The agy program, through ACP"], copilot: ["GitHub Copilot", "The copilot program, through ACP"], acp: ["Another ACP agent", "Any program that speaks the Agent Client Protocol"] },
};
const choiceLabel = (key, c) => CHOICE_LABELS[key]?.[c] ?? [c, ""];
const sectionOf = (key) => SETTING_WORDS[key]?.[0] ?? (key.startsWith("rules.") ? "rules" : key.startsWith("agent.") ? "agent" : "general");
const CHOICE_WORDS = { allow: "Allow", ask: "Ask", deny: "Deny" };
// The lists a setting can be: how its items are joined in the file, and what an item looks like.
const LISTS = { "agent.egress": [",", "host:port, e.g. registry.npmjs.org:443"], "agent.tools": [":", "a folder, e.g. /opt/tools/bin"], "agent.extra_ro": [",", "SOURCE=WHERE, e.g. /srv/data=/data"] };
// The default, as the setting's own description gives it: "(default ask)", "(default: `claude` found on PATH)".
function defaultOf(r) {
  const m = /\(default:? ([^);]*)/.exec(r.what ?? "");
  return m ? m[1].trim() : null;
}
const nothing = (key) => (key === "agent.egress" ? "Nothing: agents reach no network at all." : "None.");

// One row: label, help and key on the left, the control on the right. `scope` says where the value lives:
//   own       the value set here (the file's for every project, the project's for one), null when not set
//   inherited the value in force when nothing is set here, and words for where it comes from
//   save(v)   v null takes the value out
function settingRow(r, scope) {
  const [, label, help] = SETTING_WORDS[r.key] ?? [null, r.key, r.what];
  const own = scope.own;
  const shown = own ?? scope.inherited;
  const busy = S.settingBusy === `${scope.id}:${r.key}`;
  const saved = S.settingSaved?.[`${scope.id}:${r.key}`] && Date.now() - S.settingSaved[`${scope.id}:${r.key}`] < 4000;
  const error = S.settingError?.[`${scope.id}:${r.key}`];
  const fid = (part) => `${scope.id}:${r.key}:${part}`;
  let control;
  if (scope.readonly) {
    control = h("div", { class: "setting-fixed mono small" }, shown ?? "");
  } else if (r.choices && r.key.startsWith("rules.")) {
    // A rule: its words side by side, the one in force pressed.
    control = h("div", { class: "seg setting-seg", role: "group", "aria-label": label },
      r.choices.map((c) => h("button", { type: "button", "data-value": c, "data-fid": fid(c), "aria-pressed": String(shown === c), class: shown === c ? "on" : "", disabled: busy,
        onclick: () => { if (own !== c) scope.save(c); } }, CHOICE_WORDS[c] ?? c)));
  } else if (r.choices) {
    const def = scope.inherited;
    control = choiceList({ "aria-label": label, "data-fid": fid("pick") },
      [["", def ? `${scope.unsetWords.replace(/ \(.*\)$/, "")} (${choiceLabel(r.key, def)[0]})` : scope.unsetWords, def ? choiceLabel(r.key, def)[1] : ""], ...r.choices.map((c) => [c, ...choiceLabel(r.key, c)])], own ?? "");
    control.addEventListener("change", () => scope.save(control.value || null));
  } else if (LISTS[r.key]) {
    const [sep, hint] = LISTS[r.key];
    // Nothing set anywhere: the network list in force is the agent kind's own, which the description only names in
    // words ("the kind's, ..."), so the running list stands in for it. Adding to it then keeps the model's own host.
    const listed = own === null && r.key === "agent.egress" && (shown === null || shown === defaultOf(r)) ? (S.state?.agent?.network ?? []).join(sep) : shown;
    const items = (listed ?? "").split(sep).map((x) => x.trim()).filter(Boolean);
    const input = h("input", { type: "text", class: "mono", placeholder: hint, "aria-label": `Add to ${label}`, "data-fid": fid("add"), autocomplete: "off", spellcheck: "false" });
    const add = () => {
      let x = input.value.trim();
      if (!x) return;
      if (r.key === "agent.egress" && !/:\d+$/.test(x)) x = `${x}:443`;
      if (!items.includes(x)) scope.save([...items, x].join(sep));
    };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") add(); });
    control = h("div", { class: "setting-list" },
      h("div", { class: "chips" }, items.length ? items.map((x, i) => h("span", { class: "chip host", "data-item": x }, x,
        h("button", { class: "x", type: "button", title: `Take ${x} off`, "aria-label": `Take ${x} off`, "data-fid": fid(`x${i}`), onclick: () => scope.save(items.filter((_, j) => j !== i).join(sep)) }, "×"))) : h("span", { class: "dim small" }, nothing(r.key))),
      h("div", { class: "row" }, input, h("button", { type: "button", "data-fid": fid("addbtn"), onclick: add }, "Add")));
  } else {
    // A name or a number: saved when the box is left or Enter is pressed. An empty box takes the value out.
    const input = h("input", { type: "text", class: "mono", value: own ?? "", placeholder: scope.inherited ?? "", "aria-label": label, "data-fid": fid("text"), autocomplete: "off", spellcheck: "false" });
    const commit = () => { const v = input.value.trim(); if (v !== (own ?? "")) scope.save(v || null); };
    input.addEventListener("change", commit);
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") input.blur(); });
    control = input;
  }
  return h("div", { class: "setting", "data-key": r.key },
    h("div", { class: "setting-text" },
      h("div", { class: "setting-label" }, label, saved ? h("span", { class: "saved" }, "✓ Saved") : null, r.restart ? h("span", { class: "pill info", title: "Saved, and used from the next start" }, "after restart") : null),
      h("div", { class: "setting-help" }, help, scope.means ? ` ${scope.means}` : ""),
      h("div", { class: "setting-key" }, h("span", { class: "mono" }, r.key), " · ", scope.from,
        own !== null && !scope.readonly ? [" · ", h("button", { class: "link", type: "button", "data-fid": fid("reset"), onclick: () => scope.save(null) }, scope.resetWords)] : null),
      scope.note ? h("div", { class: "setting-note" }, scope.note) : null,
      error ? h("div", { class: "setting-error", role: "alert" }, error) : null),
    h("div", { class: "setting-control" }, control));
}
// Re-render without losing the person's place: the focused control is found again by its id.
function keepFocus(render) {
  const fid = document.activeElement?.dataset?.fid;
  render();
  if (fid) document.querySelector(`[data-fid="${CSS.escape(fid)}"]`)?.focus();
}
async function saveSetting(id, key, call) {
  S.settingBusy = `${id}:${key}`; S.settingError = { ...S.settingError, [`${id}:${key}`]: null };
  try { await call(); S.settingSaved = { ...S.settingSaved, [`${id}:${key}`]: Date.now() }; setTimeout(() => (S.settingSaved?.[`${id}:${key}`] ? rerenderSettings() : null), 4100); }
  catch (e) { S.settingError = { ...S.settingError, [`${id}:${key}`]: e.message }; }
  finally { S.settingBusy = null; rerenderSettings(); }
}
function rerenderSettings() {
  if (!$("#settings").hidden && S.settings) keepFocus(renderSettings);
  if (!$("#project-settings").hidden && S.projectSettings) keepFocus(renderProjectSettings);
}

const BY_WORDS = { flag: (r) => `given with --${r.key} at the start`, environment: (r) => `from ${r.variable}`, file: () => "set in the settings file", default: () => "default" };
async function loadSettings() {
  S.settings = await api("GET", "/api/settings");
  renderSettings();
}
function renderSettings() {
  const v = S.settings;
  S.settingsSection ??= "rules";
  $("#settings-nav").replaceChildren(...SECTIONS.map(([k, words]) => {
    const n = k === "advanced" ? v.settings.filter((r) => r.by === "environment").length : 0;
    return h("button", { type: "button", "data-section": k, "aria-current": String(S.settingsSection === k), class: S.settingsSection === k ? "on" : "", onclick: () => { S.settingsSection = k; renderSettings(); } },
      words, v.settings.some((r) => r.restart && sectionOf(r.key) === k) ? h("span", { class: "dot info", title: "a change here waits for a restart" }) : null,
      n ? h("span", { class: "count", title: "settings decided by the environment" }, String(n)) : null);
  }));
  const rows = (k) => v.settings.filter((r) => sectionOf(r.key) === k).map((r) => {
    const def = defaultOf(r);
    const wins = ["environment", "flag"].includes(r.by);
    const rule = RULE_WORDS[r.key]?.[1];
    const shown = r.file_value ?? (wins ? r.value : r.choices ? def : r.value ?? def);
    return settingRow(r, {
      id: "all", own: r.file_value, inherited: wins ? r.value : r.value ?? def, readonly: !r.page_can_change,
      from: BY_WORDS[r.by]?.(r) ?? r.by, resetWords: "Reset to default", unsetWords: def ? `Default (${def})` : "Default",
      means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
      note: !r.page_can_change ? `Changed in a terminal: workroom config set ${r.key} VALUE` : wins && r.file_value !== null ? `The file says "${r.file_value}", but ${r.by === "flag" ? `--${r.key}` : r.variable} wins over it.` : wins ? `${r.by === "flag" ? `--${r.key}` : r.variable} decides this, over the file.` : null,
      save: (value) => saveSetting("all", r.key, async () => { S.settings = await api("POST", "/api/settings", value === null ? { key: r.key, unset: true } : { key: r.key, value }); }),
    });
  });
  const advanced = v.settings.filter((r) => r.by === "environment");
  $("#settings-body").replaceChildren(...SECTIONS.map(([k, words]) => h("section", { class: "settings-sec", "data-section": k, hidden: S.settingsSection !== k },
    h("h3", {}, words), ...rows(k), ...(k === "general" ? browserRows() : []),
    k === "advanced" ? h("div", { class: "setting-extra" },
      h("div", { class: "setting-label" }, "Settings file"), h("div", { class: "mono small" }, v.file ?? "None: set HOME or WORKROOM_CONFIG."),
      h("div", { class: "setting-label spaced" }, "Decided by the environment"),
      advanced.length ? h("ul", { class: "plain small" }, advanced.map((r) => h("li", {}, h("span", { class: "mono" }, r.variable), ` sets ${r.key}, over the file`))) : h("div", { class: "dim small" }, "Nothing: the file and the defaults decide every setting."),
      h("p", { class: "dim small" }, "Every change made here is written to the record. In a terminal: workroom config set KEY VALUE")) : null)));
  restartBar("#settings-restart", v.settings.filter((r) => r.restart), v.settings.some((r) => r.restart && r.widening));
}
// Two choices kept in this browser, not in the settings file: the look, and notifications.
function browserRows() {
  const seg = (key, label, help, choices, current, pick, note) => h("div", { class: "setting", "data-key": key },
    h("div", { class: "setting-text" }, h("div", { class: "setting-label" }, label), h("div", { class: "setting-help" }, help),
      h("div", { class: "setting-key" }, "kept in this browser"), note ? h("div", { class: "setting-note" }, note) : null),
    h("div", { class: "setting-control" }, h("div", { class: "seg setting-seg", role: "group", "aria-label": label },
      choices.map(([v, words]) => h("button", { type: "button", "data-value": v, "data-fid": `browser:${key}:${v}`, "aria-pressed": String(current === v), class: current === v ? "on" : "",
        onclick: () => { if (current !== v) pick(v); } }, words)))));
  const rows = [h("h3", { class: "settings-sub" }, "This browser"),
    seg("browser.theme", "Look", "Light or dark, or as this device is set.", [["system", "As the system"], ["light", "Light"], ["dark", "Dark"]], themeChoice(),
      (v) => { setTheme(v); keepFocus(renderSettings); })];
  if (typeof Notification !== "undefined") {
    rows.push(seg("browser.notify", "Notifications", "A browser notification when an agent waits on you and this page is not in view.", [["off", "Off"], ["on", "On"]], notifyOn() ? "on" : "off",
      (v) => (v === "on" ? turnNotifyOn() : turnNotifyOff()).catch((e) => toast(e.message, true)).finally(() => keepFocus(renderSettings)),
      Notification.permission === "denied" ? "This browser blocks notifications from this page: allow them in its site settings." : null));
  }
  return rows;
}
// One bar for every change that waits for a restart, with the button that restarts.
function restartBar(sel, waiting, widening) {
  const bar = $(sel);
  bar.hidden = !waiting.length && !S.restarting;
  if (S.restarting) return;
  const n = waiting.length;
  $(".rb-text", bar).textContent = `${n} saved change${n === 1 ? "" : "s"} take${n === 1 ? "s" : ""} effect after a restart.${widening ? " \"Before you start\" asks again then." : ""}`;
  $(".rb-go", bar).disabled = false;
}
// Start Workroom again from the page. The server refuses while an agent or a check is at work, and says why. The
// page waits for the new start to answer, then loads again.
async function restartWorkroom(bar) {
  const go = $(".rb-go", bar), text = $(".rb-text", bar);
  go.disabled = true; text.textContent = "Restarting…"; S.restarting = true;
  let r;
  try { r = await api("POST", "/api/restart", {}); }
  catch (e) { S.restarting = false; go.disabled = false; text.textContent = e.message; text.classList.add("bad-text"); return; }
  const next = new URL(location.href);
  if (r.port && String(r.port) !== (next.port || (next.protocol === "https:" ? "443" : "80"))) { next.port = String(r.port); setTimeout(() => (location.href = next.href), 4000); return; }
  await new Promise((ok) => setTimeout(ok, 1200));
  for (let i = 0; i < 120; i++) {
    const up = await fetch("/api/state").then((x) => x.ok || x.status === 401).catch(() => false);
    if (up) return location.reload();
    await new Promise((ok) => setTimeout(ok, 500));
  }
  S.restarting = false; text.textContent = "Workroom did not come back. Look where it runs (its terminal or its service).";
}
for (const bar of $$(".restart-bar")) $(".rb-go", bar).addEventListener("click", () => restartWorkroom(bar));
async function openSettings() {
  try { await loadSettings(); $("#settings").hidden = false; $("#settings-close").focus(); }
  catch (e) { toast(e.message, true); }
}

// A project's own settings: each one a project can have, with its own value, or the one every project has and a way
// back to it.
async function openProjectSettings(id) {
  try { S.projectSettings = await api("GET", `/api/projects/${id}/settings`); renderProjectSettings(); $("#project-settings").hidden = false; $("#ps-close").focus(); }
  catch (e) { toast(e.message, true); }
}
function renderProjectSettings() {
  const v = S.projectSettings;
  const name = S.state?.projects.find((p) => p.id === v.project)?.name ?? v.path;
  $("#ps-title").textContent = `Settings of ${name}`;
  $("#ps-file").textContent = v.file ? `${v.path} · saved in ${v.file}. In a terminal: workroom config project DIR set KEY VALUE` : v.path;
  const groups = SECTIONS.filter(([k]) => v.settings.some((r) => sectionOf(r.key) === k));
  $("#ps-body").replaceChildren(...groups.map(([k, words]) => h("section", { class: "settings-sec", "data-section": k }, h("h3", {}, words),
    v.settings.filter((r) => sectionOf(r.key) === k).map((r) => {
      const every = r.every_project ?? defaultOf(r);
      const rule = RULE_WORDS[r.key]?.[1];
      const shown = r.value ?? every;
      const words = (x) => (x === null || x === undefined ? "the default" : x === "" ? "none" : CHOICE_WORDS[x] ?? x);
      return settingRow(r, {
        id: `p${v.project}`, own: r.value, inherited: every,
        from: r.value === null ? `inherits every project's: ${words(every)}` : "this project's own",
        resetWords: "Use every project's", unsetWords: `As every project (${words(every)})`,
        means: rule && shown && rule[shown] ? `${CHOICE_WORDS[shown] ?? shown}: ${rule[shown]}.` : "",
        save: (value) => saveSetting(`p${v.project}`, r.key, async () => { S.projectSettings = await api("POST", `/api/projects/${v.project}/settings`, value === null ? { key: r.key, unset: true } : { key: r.key, value }); }),
      });
    }))));
  $("#ps-body").append(projectAllowed(v.project, v.allowed ?? []), decisionAreasSec(v.project, v.decision_areas ?? ""));
  restartBar("#ps-restart", v.settings.filter((r) => r.restart), v.settings.some((r) => r.restart));
}
// The areas a project's decisions are sorted by: the person's own words, told to its agents. None: each agent uses its own.
function decisionAreasSec(id, areas) {
  const input = h("input", { type: "text", id: "ps-areas", value: areas, placeholder: "e.g. gameplay, art, sound (none: the agent's own words)", autocomplete: "off" });
  const save = h("button", { id: "ps-areas-save", type: "button", disabled: true, onclick: async () => {
    const r = await act(() => api("POST", `/api/projects/${id}/decision-areas`, { areas: input.value }), "Saved: agents of this project are told these areas from their next turn.");
    if (r) { input.value = r.areas; save.disabled = true; await loadState(); }
  } }, "Save");
  input.addEventListener("input", () => (save.disabled = false));
  return h("section", { class: "settings-sec", "data-section": "decision-areas" }, h("h3", {}, "Decision areas"),
    h("p", { class: "dim small" }, "Agents report the decisions they make, each with an area. Name this project's areas, separated by commas, to sort them in Decisions."),
    h("div", { class: "row" }, input, save));
}
// What a person allowed for every task of a project, in answer to an agent's request, each with a way to take it back.
// These are answers, not settings: they hold at once, are written to the record, and do not change "Before you start".
function projectAllowed(id, list) {
  return h("section", { class: "settings-sec", "data-section": "allowed", id: "ps-allowed" }, h("h3", {}, "Always allowed in this project"),
    h("p", { class: "dim small" }, list.length ? "Your \"always allow\" answers for every task of this project. The rules above still win: a rule that refuses wins over these." : "Nothing yet. Answer a request with \"Always allow … in this project\" and it shows here."),
    list.map((r) => h("div", { class: "row allowed-row", "data-rule": r.id }, h("span", { class: "mono grow" }, r.words), h("span", { class: "dim small" }, ago(r.created_ts)),
      h("button", { class: "allowed-remove", type: "button", onclick: async () => {
        const ok = await act(() => api("POST", `/api/projects/${id}/rules/${r.id}/remove`, {}), "Taken back: those requests ask again.");
        if (ok) { S.projectSettings = await api("GET", `/api/projects/${id}/settings`); $("#ps-allowed")?.replaceWith(projectAllowed(id, S.projectSettings.allowed ?? [])); }
      } }, "Take back"))));
}

// ------------------------------------------------------------------ the side column

async function loadState() {
  S.state = await api("GET", "/api/state");
  const st = S.state;
  const net = st.agent.network ?? [];
  renderWall(st.agent, net);
  const sel = $("#task-project");
  const chosen = sel.value;
  fillPicker(sel, projectOptions(st.projects), chosen || st.projects[0]?.id);
  $("#task-new").disabled = $("#tab-new").disabled = st.projects.length === 0;
  editsChoice(editsRuleOf(sel.value));
  modelChoice(sel.value);
  renderSide();
  renderCockpit();
  if (S.viewName === "tasks") renderTaskTable();
  noticeWaiting(st);
}
const projectName = (id) => S.state?.projects.find((p) => p.id === id)?.name ?? "";
// The top bar says where agents run in a few words, and its popover has the detail.
function renderWall(a, net) {
  const fenced = !!a.sandbox && a.sandbox !== "not fenced";
  const b = $("#agent-line");
  b.replaceChildren(icon("shield"), `${fenced ? "Sandboxed" : "Not sandboxed"}, ${net.length ? `reaches ${net.length} place${net.length === 1 ? "" : "s"}` : "no network"}`);
  b.className = `chip ${fenced ? "" : "bad"}`;
  $("#wall-pop").replaceChildren(h("h4", {}, "Where agents run"), sandboxFacts(),
    h("div", { class: "row spaced" }, h("button", { type: "button", onclick: () => { $("#wall-pop").hidePopover(); go("sandbox"); } }, "Open the Sandbox page")));
}
// The left column: where to go, and every task under its project, with a dot for where it stands.
function renderSide() {
  const st = S.state;
  const needs = st.tasks.filter((t) => ["asks", "failed", "yours", "reviewed"].includes(stageOf(t)));
  for (const c of ["#needs-count", "#tab-needs-n", "#needs-h-n"]) { $(c).textContent = String(needs.length); $(c).hidden = !needs.length; }
  $("#tasks-count").textContent = String(st.tasks.length);
  $("#projects").replaceChildren(...(st.projects.length ? st.projects.map((p) => h("div", { class: "project", "data-project": p.id },
    h("div", { class: "pname", title: p.path }, icon("branch"), h("span", {}, p.name),
      h("button", { class: "add", type: "button", title: `New task in ${p.name}`, "aria-label": `New task in ${p.name}`, onclick: () => newTask(p.id) }, "+")),
    st.tasks.filter((t) => t.project_id === p.id && t.state !== "merged").map(taskLink),
    st.tasks.filter((t) => t.project_id === p.id && t.state === "merged").slice(0, 3).map(taskLink))) : [h("div", { class: "empty-note" }, "No project yet.")]));
  if (!$("#jump-menu").hidden) renderJump();
}
function taskLink(t) {
  return h("button", { class: `tnav ${t.id === S.open ? "open" : ""}`, type: "button", "data-task": t.id, onclick: () => go(`task-${t.id}`) },
    h("span", { class: `dot ${STAGE_DOT[stageOf(t)]}` }), h("span", { class: "t" }, t.title), h("span", { class: "k" }, `T${t.id}`));
}
// The choices on file edits for a new task, as the person's rules leave them.
const editsOptions = (rule) => (rule === "allow" ? [["accept-edits", "Allowed by your rules", "Your rules let agents change files without asking"]]
  : rule === "deny" ? [["ask", "Refused by your rules", "Your rules refuse every change to a file"]]
  : [["ask", "Ask me each time", "Every edit waits for you in Needs you"], ["accept-edits", "Allow in the sandbox", "Edits its copy freely; you still review before anything is finished"]]);
// The model a task's agent uses. The empty value leaves it to the agent program.
const MODEL_OPTIONS = [["", "Agent's default", "Whatever the agent program is set to use"], ["haiku", "Haiku", "Fastest and cheapest"], ["sonnet", "Sonnet", "Balanced, for everyday work"], ["opus", "Opus", "Most capable, slowest"]];
const projectOptions = (projects) => projects.map((p) => [p.id, p.name, p.path]);
// ------------------------------------------------------------------ what waits on the person

// The tab's title counts the requests and questions that wait on the person, so a page in another tab still says so.
// With notifications on, each new one, and each task that becomes ready for the person, is a browser notification
// too, unless that task is open in a page they are looking at. What was there when the page loaded is not announced.
const TITLE = document.title;
const NOTIFY_KEY = "workroom.notify";
const READY_STATES = new Set(["idle", "reviewed"]);
const seen = { asks: null, states: null };
// The tab's icon: the logo, with an amber dot while something waits on the person, a green one while agents work.
let faviconDot;
function favicon(dot) {
  if (dot === faviconDot) return;
  faviconDot = dot;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#3b7be8" stroke-width="2.2" stroke-linecap="round"><path d="M12 3v4M12 17v4M3 12h4M17 12h4"/><circle cx="12" cy="12" r="4"/>${dot ? `<circle cx="19" cy="5" r="5" fill="${dot}" stroke="none"/>` : ""}</svg>`;
  $("#favicon").href = `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
function notifyOn() { return typeof Notification !== "undefined" && Notification.permission === "granted" && localStorage.getItem(NOTIFY_KEY) === "on"; }
function notify(text, body, taskId, tag) {
  if (!notifyOn() || (!document.hidden && S.open === taskId)) return;
  try {
    const n = new Notification(text, { body, tag });
    n.onclick = () => { window.focus(); go(`task-${taskId}`); n.close?.(); };
  } catch { /* the browser said no */ }
}
function noticeWaiting(st) {
  const waiting = st.waiting ?? [];
  const running = (st.tasks ?? []).filter((t) => ["working", "reviewing"].includes(t.state)).length;
  document.title = `${waiting.length ? `(${waiting.length}) ` : ""}${running ? `${running} running · ` : ""}${TITLE}`;
  favicon(waiting.length ? "#e8a93b" : running ? "#4cc38a" : null);
  const asks = new Set(waiting.map((w) => w.permission_id));
  const states = new Map((st.tasks ?? []).map((t) => [t.id, t.state]));
  if (seen.asks) {
    for (const w of waiting) {
      if (seen.asks.has(w.permission_id)) continue;
      const what = w.tool === "AskUserQuestion" ? "asks you a question" : `asks to use ${w.tool}`;
      notify(`T${w.task_id} ${what}`, `${w.title}: ${w.what}`, w.task_id, `ask-${w.permission_id}`);
    }
    for (const [id, state] of states) {
      const was = seen.states.get(id);
      if (was && was !== state && READY_STATES.has(state) && !waiting.some((w) => w.task_id === id)) {
        const t = st.tasks.find((x) => x.id === id);
        notify(`T${id} is ready for you`, t?.title ?? "", id, `ready-${id}`);
      }
    }
  }
  if (seen.asks && waiting.some((w) => !seen.asks.has(w.permission_id))) offerNotify();
  seen.asks = asks; seen.states = states;
}
// Notifications are turned on and off in Settings. The first time an agent waits on the person, the page offers them
// once, in this browser, if the browser has not been asked yet.
function offerNotify() {
  if (typeof Notification === "undefined" || Notification.permission !== "default") return;
  try { if (localStorage.getItem(NOTIFY_KEY) || localStorage.getItem(`${NOTIFY_KEY}.offered`)) return; localStorage.setItem(`${NOTIFY_KEY}.offered`, "1"); } catch { return; }
  toast("An agent waits on you. Get a browser notification when this page is not in view?", false, { label: "Turn on", run: () => turnNotifyOn().catch((e) => toast(e.message, true)) });
}
async function turnNotifyOn() {
  const answer = Notification.permission === "granted" ? "granted" : await Notification.requestPermission();
  if (answer === "granted") localStorage.setItem(NOTIFY_KEY, "on");
  else toast("This browser blocks notifications from this page. Allow them in its site settings.", true);
}
async function turnNotifyOff() { localStorage.setItem(NOTIFY_KEY, "off"); }
// ------------------------------------------------------------------ the project's check

// The command Workroom runs on a task's work after each turn of the agent, set per project. Any command that ends
// with 0 when the work is fine: tests, a linter, a build. Empty means no check.
// The check gets the files of the task's commit; folders named in the second box (ignored ones, such as installed
// packages) are carried in from the task's worktree.
function checkCommandRow(p) {
  const input = h("input", { type: "text", class: "check-command mono", value: p.check_command ?? "", placeholder: "check command, e.g. make test (none)", autocomplete: "off", spellcheck: "false" });
  const prepare = h("input", { type: "text", class: "check-prepare mono", value: p.check_prepare ?? "", placeholder: "prepare first, e.g. npm ci (none)", autocomplete: "off", spellcheck: "false",
    title: "A command run before the check, such as an install or a build. When it fails, the check could not run: the work was not checked, which is not the same as failing." });
  const carry = h("input", { type: "text", class: "check-carry mono", value: p.check_carry ?? "", placeholder: "folders it needs from the work, e.g. node_modules (none)", autocomplete: "off", spellcheck: "false",
    title: "The check gets the files of the task's commit only. Name ignored folders it needs from the task's work, such as installed packages, separated by commas." });
  const save = h("button", { class: "check-save", type: "button", disabled: true, onclick: async () => {
    const r = await act(() => api("POST", `/api/projects/${p.id}/check-command`, { command: input.value, prepare: prepare.value, carry: carry.value }), input.value.trim() ? "Saved: Workroom runs it after each turn of the agent." : "Saved: no check.");
    if (r) { await loadState(); if (S.open) await refreshTask(); }
  } }, "Save");
  const changed = () => (save.disabled = input.value.trim() === (p.check_command ?? "") && prepare.value.trim() === (p.check_prepare ?? "") && carry.value.trim() === (p.check_carry ?? ""));
  for (const box of [input, prepare, carry]) box.addEventListener("input", changed);
  return h("div", { class: "check-box" },
    h("div", { class: "row check-row", title: "Workroom runs this command itself on the files of a task's commit after each turn of the agent, in a sandbox with no network. A reviewer is told the result." }, input, save),
    h("div", { class: "row check-row check-more" }, prepare, carry),
    p.check_command ? baseCheckRow(p) : "");
}
// The check on the project's base branch: run when a task starts from a commit not checked yet, when the check
// changes, and by hand. A base that fails already is seen before a task is blamed for it.
function baseCheckRow(p) {
  const c = p.base_check;
  const run = h("button", { class: "check-base small", type: "button", onclick: async () => {
    if (await act(() => api("POST", `/api/projects/${p.id}/check-base`), `Checking ${p.base_branch} now.`)) await loadState();
  } }, `Check ${p.base_branch}`);
  const said = !c ? h("span", { class: "dim small" }, `${p.base_branch} not checked yet`)
    : h("span", { class: "small base-said", title: c.why || c.command }, Object.assign(checkPill(c), { textContent: `${p.base_branch}: ${(CHECK_WORDS[c.state] ?? [c.state])[0]}` }),
      h("span", { class: "dim" }, ` at ${short(c.head).slice(0, 7)}${c.current ? "" : " (not its tip now)"}${c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`}`));
  return h("div", { class: "row base-row" }, said, c?.state === "running" ? "" : run);
}
// What the check on the commit a task started from says about the task's own result, in a few words.
function baseWords(c, b) {
  if (!c || c.state === "passed" || c.state === "running" || !b || b.state === "running" || b.command !== c.command) return "";
  return b.state === "passed" ? `It passed on ${short(b.head).slice(0, 7)}, where the task started.`
    : `It did not pass on ${short(b.head).slice(0, 7)} either, where the task started: the failure may not be this task's.`;
}
const CHECK_WORDS = { running: ["check running", "info"], passed: ["check passed", "ok"], failed: ["check failed", "bad"], error: ["check could not run", "warn"] };
function checkPill(c) {
  if (!c) return null;
  const [text, cls] = CHECK_WORDS[c.state] ?? [`check: ${c.state}`, ""];
  return h("span", { class: `pill ${c.current || c.state === "running" ? cls : ""}`, title: c.current ? "on the commit the task is at" : "on an earlier commit" }, c.current || c.state === "running" ? text : `${text} (earlier commit)`);
}

// The task form's choice on file edits, as the person's rules leave it: theirs to make only when the rule is "ask".
// The rule on edits for a task of this project: its own, when it has one, else the one every project has.
function editsRuleOf(projectId) {
  const st = S.state;
  return st?.projects.find((p) => String(p.id) === String(projectId))?.agent?.rules?.edits ?? st?.agent.rules?.edits ?? "ask";
}
// The models a new task can name: those the project's agent reported last, or Claude Code's usual ones before it has.
function modelOptionsFor(projectId) {
  const agent = S.state?.projects.find((p) => String(p.id) === String(projectId))?.agent ?? S.state?.agent ?? {};
  const models = modelsOf(S.state?.agent_reports?.[agent.id]);
  if (models.length) return [MODEL_OPTIONS[0], ...models.map((m) => [m.value, m.name ?? m.value, m.description ?? ""])];
  return agent.kind && agent.kind !== "Claude Code" ? [MODEL_OPTIONS[0]] : MODEL_OPTIONS;
}
function modelChoice(projectId) {
  const sel = $("#task-model");
  const options = modelOptionsFor(projectId);
  const key = options.map((o) => o[0]).join(",");
  if (sel.dataset.key === key) return;
  sel.dataset.key = key;
  fillPicker(sel, options, sel.value);
}
function editsChoice(rule) {
  const sel = $("#task-mode");
  if (sel.dataset.rule === rule) return;
  sel.dataset.rule = rule;
  fillPicker(sel, editsOptions(rule), editsOptions(rule)[0][0]);
  sel.disabled = rule !== "ask";
}

let stateTimer;
function reloadSoon() { clearTimeout(stateTimer); stateTimer = setTimeout(() => loadState().catch(() => {}), 120); }

// Adding a project is two steps: the folder is checked first and the checks are shown (what a task's copy will hold,
// and what will go wrong in it), then the person adds it. A check that fails keeps the Add button off.
const LEVEL_WORDS = { ok: ["ok", "ok"], warn: ["look at this", "warn"], fail: ["cannot be added", "bad"] };
async function checkProject() {
  const path = $("#project-path").value.trim();
  if (!path) return toast("Give a folder's path, or pick one above.", true);
  try { S.checked = await api("POST", "/api/projects/check", { path }); }
  catch (e) { return toast(e.message, true); }
  renderProjectCheck();
  $("#project-check").hidden = false;
  $("#pc-add").disabled ? $("#pc-back").focus() : $("#pc-add").focus();
}
function checksTable(v) {
  return h("table", { class: "pc-checks" }, h("tbody", {}, ...v.checks.map((c) => {
    const [word, cls] = LEVEL_WORDS[c.level] ?? [c.level, ""];
    return h("tr", { "data-check": c.name },
      h("th", { scope: "row" }, c.name),
      h("td", {}, c.said, c.fix.length ? h("pre", { class: "pc-fix" }, c.fix.join("\n")) : null),
      h("td", { class: "pc-level" }, h("span", { class: `pill ${cls}` }, word)));
  })));
}
function renderProjectCheck() {
  const v = S.checked;
  $("#pc-title").textContent = v.already ? `${v.name} is already a project` : `Add ${v.name} as a project?`;
  $("#pc-path").textContent = v.path;
  $("#pc-body").replaceChildren(checksTable(v));
  $("#pc-add").disabled = !v.ok || v.already;
  $("#pc-add").textContent = v.track ? "Start tracking and add" : "Add project";
}
async function addProject() {
  const path = S.checked?.path;
  if (!path) return;
  const track = !!S.checked.track;
  const p = await act(() => api("POST", "/api/projects", { path, start_tracking: track }), track ? "Tracking started, and the project added." : "Project added.");
  if (p) { $("#project-path").value = ""; $("#project-check").hidden = true; $("#project-dialog").hidden = true; S.checked = null; }
}

// ------------------------------------------------------------------ finding the folder of a project

// Four ways to a project's folder besides typing its path: the git repositories Workroom finds on this machine,
// clicking through folders, cloning a repository from its address, and a new empty folder. Each ends with a folder
// path handed to `onPick`, which runs the same first-project checks a typed path gets; nothing is a project before
// its Add button. Used by the Add a project dialog and by the setup step.
function lastWorked(ts) {
  if (!ts) return "";
  const s = Date.now() / 1000 - ts;
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400 * 2) return `${Math.round(s / 3600)} h ago`;
  if (s < 86400 * 60) return `${Math.round(s / 86400)} days ago`;
  return new Date(ts * 1000).toLocaleDateString();
}
// The first tab's label is shortened to "Found" on a phone.
const PICK_TABS = [["found", () => ["Found", h("span", { class: "wide-only" }, " on this machine")]], ["browse", () => "Browse"], ["clone", () => "Clone"], ["new", () => "New folder"]];
function makePicker(root, onPick) {
  const P = { tab: "found", scan: null, dir: null, home: null, hidden: false, filter: "" };
  const field = (label, input, note) => h("label", { class: "field" }, label, input, note ? h("span", { class: "dim small" }, note) : null);
  const tabs = h("div", { class: "tabs picker-tabs", role: "tablist" }, ...PICK_TABS.map(([k, label]) =>
    h("button", { type: "button", role: "tab", "data-pick": k, onclick: () => show(k) }, label())));
  const pane = h("div", { class: "picker-pane" });
  root.replaceChildren(tabs, pane);

  function show(k, again = false) {
    P.tab = k;
    for (const b of tabs.children) { b.classList.toggle("on", b.dataset.pick === k); b.setAttribute("aria-selected", String(b.dataset.pick === k)); }
    if (k === "found") return found(again);
    ({ browse: browse, clone: clone, new: fresh })[k]();
  }
  function item(main, sub, pills, onclick, disabled, title) {
    return h("button", { class: "ap-item", type: "button", disabled, onclick, title },
      h("span", { class: "ap-main" }, h("b", {}, main), sub ? h("span", { class: "mono dim ap-sub" }, sub) : null),
      h("span", { class: "ap-pills" }, ...pills));
  }

  // The git repositories under the home folder (or a folder the person names), newest activity first.
  async function found(again = false) {
    const look = h("input", { type: "text", class: "mono grow", "data-role": "look", value: P.scan?.root ?? "", placeholder: "your home folder", "aria-label": "Look in", spellcheck: "false", autocomplete: "off" });
    const filter = h("input", { type: "search", class: "grow", "data-role": "filter", value: P.filter, placeholder: "Filter by name or path", "aria-label": "Filter", autocomplete: "off" });
    const list = h("div", { class: "ap-list", id: `${root.id}-found` });
    const status = h("div", { class: "dim small ap-status" });
    const rescan = h("button", { type: "button", "data-role": "scan", onclick: () => run(look.value.trim()) }, "Scan");
    look.addEventListener("keydown", (e) => { if (e.key === "Enter") run(look.value.trim()); });
    pane.replaceChildren(h("div", { class: "row" }, filter, h("span", { class: "dim small" }, "in"), look, rescan), status, list);
    const draw = () => {
      const q = filter.value.trim().toLowerCase(); P.filter = filter.value;
      const all = P.scan?.found ?? [];
      const rows = all.filter((f) => !q || `${f.name} ${f.path} ${f.origin ?? ""}`.toLowerCase().includes(q));
      list.replaceChildren(...(rows.length ? rows.map((f) => item(f.name, f.path,
        [f.branch ? h("span", { class: "pill" }, icon("branch"), f.branch) : h("span", { class: "pill warn" }, "no branch"),
         f.project ? h("span", { class: "pill ok" }, "added") : null, h("span", { class: "dim small" }, lastWorked(f.last))],
        () => onPick(f.path), f.project, f.origin ? `origin: ${f.origin}` : null)) : [h("div", { class: "empty-note" }, all.length ? "Nothing matches the filter." : "No git repositories here. Browse to a folder, clone one, or start a new folder.")]));
    };
    filter.addEventListener("input", draw);
    async function run(rootPath) {
      status.textContent = "Looking for git repositories…"; rescan.disabled = true;
      try { P.scan = await api("POST", "/api/projects/scan", { root: rootPath || undefined }); }
      catch (e) { status.textContent = ""; rescan.disabled = false; return toast(e.message, true); }
      rescan.disabled = false; look.value = P.scan.root;
      const n = P.scan.found.length;
      status.textContent = `${n} git ${n === 1 ? "repository" : "repositories"} in ${P.scan.root}, up to ${P.scan.depth} folders down (${seconds(P.scan.ms)}).` +
        (P.scan.cut ? " It stopped early: look in a smaller folder to see more." : "") + " Hidden folders and tool folders such as node_modules are skipped.";
      draw();
    }
    if (!P.scan || again) await run(look.value.trim()); else { status.textContent = `${P.scan.found.length} found in ${P.scan.root}.`; draw(); }
  }

  // Click through the folders, from the home folder.
  async function browse(path) {
    let v;
    try { v = await api("POST", "/api/folders", { path: path ?? P.dir ?? undefined, hidden: P.hidden }); }
    catch (e) { return toast(e.message, true); }
    P.dir = v.path; P.home = v.home ?? P.home;
    const where = h("input", { type: "text", class: "mono grow", "data-role": "where", value: v.path, "aria-label": "Folder", spellcheck: "false", autocomplete: "off" });
    where.addEventListener("keydown", (e) => { if (e.key === "Enter") browse(where.value.trim()); });
    const hidden = h("input", { type: "checkbox" });
    hidden.checked = P.hidden;
    hidden.addEventListener("change", () => { P.hidden = hidden.checked; browse(v.path); });
    const rows = v.entries.map((e) => item(e.name, null,
      [e.git ? h("span", { class: "pill info" }, "git") : null, e.project ? h("span", { class: "pill ok" }, "added") : null],
      () => browse(e.path)));
    const name = v.path.split("/").filter(Boolean).pop() ?? "/";
    pane.replaceChildren(
      h("div", { class: "row" },
        h("button", { type: "button", disabled: !v.parent, title: "The folder above", onclick: () => browse(v.parent) }, "Up"),
        h("button", { type: "button", disabled: !v.home || v.home === v.path, onclick: () => browse(v.home) }, "Home"), where),
      h("div", { class: "ap-list", id: `${root.id}-folders` }, ...(rows.length ? rows : [h("div", { class: "empty-note" }, "No folders in here.")])),
      h("div", { class: "row ap-foot" },
        h("label", { class: "dim small" }, hidden, `Show hidden folders${v.hidden ? ` (${v.hidden})` : ""}`),
        v.cut ? h("span", { class: "dim small" }, "Only the first 2000 folders are shown.") : null,
        h("button", { class: "primary quiet", type: "button", "data-role": "use", disabled: v.project, onclick: () => onPick(v.path) },
          v.project ? `${name} is a project` : `Use ${name}${v.git ? "" : " (not tracked with git yet)"}`)));
  }

  // Clone a repository from its address into a new folder.
  function clone() {
    const url = h("input", { type: "text", class: "mono", "data-role": "url", placeholder: "https://example.com/you/repo.git  or  git@example.com:you/repo.git", spellcheck: "false", autocomplete: "off" });
    const into = h("input", { type: "text", class: "mono", "data-role": "into", value: P.home ?? "", placeholder: "your home folder", spellcheck: "false", autocomplete: "off" });
    const name = h("input", { type: "text", class: "mono", "data-role": "name", placeholder: "from the address", spellcheck: "false", autocomplete: "off" });
    const go = h("button", { class: "primary", type: "button", "data-role": "clone" }, "Clone");
    url.addEventListener("input", () => { name.placeholder = (url.value.trim().replace(/\/+$/, "").split(/[/:]/).pop() ?? "").replace(/\.git$/, "") || "from the address"; });
    go.addEventListener("click", async () => {
      if (!url.value.trim()) return toast("Give the repository's address.", true);
      go.disabled = true; go.textContent = "Cloning…";
      const r = await act(() => api("POST", "/api/projects/clone", { url: url.value.trim(), into: into.value.trim() || undefined, name: name.value.trim() || undefined }), null);
      go.disabled = false; go.textContent = "Clone";
      if (r) { toast(`Cloned into ${r.path}.`); onPick(r.path); }
    });
    pane.replaceChildren(h("div", { class: "stack" },
      field("Repository address", url),
      h("div", { class: "row ap-two" }, field("Clone into", into), field("Folder name", name)),
      h("div", { class: "row" }, go, h("span", { class: "dim small grow" }, "Uses this machine's own git sign-in: SSH keys or a credential helper. Workroom runs nothing from the repository (no hooks, no submodules), and checks the clone before it becomes a project."))));
  }

  // A new empty folder, tracked with git from the start.
  function fresh() {
    const name = h("input", { type: "text", "data-role": "name", placeholder: "e.g. field-notes", spellcheck: "false", autocomplete: "off" });
    const parent = h("input", { type: "text", class: "mono", "data-role": "parent", value: P.home ?? "", placeholder: "your home folder", spellcheck: "false", autocomplete: "off" });
    const go = h("button", { class: "primary", type: "button", "data-role": "create" }, "Create folder");
    go.addEventListener("click", async () => {
      if (!name.value.trim()) return toast("Give the new folder a name.", true);
      const r = await act(() => api("POST", "/api/projects/new-folder", { parent: parent.value.trim() || undefined, name: name.value.trim() }), null);
      if (r) { toast(`Made ${r.path}.`); onPick(r.path); }
    });
    name.addEventListener("keydown", (e) => { if (e.key === "Enter") go.click(); });
    pane.replaceChildren(h("div", { class: "stack" },
      h("div", { class: "row ap-two" }, field("Name", name), field("In", parent)),
      h("div", { class: "row" }, go, h("span", { class: "dim small grow" }, "For work that has no folder yet: writing, research, a design, a new program. It starts empty, with git keeping each task's changes apart."))));
  }

  // The home folder is known from the first listing; the other tabs start there.
  api("POST", "/api/folders", {}).then((v) => { P.home = v.home ?? v.path; }).catch(() => {});
  // Opened again, it starts from what was found, looked for afresh: a project added meanwhile is marked.
  return { show, again: () => { P.filter = ""; show("found", true); } };
}
let picker = null;
let suPicker = null;
async function createTask() {
  const prompt = $("#task-prompt").value;
  const body = { project_id: Number($("#task-project").value), title: $("#task-title").value.trim() || prompt.trim().split("\n")[0].slice(0, 80), prompt: $("#task-prompt").value, model: $("#task-model").value, mode: $("#task-mode").value };
  const t = await act(() => api("POST", "/api/tasks", body), null);
  if (!t) return;
  $("#task-title").value = ""; $("#task-prompt").value = ""; $("#task-dialog").hidden = true;
  await loadState().catch(() => {});
  go(`task-${t.id}`);
}

// ------------------------------------------------------------------ setup

// The first run on the page, in steps: what Workroom is, the machine's checks, "Before you start", the network an
// agent may reach, a first project and a first task. Each step uses what the rest of the page uses (the same
// endpoints, the same settings file, the same record), so skipping it loses nothing. The page password is not a step
// yet: the page has no password of its own.
const STEPS = [["welcome", "Welcome"], ["checks", "Check this machine"], ["rules", "Your rules"], ["network", "Network allow-list"], ["consent", "Before you start"], ["project", "First project"], ["task", "First task"]];
// Each rule in words, and what each answer means. The words to choose are the settings file's own.
const RULE_WORDS = {
  "rules.edits": ["Changing a file", { allow: "goes ahead, inside the task's copy", ask: "asks you first", deny: "is refused" }],
  "rules.commands": ["Running a command", { allow: "goes ahead, inside the sandbox", ask: "asks you first", deny: "is refused" }],
  "rules.read_commands": ["Running a command that only reads files (ls, cat, grep)", { allow: "goes ahead, inside the sandbox", ask: "follows the rule above" }],
  "rules.other_tools": ["Using any other tool", { allow: "goes ahead", ask: "asks you first", deny: "is refused" }],
  "rules.finish_unreviewed": ["Finishing a change no review approved", { allow: "you may, with a warning", deny: "is refused: a review must approve it first" }],
};
const IDEAS = [
  ["Explain this project", "Read-only: a good first run, with no edits to approve.", "Explain how this project is laid out and how its main parts fit together, with file paths. Do not change any file."],
  ["Find one thing that fails", "Runs the project's own checks, then proposes a fix and asks first.", "Find the command this project uses to check itself, run it, and if something fails, propose the smallest fix."],
  ["Improve the README", "A small change, and an easy first review.", "Read the README and add one short section a new reader is missing. Keep the change small."],
];
const setupDone = () => { try { return localStorage.getItem("workroom.setup") === "done"; } catch { return false; } };
function openSetup(at = 0) { $("#settings").hidden = true; $("#consent").hidden = true; $("#setup").hidden = false; suGo(at); }
function closeSetup() {
  $("#setup").hidden = true;
  try { localStorage.setItem("workroom.setup", "done"); } catch { /* private mode */ }
}
async function suGo(i) {
  S.su = i;
  const [key] = STEPS[i];
  $("#su-steps").replaceChildren(...STEPS.map(([k, words], n) => h("li", { class: n < i ? "done" : n === i ? "on" : "", "data-step": k }, h("span", { class: "n" }, n < i ? "✓" : String(n + 1)), words)));
  for (const sec of $$("#setup section[data-step]")) sec.hidden = sec.dataset.step !== key;
  $("#su-stepno").textContent = `Step ${i + 1} of ${STEPS.length}`;
  $("#su-bar").style.width = `${Math.round(((i + 1) / STEPS.length) * 100)}%`;
  $("#su-back").hidden = i === 0;
  $("#su-next").textContent = i === 0 ? "Start setup" : "Continue";
  await (SU[key] ?? (() => {}))();
  await suFile(key);
}
// The settings file as it reads now, beside every step. The setting a step changes is marked.
async function suFile(key) {
  try { S.settings = await api("GET", "/api/settings"); } catch { return; }
  const v = S.settings;
  $("#su-file-name").textContent = v.file ?? "no settings file";
  const mark = { network: "agent.egress", rules: "rules." }[key];
  const rows = v.settings.filter((r) => r.file_value !== null);
  const marked = (k) => !!mark && (mark.endsWith(".") ? k.startsWith(mark) : k === mark);
  $("#su-file").replaceChildren(...(rows.length ? rows.map((r) => h("div", { class: marked(r.key) ? "mark" : "" }, `${r.key} = ${JSON.stringify(r.file_value)}`)) : [h("div", { class: "dim" }, "# nothing set yet: every setting has its default")]),
    ...(mark && !rows.some((r) => marked(r.key)) ? [h("div", { class: "mark dim" }, `# ${mark.replace(/\.$/, ".*")}: not in the file, the defaults`)] : []));
}
const SU = {
  async checks() {
    $("#su-checks").replaceChildren(h("div", { class: "dim" }, "Checking…"));
    const d = await api("GET", "/api/doctor").catch((e) => ({ error: e.message }));
    if (d.error) return $("#su-checks").replaceChildren(h("div", { class: "banner bad" }, d.error));
    const mark = { ok: ["✓", "ok"], warn: ["!", "warn"], fail: ["✕", "bad"] };
    $("#su-checks").replaceChildren(...d.checks.map((c) => {
      const [sign, cls] = mark[c.level] ?? ["?", ""];
      const fix = c.fix.length ? h("pre", { class: "pc-fix", hidden: true }, c.fix.join("\n")) : null;
      return h("div", { class: "su-check", "data-check": c.name }, h("span", { class: `sign ${cls}` }, sign),
        h("div", { class: "grow" }, h("div", {}, h("b", {}, c.name)), h("div", { class: "dim small" }, c.said), fix),
        fix ? h("button", { type: "button", onclick: () => (fix.hidden = !fix.hidden) }, "How to fix") : null);
    }), h("div", { class: "row spaced" }, h("span", { class: `pill ${d.ok ? "ok" : "bad"}` }, d.ok ? "nothing blocks agents" : "something blocks agents: see the fixes"),
      h("button", { type: "button", onclick: () => SU.checks() }, "Check again")));
  },
  async consent() {
    await loadConsent(false).catch((e) => toast(e.message, true));
    const c = S.consent;
    if (!c) return;
    $("#su-consent-intro").textContent = c.text.intro;
    $("#su-consent-later").hidden = !S.settings?.restart;
    $("#su-consent").replaceChildren(...(c.accepted ? [h("div", { class: "banner ok" }, "You have accepted this. It is in the record.")] : []),
      ...consentNodes(c.text));
    $("#su-agree").closest("label").hidden = c.accepted;
    $("#su-next").textContent = c.accepted ? "Continue" : "I agree, continue";
  },
  async rules() {
    const v = S.settings = await api("GET", "/api/settings");
    const rows = v.settings.filter((r) => r.key.startsWith("rules.") && r.choices);
    $("#su-rules").replaceChildren(...rows.map((r) => {
      const [title, means] = RULE_WORDS[r.key] ?? [r.key, {}];
      const def = defaultOf(r) ?? r.value;
      const select = choiceList({ "aria-label": title }, r.choices.map((c) => [c, `${CHOICE_WORDS[c] ?? c}${c === def ? " (default)" : ""}`, `${title} ${means[c] ?? ""}`]), r.file_value ?? def);
      const said = h("span", { class: "dim small" }, means[select.value] ?? "");
      select.addEventListener("change", async () => {
        said.textContent = means[select.value] ?? "";
        // The default chosen again takes the rule out of the file, as it was.
        const body = select.value === def && r.file_value === null ? null : select.value === def ? { key: r.key, unset: true } : { key: r.key, value: select.value };
        if (!body) return;
        try { S.settings = await api("POST", "/api/settings", body); suFile("rules"); SU.rules(); }
        catch (e) { toast(e.message, true); }
      });
      const by = ["environment", "flag"].includes(r.by) && r.file_value !== null ? h("div", { class: "small warn-text" }, `${r.variable ?? "a flag"} wins over the file here.`) : null;
      return h("div", { class: "su-rule", "data-key": r.key }, h("div", { class: "grow" }, h("b", {}, title), h("div", {}, said), by), select);
    }), v.restart ? h("div", { class: "banner info spaced" }, "Saved. Rules are used from the next start, and \"Before you start\" asks again with them.") : "",
      h("div", { class: "dim small spaced" }, "A question an agent asks you is always yours to answer, and a second agent that reviews a change may only read."));
  },
  async network() {
    const v = S.settings = await api("GET", "/api/settings");
    const r = v.settings.find((x) => x.key === "agent.egress");
    if (!r) return $("#su-network").replaceChildren(h("div", { class: "dim" }, "This setting is not on this version."));
    // Nothing set: the agent kind's own list, which is the one in force.
    const list = (r.file_value ?? r.value ?? (S.state?.agent?.network ?? []).join(",")).split(",").map((x) => x.trim()).filter(Boolean);
    const save = async (next) => {
      try { S.settings = await api("POST", "/api/settings", { key: "agent.egress", value: next.join(",") }); SU.network(); suFile("network"); }
      catch (e) { toast(e.message, true); }
    };
    const input = h("input", { type: "text", id: "su-egress", class: "grow", placeholder: "host:port, for example registry.npmjs.org:443", autocomplete: "off", spellcheck: "false" });
    const add = () => { const x = input.value.trim(); if (!x) return; save([...list, /:\d+$/.test(x) ? x : `${x}:443`]); };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") add(); });
    const now = S.state?.agent?.network ?? [];
    $("#su-network").replaceChildren(
      h("div", { class: "row su-hosts" }, ...(list.length ? list.map((x, i) => h("span", { class: "chip host", "data-host": x }, x,
        h("button", { class: "x", type: "button", title: `Take ${x} off the list`, "aria-label": `Take ${x} off the list`, onclick: () => save(list.filter((_, j) => j !== i)) }, "×"))) : [h("span", { class: "dim" }, "Nothing: agents reach no network at all, not even the model's own service.")])),
      h("div", { class: "row" }, input, h("button", { class: "primary", id: "su-egress-add", type: "button", onclick: add }, "Add")),
      h("div", { class: "dim small" }, `Agents reach now: ${now.length ? now.join(", ") : "nothing"}. ${r.file_value === null ? "The list above is the default; adding to it writes it to the file." : ""}`),
      r.by === "environment" ? h("div", { class: "small warn-text" }, `${r.variable} is set where Workroom runs, and it wins over the file.`) : "",
      r.restart ? h("div", { class: "banner info" }, "Saved. It is used from the next start, and \"Before you start\" asks again if it widens what an agent reaches.") : "");
  },
  async project() {
    const have = S.state?.projects ?? [];
    $("#su-project").replaceChildren(have.length ? h("div", { class: "banner ok" }, `Already added: ${have.map((p) => p.name).join(", ")}. You can add another or continue.`) : "");
    if (!suPicker) { suPicker = makePicker($("#su-picker"), (path) => { $("#su-path").value = path; suCheckProject(); }); suPicker.show("found"); }
    else suPicker.again();
  },
  async task() {
    const st = S.state;
    fillPicker($("#su-task-project"), projectOptions(st?.projects ?? []), st?.projects?.[0]?.id);
    fillPicker($("#su-mode"), editsOptions(st?.agent?.rules?.edits ?? "ask"), editsOptions(st?.agent?.rules?.edits ?? "ask")[0][0]);
    $("#su-mode").disabled = (st?.agent?.rules?.edits ?? "ask") !== "ask";
    $("#su-ideas").replaceChildren(...IDEAS.map(([title, what, prompt]) => h("button", { class: "box su-idea", type: "button", onclick: () => { $("#su-prompt").value = prompt; suTaskLabel(); } }, h("b", {}, title), h("span", { class: "dim small" }, what))));
    suTaskLabel();
  },
};
function suTaskLabel() {
  const has = S.state?.projects?.length;
  $("#su-next").textContent = !has ? "Open the cockpit" : $("#su-prompt").value.trim() ? "Start the task" : "Open the cockpit";
}
async function suCheckProject() {
  const path = $("#su-path").value.trim();
  if (!path) return toast("Give a folder's path, or pick one above.", true);
  let v;
  try { v = await api("POST", "/api/projects/check", { path }); } catch (e) { return toast(e.message, true); }
  const add = h("button", { class: "primary", id: "su-add", type: "button", disabled: !v.ok || v.already, onclick: async () => {
    const p = await act(() => api("POST", "/api/projects", { path: v.path, start_tracking: !!v.track }), v.track ? "Tracking started, and the project added." : "Project added.");
    if (p) { await loadState().catch(() => {}); $("#su-path").value = ""; SU.project(); }
  } }, v.already ? "Already a project" : v.track ? "Start tracking and add" : "Add project");
  $("#su-project").replaceChildren(h("div", { class: "pc-path mono" }, v.path), checksTable(v), h("div", { class: "row spaced" }, add));
  $("#su-project").scrollIntoView({ block: "nearest" });
}
async function suNext() {
  const [key] = STEPS[S.su];
  if (key === "consent" && S.consent && !S.consent.accepted) {
    if (!$("#su-agree").checked) return toast("Tick the box to say you have read it, or skip setup for now.", true);
    const r = await act(() => api("POST", "/api/consent", { hash: S.consent.hash }), "Accepted. It is in the record.");
    if (!r) return SU.consent();
    S.consent = r; $("#consent-banner").hidden = true; checkRecord();
  }
  if (key === "task") {
    const prompt = $("#su-prompt").value.trim();
    closeSetup();
    if (!prompt || !S.state?.projects?.length) return go("cockpit");
    const t = await act(() => api("POST", "/api/tasks", { project_id: Number($("#su-task-project").value), title: prompt.split("\n")[0].slice(0, 80), prompt, model: $("#su-model").value, mode: $("#su-mode").value }), "Task created. Start it from the panel on the right.");
    if (t) { await loadState().catch(() => {}); go(`task-${t.id}`); }
    return;
  }
  suGo(S.su + 1);
}
$("#su-next").addEventListener("click", suNext);
$("#su-back").addEventListener("click", () => suGo(Math.max(0, S.su - 1)));
$("#su-check").addEventListener("click", suCheckProject);
$("#su-path").addEventListener("keydown", (e) => { if (e.key === "Enter") suCheckProject(); });
$("#su-prompt").addEventListener("input", suTaskLabel);
$("#setup-skip").addEventListener("click", () => { closeSetup(); if (S.consent && !S.consent.accepted) showConsent(); });
$("#setup-open").addEventListener("click", () => openSetup());
$("#empty-setup").addEventListener("click", () => openSetup());

// ------------------------------------------------------------------ views and the Cockpit

// One view at a time beside the left column. The address says which (#cockpit, #needs, #task-7), so a reload or the
// browser's back button lands where the person was.
const VIEWS = ["cockpit", "needs", "tasks", "decisions", "record", "sandbox", "task"];
function showView(name) {
  S.viewName = name;
  for (const v of VIEWS) $(`#view-${v}`, document)?.toggleAttribute("hidden", v !== name);
  $("#task").hidden = name !== "task";
  $("#main").classList.toggle("full", name === "task");
  for (const b of $$(".nav-item[data-view], #tabbar [data-view]")) b.classList.toggle("on", b.dataset.view === name);
  $("#tab-more").classList.toggle("on", ["decisions", "record", "sandbox"].includes(name));
  $("#more").hidden = true; infoSheet(false);
  if (name !== "task") { S.open = null; for (const b of $$(".tnav.open")) b.classList.remove("open"); }
  if (name === "record") renderRecordView();
  if (name === "sandbox") renderSandboxView();
  if (name === "decisions") renderDecisionsView();
  if (name === "tasks") renderTaskTable();
  if (name === "cockpit" || name === "needs") renderCockpit();
}
function go(where) { if (location.hash !== `#${where}`) location.hash = where; else route(); }
function route() {
  const m = /^#task-(\d+)$/.exec(location.hash);
  if (m) { const id = Number(m[1]); if (id !== S.open || S.viewName !== "task") openTask(id); return; }
  const name = location.hash.slice(1);
  const home = matchMedia("(max-width: 640px)").matches ? "needs" : "cockpit";
  showView(VIEWS.includes(name) && name !== "task" ? name : home);
}

const ago = (ts) => {
  const s = Math.max(0, Math.floor(Date.now() / 1000) - (ts || 0));
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : s < 86400 ? `${Math.floor(s / 3600)}h` : `${Math.floor(s / 86400)}d`;
};
const startOfToday = () => { const d = new Date(); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; };
// The last thing an agent did, in one line.
function activityWords(a) {
  if (!a) return "";
  const d = a.data ?? {};
  if (a.kind === "tool") return stepWords(d.name, d.input, d.kind).done;
  if (a.kind === "ask") return d.question ? `asks you: ${d.input?.questions?.[0]?.question ?? ""}` : `asks: ${stepWords(d.tool, d.input, d.tool?.startsWith("acp:") ? d.tool : null).done}`;
  return String(d.text ?? "").split("\n")[0];
}

// What each waiting task asks, loaded once per set of open requests: the Cockpit shows the command or the question
// itself, so it can be answered without opening the task.
S.asks = {};
async function loadAsks(tasks) {
  const want = tasks.filter((t) => t.pending > 0);
  const stale = want.filter((t) => S.asks[t.id]?.n !== t.pending);
  if (!stale.length) return false;
  await Promise.all(stale.map(async (t) => {
    const v = await api("GET", `/api/tasks/${t.id}`).catch(() => null);
    if (v) S.asks[t.id] = { n: t.pending, perms: v.permissions };
  }));
  return true;
}
function askWhat(p) {
  const i = p.input ?? {};
  if (p.tool === "AskUserQuestion") return ["has a question", h("div", { class: "what" }, `“${i.questions?.[0]?.question ?? "a question"}”`)];
  if (p.tool === "Bash") return ["asks to run", h("pre", {}, `$ ${local(i.command ?? "")}`)];
  if (i.file_path) return [`asks to ${p.tool === "Read" ? "read" : "edit"}`, h("pre", {}, local(i.file_path))];
  return [`asks to use ${p.tool}`, h("pre", {}, JSON.stringify(i).slice(0, 300))];
}
// Why a turn failed, in one line: the first part of what Workroom wrote, which names the cause.
function failWords(turn) {
  const why = String(turn?.outcome ?? "").split("; ")[0];
  return why ? `The agent's last turn failed: ${why}.` : "The agent's last turn failed.";
}
// A failed turn is tried again by sending its prompt once more: the agent resumes its conversation and the work so far.
async function retryTurn(id) {
  const v = S.view?.task.id === id ? S.view : await api("GET", `/api/tasks/${id}`).catch((e) => (toast(e.message, true), null));
  if (!v) return;
  const roles = Object.fromEntries(v.sessions.map((s) => [s.id, s.role]));
  const last = [...(v.turns ?? [])].reverse().find((t) => roles[t.session_id] === "author");
  if (!last) return toast("There is no turn to try again. Send a follow-up instead.", true);
  return act(() => api("POST", `/api/tasks/${id}/prompt`, { text: last.prompt }), "The turn is tried again.");
}
// One card for one task that waits on the person, with the buttons that answer it.
function needCard(t) {
  const stage = stageOf(t);
  const head = (tag, cls = "warn") => h("div", { class: "top" }, h("span", {}, `T${t.id}`), h("span", {}, projectName(t.project_id)), h("span", { class: `pill ${cls} tag` }, tag), h("span", { class: "age" }, ago(t.state_ts)));
  const open = (label = "Open", tab) => h("button", { type: "button", onclick: () => { go(`task-${t.id}`); if (tab) setTimeout(() => showTab(tab), 150); } }, label);
  if (stage === "asks") {
    const p = S.asks[t.id]?.perms?.[0];
    if (!p) return h("div", { class: "need", "data-task": t.id }, head("asks you"), h("h3", {}, t.title), h("div", { class: "row" }, open("Answer")));
    const [tag, what] = askWhat(p);
    const more = t.pending > 1 ? h("div", { class: "dim small" }, `and ${t.pending - 1} more`) : null;
    if (p.tool === "AskUserQuestion") return h("div", { class: "need", "data-task": t.id, "data-perm": p.id }, head(tag), h("h3", {}, t.title), what, more, h("div", { class: "row" }, open("Answer")));
    return h("div", { class: "need", "data-task": t.id, "data-perm": p.id }, head(tag), h("h3", {}, t.title), what, more,
      h("div", { class: "row" },
        h("button", { class: "primary need-allow", type: "button", onclick: () => answer(p.id, { decision: "allow" }) }, "Allow"),
        COMMAND_TOOLS.includes(p.tool) && !p.prefix ? null
          : h("button", { class: "need-always", type: "button", title: p.prefix ? `Allow commands that start with "${p.prefix}" for the rest of this task` : `Allow ${p.tool} for the rest of this task`,
            onclick: () => answer(p.id, { decision: "allow_always", ...(p.prefix ? { prefix: p.prefix } : {}) }) }, p.prefix ? `Always "${p.prefix}" in T${t.id}` : `Always in T${t.id}`),
        open("Deny…")));
  }
  if (stage === "failed") {
    return h("div", { class: "need changes", "data-task": t.id }, head("turn failed", "bad"), h("h3", {}, t.title),
      h("div", { class: "what" }, failWords(t.last_turn)),
      h("div", { class: "row" },
        h("button", { class: "primary need-retry", type: "button", onclick: () => retryTurn(t.id) }, "Retry the turn"),
        open("Open")));
  }
  if (stage === "reviewed") {
    const approve = t.review === "approve";
    return h("div", { class: `need ${approve ? "ready" : "changes"}`, "data-task": t.id },
      head(approve ? "ready to finish" : "changes asked", approve ? "ok" : "bad"), h("h3", {}, t.title),
      h("div", { class: "what" }, approve ? `The reviewer approves commit ${short(t.head_sha).slice(0, 7)}.` : "The reviewer asks for changes."),
      h("div", { class: "row" }, approve ? open("Review & finish", "changes") : open("Read the review", "changes"), approve ? open("Send back", "changes") : null));
  }
  return h("div", { class: "need", "data-task": t.id }, head(t.review && !t.review_current ? "changed since review" : "your turn"), h("h3", {}, t.title),
    h("div", { class: "what" }, activityWords(t.activity) || "The agent's turn ended."),
    h("div", { class: "row" },
      h("button", { class: "primary", type: "button", onclick: () => act(() => api("POST", `/api/tasks/${t.id}/review`, {}), "A second agent is reviewing the change.") }, t.review ? "Ask for review again" : "Ask for review"),
      open("Open")));
}
const BOARD = [["new", "Not started", ""], ["needs", "Needs you", "warn"], ["running", "Running", "info"], ["reviewed", "Reviewed", "ok"], ["finished", "Finished today", "dim"]];
async function renderCockpit() {
  const st = S.state;
  if (!st) return;
  const tasks = st.tasks;
  const needs = tasks.filter((t) => ["asks", "failed", "yours", "reviewed"].includes(stageOf(t)));
  // Questions first, oldest wait first; then what is ready to finish; then the rest.
  const order = { asks: 0, failed: 1, reviewed: 2, yours: 3 };
  needs.sort((a, b) => order[stageOf(a)] - order[stageOf(b)] || (a.state_ts ?? 0) - (b.state_ts ?? 0));
  const running = tasks.filter((t) => stageOf(t) === "running");
  const projects = new Set(tasks.map((t) => t.project_id)).size;
  $("#cockpit-sum").textContent = `${tasks.length} task${tasks.length === 1 ? "" : "s"} across ${projects} project${projects === 1 ? "" : "s"} · ${running.length} running · ${needs.length} need${needs.length === 1 ? "s" : ""} you`;
  $("#empty").hidden = st.projects.length > 0;
  $("#cockpit-overview").hidden = $("#board-section").hidden = st.projects.length === 0;
  $("#no-tasks").hidden = !st.projects.length || tasks.length > 0;
  if (await loadAsks(needs)) return renderCockpit();
  $("#needs-n").textContent = String(needs.length);
  const cards = needs.map(needCard);
  $("#needs-cards").replaceChildren(...(cards.length ? cards : [h("div", { class: "empty-note" }, "Nothing waits on you.")]));
  $("#needs-list").replaceChildren(...(needs.length ? needs.map(needCard) : [h("div", { class: "empty-note" }, "Nothing waits on you.")]));
  $("#running-n").textContent = $("#needs-running-n").textContent = String(running.length);
  $("#needs-running").replaceChildren(...(running.length ? running.map((t) => h("button", { class: "mini", type: "button", "data-task": t.id, onclick: () => go(`task-${t.id}`) },
    h("span", { class: "dot info" }), h("span", { class: "t" }, `T${t.id} ${t.title}`), h("span", { class: "dim" }, ago(t.state_ts)))) : [h("div", { class: "empty-note" }, "No agent is working.")]));
  $("#running").replaceChildren(...(running.length ? running.map((t) => h("div", { class: "run", "data-task": t.id, onclick: () => go(`task-${t.id}`) },
    h("span", { class: "k" }, `T${t.id}`),
    h("div", {}, h("div", { class: "t" }, t.title), h("div", { class: "sub" }, [projectName(t.project_id), t.model, t.state === "reviewing" ? "reviewer" : ""].filter(Boolean).join(" · "))),
    h("div", { class: "act" }, activityWords(t.activity) || "starting…"),
    h("div", { class: "el" }, ago(t.state_ts)))) : [h("div", { class: "empty-note" }, "No agent is working.")]));
  const today = startOfToday();
  const col = { new: [], needs: needs, running, reviewed: [], finished: tasks.filter((t) => t.state === "merged" && (t.state_ts ?? 0) >= today) };
  col.new = tasks.filter((t) => stageOf(t) === "new");
  col.needs = needs.filter((t) => stageOf(t) !== "reviewed");
  col.reviewed = needs.filter((t) => stageOf(t) === "reviewed");
  $("#board").replaceChildren(...BOARD.map(([key, title, cls]) => h("div", { class: "col", "data-col": key },
    h("h5", { class: `sec ${cls}` }, `${title} · ${col[key].length}`),
    col[key].length ? col[key].map((t) => h("div", { class: "bcard", "data-task": t.id, "data-stage": stageOf(t), title: stageOf(t) === "failed" ? failWords(t.last_turn) : null, onclick: () => go(`task-${t.id}`) },
      h("span", { class: "k" }, `T${t.id} · ${projectName(t.project_id)}${stageOf(t) === "failed" ? " · turn failed" : ""}`), t.title))
      : h("div", { class: "col-empty" }, "Nothing here"))));
  happenedSoon();
}

// The last few entries of the record, in words. Read at most once every few seconds.
const ACTION_WORDS = {
  "task.create": (d) => `new task: ${d.title ?? ""}`, "task.start": () => "started", "task.merge": (d) => `finished into ${d.into ?? "the base"}`,
  "task.discard": () => "discarded", "task.sendback": () => "sent back to the author", "task.update": () => "updated from the base",
  "permission.ask": (d) => (d.tool === "AskUserQuestion" ? `asks: ${d.what ?? "a question"}` : `asks to use ${d.tool ?? "a tool"}${d.what ? `: ${d.what}` : ""}`),
  "permission.answer": (d) => (d.tool === "AskUserQuestion" ? (d.decision === "deny" ? "declined a question" : "answered a question") : `${d.decision === "deny" ? "denied" : d.decision === "allow_always" ? "always allowed" : "allowed"} ${d.prefix ? `commands that start with "${d.prefix}"` : d.tool ?? ""}${d.scope === "project" ? " in this project" : ""}`),
  decision: (d) => `decided (${d.area}): ${d.choice}${(d.options ?? []).length > 1 ? ` over ${d.options.filter((o) => o !== d.choice).join(", ")}` : ""}${d.reversible === false ? ", which may not be undone easily" : ""}${d.reverses ? `, reversing entry ${d.reverses}` : ""}`,
  "project.decision_level": (d) => `set how much agents decide alone in ${d.area} (project ${d.project}) from ${AUTONOMY_WORDS[d.from] ?? d.from} to ${AUTONOMY_WORDS[d.to] ?? d.to}${d.because ? `: ${d.because}` : ""}`,
  "project.decision_proposal_put_off": (d) => `put off the proposal for ${d.area} (project ${d.project}) for 4 weeks`,
  "project.decision_areas": (d) => (d.areas ? `set the decision areas of project ${d.project} to ${d.areas}` : `cleared the decision areas of project ${d.project}`),
  "project.rule_removed": (d) => `took back "always allow" ${d.prefix ? `on commands that start with "${d.prefix}"` : `on ${d.tool}`} in project ${d.project}`,
  "permission.rule": (d) => `${d.decision === "deny" ? "refused" : "allowed"} by a rule: ${d.what ?? d.tool ?? ""}`,
  "review.start": () => "review started", "review.verdict": (d) => `review finished · ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "no verdict"}`,
  "prompt.steer": (d) => `sent while it worked: ${String(d.text ?? "").split("\n")[0]}`,
  "prompt.send": (d) => (d.role === "reviewer" ? "asked the reviewer" : `prompt: ${String(d.text ?? "").split("\n")[0]}`), "turn.end": (d) => `turn ended${d.state === "failed" ? " with an error" : ""}`,
  "work.commit": (d) => `committed ${short(d.commit).slice(0, 7)}`, "consent.accept": () => "accepted Before you start", "project.add": (d) => `added a project ${d.name ?? ""}`,
  "settings.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)}`, "settings.unset": (d) => `set ${settingNoun(d.key)} back to the default`,
  "settings.project.set": (d) => `set ${settingNoun(d.key)} to ${settingValue(d.key, d.value)} in ${folderName(d.project)}`,
  "settings.project.unset": (d) => `set ${settingNoun(d.key)} in ${folderName(d.project)} back to every project's`,
  "workroom.restart": () => "restarted Workroom", "project.check_command": (d) => (d.command ? `set the check command to ${d.command}` : "took the check command away"),
  "project.check_prepare": (d) => (d.prepare ? `set the check's prepare step to ${d.prepare}` : "took the check's prepare step away"),
  "check.base": (d) => `checked ${d.branch} at ${short(d.head ?? "").slice(0, 7)}: ${(CHECK_WORDS[d.state] ?? [d.state])[0].replace(/^check /, "")}`,
  "project.check_carry": (d) => (d.carry ? `let the check carry in ${d.carry.split(",").join(", ")}` : "let the check carry nothing in"),
  "project.clone": (d) => `cloned ${d.url ?? "a repository"}`, "project.new_folder": (d) => `made a new folder ${folderName(d.path ?? d.folder)}`, "project.track": () => "started tracking a folder with git",
  "page.password_chosen": () => "chose the page password", "page.sign_in": () => "signed in to the page", "page.sign_out": () => "signed out of the page", "workroom.start": () => "Workroom started", "session.sandbox": () => "sandbox up", "session.stop": () => "stopped", "work.problem": (d) => `problem: ${d.what ?? ""}`,
  "work.takeback": (d) => `brought back ${d.written ?? 0} file${d.written === 1 ? "" : "s"}${d.removed ? `, ${d.removed} removed` : ""}`,
  "work.left_out": (d) => `left out of the commit as build output: ${(d.build_output ?? []).join(", ")}`,
  "check.run": (d) => `check ${d.state === "passed" ? "passed" : d.state === "failed" ? "failed" : "could not run"} on ${short(d.head).slice(0, 7)}`,
  "consent.withdraw": () => "took back Before you start", "workroom.recover": () => "picked up after a restart",
  "wall.unsure": () => "the wall may be weaker: the account's own settings outrank it", "task.start_failed": (d) => `the start failed: ${d.why ?? ""}`,
  "session.settings_removed": (d) => `removed a settings file the agent wrote: ${d.file ?? ""}`,
  "agent.sign_in_out": () => "took the agent's sign-in out of the sandbox before the prompt", "agent.sign_in_left": () => "could not take the agent's sign-in out of the sandbox",
  "agent.reply_error": (d) => `the agent's reply was an error: ${d.text ?? ""}`, "agent.no_reply": () => "the agent ended its turn without a reply",
};
// A setting as a person names it in a sentence ("set commands to Deny"), and its value in the page's words.
const SETTING_NOUNS = { "rules.edits": "file edits", "rules.commands": "commands", "rules.other_tools": "other tools", "rules.finish_unreviewed": "finishing without a review", "agent.egress": "the network list", "agent.tools": "the tool folders", "agent.extra_ro": "the read-only folders" };
const settingNoun = (key) => SETTING_NOUNS[key] ?? (SETTING_WORDS[key]?.[1] ?? key ?? "a setting").toLowerCase();
function settingValue(key, value) {
  if (value === null || value === undefined) return "the default";
  if (CHOICE_WORDS[value]) return CHOICE_WORDS[value];
  if (key === "agent.egress") return value ? value.split(",").map((x) => x.trim().replace(/:443$/, "")).join(", ") : "nothing";
  const shown = choiceLabel(key, value)[0];
  return shown.length > 60 ? `${shown.slice(0, 60)}…` : shown;
}
const folderName = (dir) => String(dir ?? "").split("/").filter(Boolean).pop() ?? "a project";
// An action this page has no words for yet is still read as words, not as a key.
const actionWords = (e) => (ACTION_WORDS[e.action] ?? (() => e.action.replace(/[._]/g, " ")))(e.detail ?? {});
let happenedTimer = null, happenedAt = 0;
function happenedSoon() {
  if (happenedTimer) return;
  happenedTimer = setTimeout(async () => {
    happenedTimer = null; happenedAt = Date.now();
    const rec = await api("GET", "/api/record?limit=8").catch(() => null);
    if (!rec) return;
    $("#happened").replaceChildren(...(rec.entries.length ? [...rec.entries].reverse().flatMap((e) => {
      const task = /^task\/(\d+)$/.exec(e.subject ?? "")?.[1];
      const you = e.actor === "person";
      const who = you ? "you" : task ? `T${task}` : whoWords(e);
      const words = local(actionWords(e));
      return [h("span", { class: "ts" }, when(e.ts)), h("span", { class: `who ${you ? "you" : task ? "task" : ""} ${/problem|refus|deny/.test(e.action) ? "bad" : ""}` }, who),
        h("span", { class: "what", title: words }, you && task ? `${words} · T${task}` : words)];
    }) : [h("span", { class: "empty-note" }, "Nothing yet.")]));
  }, Math.max(300, 3000 - (Date.now() - happenedAt)));
}

// A view with nothing in it says so in one line, with the one thing to do next.
function emptyState(text, label, run) {
  return h("div", { class: "empty-state" }, h("span", {}, text), label ? h("button", { class: "primary", type: "button", onclick: run }, label) : null);
}
function renderTaskTable() {
  const st = S.state;
  if (!st) return;
  if (!st.tasks.length) $("#task-table").replaceChildren(st.projects.length ? emptyState("No tasks yet.", "New task", () => newTask()) : emptyState("No tasks yet. A task needs a project first.", "Add a project", openProjectDialog));
  else $("#task-table").replaceChildren(h("table", { class: "tasks" }, h("thead", {}, h("tr", {}, ["", "task", "project", "state", "review", "model", "check", "since"].map((x) => h("th", {}, x)))),
    h("tbody", {}, st.tasks.map((t) => h("tr", { class: "click", "data-task": t.id, onclick: () => go(`task-${t.id}`) },
      h("td", { class: "dim t-key" }, `T${t.id}`), h("td", { class: "t-title" }, t.title), h("td", { class: "t-project" }, projectName(t.project_id)), h("td", { class: "t-state" }, statePill(t)),
      h("td", { class: "t-review", "data-label": "review" }, t.review ? `${t.review === "approve" ? "approve" : "changes asked"}${t.review_current ? "" : " (out of date)"}` : ""),
      h("td", { class: "t-model", "data-label": "model" }, t.model || "default"), h("td", { class: "t-check" }, checkPill(t.check) ?? ""), h("td", { class: "dim t-since" }, ago(t.state_ts)))))));
  $("#project-table").replaceChildren(st.projects.length ? h("table", { class: "projects" }, h("thead", {}, h("tr", {}, ["project", "folder", "base", "check command", "its own settings"].map((x) => h("th", {}, x)))),
    h("tbody", {}, st.projects.map((p) => h("tr", { "data-project": p.id }, h("td", { class: "p-name" }, p.name), h("td", { class: "mono dim p-path" }, p.path), h("td", { class: "mono p-base", "data-label": "base" }, p.base_branch), h("td", { class: "p-check", "data-label": "check command" }, checkCommandRow(p)),
      h("td", { class: "p-own" }, h("button", { class: "project-settings-open", type: "button", title: "What this project's agents may reach and do, in place of what every project has", onclick: () => openProjectSettings(p.id) },
        p.own_settings?.length ? `${p.own_settings.length} of its own` : "as every project"))))))
    : emptyState("No project yet.", "Add a project", openProjectDialog));
}
function verifyBanner(ver, id) {
  return h("div", { class: `banner ${ver.ok ? "ok" : "bad"}`, id },
    ver.ok ? `The record checks out: ${ver.entries} entries, each chained to the one before, all ${ver.anchored} matched against the second copy.` : `The record does NOT check out: ${(ver.problems ?? []).map((p) => p.problem).join("; ")}`,
    h("div", { class: "small mono" }, ver.command ?? ""));
}
// The record as sentences ("You allowed Bash · T2"); each entry's own words, as written, fold out under it.
const capital = (x) => String(x ?? "").replace(/^./, (c) => c.toUpperCase());
function whoWords(e) {
  const [who, name] = String(e.actor ?? "").split(":");
  if (who === "person") return "You";
  if (who === "workroom") return "Workroom";
  if (who === "reviewer") return name ? `Reviewer (${capital(name)})` : "Reviewer";
  if (who === "agent" || who === "author") return name ? capital(name) : agentName("author");
  return capital(e.actor);
}
function recordTable(entries) {
  return h("table", { class: "record" }, h("thead", {}, h("tr", {}, ["#", "time", "who", "what"].map((x) => h("th", {}, x)))),
    h("tbody", {}, entries.map((e) => {
      const task = /^task\/(\d+)$/.exec(e.subject ?? "")?.[1];
      const words = local(actionWords(e));
      return h("tr", { "data-action": e.action }, h("td", { class: "r-seq" }, e.seq), h("td", { class: "r-when" }, when(e.ts)), h("td", { class: "r-who" }, whoWords(e)),
        h("td", { class: "detail r-what" }, h("details", {}, h("summary", {}, words.charAt(0).toUpperCase() + words.slice(1), task ? h("span", { class: "dim" }, ` · T${task}`) : null),
          h("div", { class: "r-raw" }, h("div", {}, h("span", { class: "dim" }, "entry "), e.action, e.subject ? h("span", { class: "dim" }, ` · ${e.subject}`) : null), detailWords(e.detail)))));
    })));
}
async function renderRecordView() {
  const [rec, ver] = await Promise.all([api("GET", "/api/record?limit=500"), api("GET", "/api/record/verify")]).catch((e) => [{ entries: [] }, { ok: false, problems: [{ problem: e.message }] }]);
  if (S.viewName !== "record") return;
  $("#record-all-verify").replaceChildren(verifyBanner(ver, "verify-all-banner"));
  $("#record-all-body").replaceChildren(recordTable([...rec.entries].reverse()));
}
function sandboxFacts() {
  const a = S.state?.agent ?? {};
  const r = a.rules ?? {};
  return h("dl", { class: "facts" },
    h("dt", {}, "Agent program"), h("dd", { class: "mono" }, a.program ?? ""),
    h("dt", {}, "Sandbox"), h("dd", {}, a.sandbox ?? ""),
    h("dt", {}, "Network"), h("dd", {}, (a.network ?? []).length ? `only ${a.network.join(", ")}, through a proxy run for each session` : "none"),
    h("dt", {}, "Sign-in"), h("dd", {}, a.sign_in ?? ""),
    h("dt", {}, "Files"), h("dd", {}, "a copy of the task's worktree with no git metadata; what comes back is checked, then committed on the task's branch"),
    Object.keys(r).length ? [h("dt", {}, "Your rules"), h("dd", {}, Object.entries(r).map(([k, v]) => `${RULE_WORDS[`rules.${k}`]?.[0] ?? k.replaceAll("_", " ")}: ${CHOICE_WORDS[v] ?? v}`).join(" · "))] : null);
}
function renderSandboxView() { $("#sandbox-all").replaceChildren(h("div", { class: "panel" }, sandboxFacts())); }

// ------------------------------------------------------------------ one task

async function openTask(id) {
  S.open = id; S.looked = null; S.seen = new Set(); S.steps = new Map(); S.permCall = new Map(); S.tab = "session"; asksKey = null; chatLast = null; S.files = null; S.step = null;
  $("#stream").replaceChildren(); $("#asks").replaceChildren(); $("#followup").value = ""; CM.attach = []; renderChips(); closeMenu();
  showView("task");
  $("#t-key").textContent = `T${id}`;
  await refreshTask();
  showTab("session");
  reloadSoon();
}
let refreshTimer;
function refreshSoon() { clearTimeout(refreshTimer); refreshTimer = setTimeout(() => refreshTask().catch(() => {}), 100); }
async function refreshTask() {
  if (!S.open) return;
  const id = S.open;
  const v = await api("GET", `/api/tasks/${id}`);
  if (S.open !== id) return;
  S.view = v;
  S.roles = Object.fromEntries(v.sessions.map((s) => [s.id, s.role]));
  if (v.events_cut && !$("#stream .cutnote")) $("#stream").prepend(h("div", { class: "cutnote" }, "Earlier output of this task is not shown here. The Record tab has every step."));
  if (!v.events.some((e) => STREAM_KINDS.has(e.kind)) && !$("#stream .chat-empty")) $("#stream").append(h("div", { class: "chat-empty" },
    h("p", {}, "The agent has not started. Start the agent, and it gets its own branch, a copy of the project and a sandbox. It will be asked:"),
    h("div", { class: "say prompt-preview" }, v.task.prompt ?? "")));
  for (const e of v.events) appendEvent(e);
  renderMeta();
  if (S.tab !== "session") renderTab();
  else renderFinishBar();
}

// The last finished review, with `current`: whether the task's branch is still at the commit the reviewer saw.
function lastReview() { return S.view?.review ?? null; }

function renderMeta() {
  const { task, project, sessions, permissions } = S.view;
  $("#t-title").textContent = task.title;
  $("#t-key").textContent = `T${task.id}`;
  $("#t-state").replaceWith(Object.assign(statePill({ ...task, pending: permissions.length }), { id: "t-state" }));
  const rules = S.state?.agent?.rules ?? {};
  const cost = sessions.reduce((n, s) => n + (s.cost_usd || 0), 0);
  // The header says which project, and what it cost so far. The branch, the model and what goes ahead without asking
  // are in the details beside the conversation.
  $("#t-meta").textContent = [project.name, cost ? `${money(cost)} so far` : ""].filter(Boolean).join("  ·  ");
  $("#t-note").textContent = turnFailed(task) ? failWords(task.last_turn) : task.note && !["finished", "merged"].includes(task.note) ? task.note : "";
  $("#t-note").classList.toggle("bad", turnFailed(task));
  const check = S.view.check;
  // The project's check, once it ran: how it went, with the command it ran in the pill's tooltip. Before it runs, the
  // details column says that it has not.
  $("#t-check").replaceChildren(...(!project.check_command || !check ? []
    : [Object.assign(checkPill(check), { title: `${check.command} on ${short(check.head).slice(0, 7)}` }), check.state === "running" ? "" : ` · ${seconds(check.duration_ms)}`, check.why ? `: ${check.why}` : "", baseWords(check, S.view.base_check) ? ` ${baseWords(check, S.view.base_check)}` : ""]));
  const running = ["working", "reviewing"].includes(task.state);
  const ready = ["idle", "reviewed"].includes(task.state);
  const review = lastReview();
  const approved = review?.verdict === "approve" && review.current;
  // Nothing to review or finish while the branch holds no change: a turn that failed before it changed anything is
  // the usual case. Until the diff is read, the buttons stay as they were.
  const unchanged = S.files?.id === task.id && !S.files.pending && S.files.count === 0;
  const failed = turnFailed(task);
  $("#act-start").hidden = task.state !== "new";
  $("#act-stop").hidden = !running;
  $("#act-retry").hidden = !failed;
  $("#act-review").hidden = !ready || unchanged;
  $("#act-merge").hidden = !ready || !approved || unchanged;
  $("#act-merge").textContent = `Finish: merge into ${project.base_branch}`;
  $("#act-anyway").hidden = !ready || approved || unchanged || rules.finish_unreviewed === "deny";
  $("#act-anyway").textContent = !review ? "Finish without a review" : !review.current ? "Finish anyway (changed since the review)" : "Finish anyway (the review did not approve)";
  $("#act-check").hidden = !project.check_command || !task.worktree || ["merged", "discarded"].includes(task.state) || check?.state === "running";
  $("#act-update").hidden = !ready;
  $("#act-update").textContent = `Update from ${project.base_branch}`;
  $("#act-discard").hidden = running || ["merged", "discarded"].includes(task.state);
  $("#act-sendback").disabled = !ready;
  renderComposer();
  renderAsks(permissions);
  renderWorking();
  renderDetails();
  phoneActions();
}
// On a phone the details column comes after the whole conversation, so the task's next steps are also offered under
// its title: each button here presses the one in the details column.
function phoneActions() {
  $("#t-actions").replaceChildren(...["act-start", "act-retry", "act-stop", "act-merge", "act-anyway", "act-review"].map((id) => $(`#${id}`))
    .filter((b) => !b.hidden).map((b) => h("button", { type: "button", class: b.className, "data-for": b.id, disabled: b.disabled, onclick: () => b.click() }, b.textContent)));
}

// The panel beside the conversation: what the task is, where it stands, what it changed, and the wall around it.
const kv = (...pairs) => pairs.filter(Boolean).flatMap(([k, v, cls]) => [h("dt", {}, k), h("dd", { class: cls ?? "" }, v)]);
function parsePatch(patch) {
  const files = [];
  let f = null;
  for (const line of (patch ?? "").split("\n")) {
    const m = /^diff --git a\/(.*) b\/(.*)$/.exec(line);
    if (m) { f = { path: m[2], add: 0, del: 0, lines: [] }; files.push(f); continue; }
    if (!f) continue;
    f.lines.push(line);
    if (line.startsWith("+") && !line.startsWith("+++")) f.add++;
    else if (line.startsWith("-") && !line.startsWith("---")) f.del++;
  }
  return files;
}
// The diff is read again when the task's branch moves, not on every refresh.
async function loadFiles() {
  const id = S.open, head = S.view?.task.head_sha ?? "";
  if (!id || (S.files && S.files.head === head && S.files.id === id)) return;
  S.files = { id, head, list: [], pending: true };
  const d = await api("GET", `/api/tasks/${id}/diff`).catch(() => null);
  if (S.open !== id) return;
  S.files = { id, head, list: d ? parsePatch(d.patch) : [], cut: d?.cut, count: d?.files?.length ?? 0 };
  // Which buttons a task offers depends on whether it changed anything.
  renderMeta(); renderFinishBar();
}
// What passes without a question in this task: the person's rules, the choice made with the task, and every "always
// allow" since.
function goesAhead(task, rules, granted) {
  const byRule = [["edits", "file edits"], ["commands", "commands"], ["other_tools", "other tools"]].filter(([k]) => rules[k] === "allow").map(([, w]) => `${w} (your rules)`);
  const reading = rules.commands !== "allow" && rules.commands !== "deny" && rules.read_commands !== "ask" ? ["commands that only read"] : [];
  const free = [...(task.mode === "accept-edits" && rules.edits !== "allow" && rules.edits !== "deny" ? ["file edits"] : []), ...byRule, ...reading, ...(granted ?? [])];
  return free.length ? free.join(", ") : "nothing: it asks first";
}
function renderDetails() {
  const v = S.view;
  if (!v) return;
  const { task, project, sessions, turns } = v;
  const rules = S.state?.agent?.rules ?? {};
  const now = Date.now() / 1000;
  const spent = (turns ?? []).reduce((n, t) => n + Math.max(0, (t.ended_ts || (t.state === "running" ? now : t.started_ts)) - t.started_ts), 0);
  const cost = sessions.reduce((n, s) => n + (s.cost_usd || 0), 0);
  const mins = Math.round(spent / 60);
  $("#d-facts").replaceChildren(...kv(
    ["State", statePill({ ...task, pending: v.permissions.length })],
    ["Project", project.name],
    task.branch ? ["Branch", task.branch, "mono small"] : null,
    ["Base", `${project.base_branch}${task.base_sha ? ` @ ${short(task.base_sha).slice(0, 7)}` : ""}`, "mono small"],
    ["Model", task.model || "agent's default"],
    ["Goes ahead", goesAhead(task, rules, v.rules)],
    ["Runtime", `${spent < 60 ? `${Math.round(spent)}s` : `${mins}m`}${cost ? ` · ${money(cost)}` : ""}`]));
  loadFiles();
  const files = S.files?.list ?? [];
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  const stage = stageOf({ ...task, pending: v.permissions.length, review: v.review?.verdict ?? "", review_current: v.review?.current });
  const agentWords = { asks: ["waiting on you", "warn"], failed: ["turn failed", "bad"], running: [task.state === "reviewing" ? "reviewing" : "working", "ok"], yours: ["your turn", "warn"], reviewed: ["review done", "ok"], finished: ["finished", ""], new: ["not started", ""], other: [task.state, ""] }[stage];
  const r = v.review;
  const denied = v.events.filter((e) => e.kind === "answer" && e.data?.decision === "deny").length;
  $("#d-status").replaceChildren(...kv(
    ["agent", agentWords[0], agentWords[1]],
    ["diff", S.files?.pending ? "…" : files.length ? `+${add} −${del} · ${S.files.count} file${S.files.count === 1 ? "" : "s"}` : "no change yet"],
    ["review", r ? `${r.verdict === "approve" ? "approve" : r.verdict === "request_changes" ? "changes asked" : "no verdict"}${r.current ? "" : " (out of date)"}` : "not yet", r ? (r.verdict === "approve" && r.current ? "ok" : "warn") : ""],
    ["check", !project.check_command ? "none set (Tasks, under Projects)" : !v.check ? "not run yet" : `${(CHECK_WORDS[v.check.state] ?? [v.check.state])[0].replace(/^check /, "")}${v.check.current || v.check.state === "running" ? "" : " (earlier commit)"}`,
      !v.check ? "" : v.check.state === "passed" && v.check.current ? "ok" : v.check.state === "running" ? "" : v.check.state === "passed" ? "warn" : "bad"],
    ["denied", String(denied), denied ? "bad" : ""]));
  $("#tab-changes-n").textContent = S.files?.count ? String(S.files.count) : "";
  $("#d-files").replaceChildren(...(files.length ? files.slice(0, 12).map((f) => h("div", { class: "f" }, h("span", { class: "p", title: f.path }, f.path), h("span", { class: "add" }, `+${f.add}`), f.del ? h("span", { class: "del" }, `−${f.del}`) : null)) : [h("div", { class: "dim" }, "nothing yet")]),
    files.length > 12 ? h("div", { class: "dim" }, `and ${files.length - 12} more`) : "");
  const a = S.state?.agent ?? {};
  const fence = [...v.events].reverse().find((e) => e.kind === "note" && /^Sandbox ready/.test(e.data?.text ?? ""))?.data?.lines ?? [];
  const sees = fence.find((l) => /sees/.test(l));
  const cell = (label, value, cls = "") => h("div", { class: "cell" }, h("div", { class: "l" }, label), h("div", { class: `v ${cls}` }, value));
  $("#d-wall").replaceChildren(
    h("div", { class: "cell", title: sees ? local(sees) : "" }, h("div", { class: "l" }, "Sees"), h("div", { class: "v" }, sees ? "its work copy, /usr, the loader's cache" : "a copy of the task's files")),
    cell("Network", (a.network ?? []).length ? a.network.map((x) => x.replace(/:443$/, "")).join(", ") : "none"),
    cell("Denied", `${denied} in T${task.id}`, denied ? "bad" : ""),
    cell("Sandbox", a.sandbox ?? "", "ok"));
}

// A path inside a session's work copy is shown from the work copy's top: the long folder name in front of it is
// the sandbox's and says nothing to a reader.
function local(text) {
  const home = S.state?.home;
  if (!home || typeof text !== "string") return text ?? "";
  return text.replaceAll(new RegExp(`${home.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}/sessions/s\\d+/work/?`, "g"), "");
}
// What an agent did, in the words a person uses: "Read AGENTS.md", "Searched for “provider” in crates", "Ran cargo
// test". `done` is the step as it shows in the conversation, `doing` the same while it runs, `cat` the kind of step
// that the line over a run of steps counts, and `key` what makes two steps the same file.
const EDIT_TOOLS = ["Write", "Edit", "MultiEdit", "NotebookEdit"];
const PROGRAM_WORDS = { ls: ["Listed files", "listing files"], cat: ["Read a file", "reading a file"], head: ["Read the start of a file", "reading a file"], tail: ["Read the end of a file", "reading a file"],
  grep: ["Searched the files", "searching the files"], rg: ["Searched the files", "searching the files"], find: ["Looked for files", "looking for files"], wc: ["Counted lines", "counting lines"],
  sed: ["Read part of a file", "reading a file"], tree: ["Listed files", "listing files"], pwd: ["Checked the folder", "checking the folder"] };
const ACP_CATS = { "acp:read": "read", "acp:search": "search", "acp:execute": "run", "acp:edit": "edit", "acp:delete": "edit", "acp:move": "edit", "acp:fetch": "web", "acp:think": "think" };
const quoted = (s) => `“${String(s ?? "").length > 60 ? `${String(s).slice(0, 60)}…` : s ?? ""}”`;
const lower1 = (s) => String(s ?? "").replace(/^./, (c) => c.toLowerCase());
// A shell line in words: what its description says, else its first program (after a `cd`), with a plain subcommand.
function commandWords(command, description) {
  if (description) return [capital(description), lower1(description)];
  const first = String(command ?? "").split(/&&|\|\||[;|\n]/).map((s) => s.trim()).find((s) => s && !/^cd(\s|$)/.test(s)) ?? "";
  const words = first.split(/\s+/).filter((w) => !/=/.test(w));
  const program = (words[0] ?? "").split("/").pop();
  if (PROGRAM_WORDS[program]) return PROGRAM_WORDS[program];
  const sub = words[1] && /^[a-z][\w:-]*$/.test(words[1]) ? ` ${words[1]}` : "";
  return program ? [`Ran ${program}${sub}`, `running ${program}${sub}`] : ["Ran a command", "running a command"];
}
function stepWords(name, input, kind) {
  const i = input ?? {};
  const path = local(i.file_path ?? i.notebook_path ?? i.path ?? "") || ".";
  if (kind?.startsWith("acp:")) return { done: capital(name), doing: lower1(name), cat: ACP_CATS[kind] ?? "other", key: name };
  switch (name) {
    case "Read": return { done: `Read ${path}`, doing: `reading ${path}`, cat: "read", key: path };
    case "Write": return { done: `Wrote ${path}`, doing: `writing ${path}`, cat: "edit", key: path };
    case "Edit": case "MultiEdit": case "NotebookEdit": return { done: `Edited ${path}`, doing: `editing ${path}`, cat: "edit", key: path };
    case "Grep": { const where = i.path && local(i.path) ? ` in ${local(i.path)}` : ""; return { done: `Searched for ${quoted(i.pattern)}${where}`, doing: `searching for ${quoted(i.pattern)}`, cat: "search" }; }
    case "Glob": return { done: `Looked for files named ${i.pattern ?? ""}`, doing: "looking for files", cat: "search" };
    case "LS": return { done: `Listed ${path}`, doing: `listing ${path}`, cat: "read", key: path };
    case "Bash": { const [done, doing] = commandWords(i.command, i.description); return { done, doing, cat: "run" }; }
    case "BashOutput": return { done: "Checked on a running command", doing: "checking on a command", cat: "run" };
    case "KillShell": case "KillBash": return { done: "Stopped a running command", doing: "stopping a command", cat: "run" };
    case "WebFetch": return { done: `Read ${i.url ?? "a web page"}`, doing: "reading a web page", cat: "web" };
    case "WebSearch": return { done: `Searched the web for ${quoted(i.query)}`, doing: "searching the web", cat: "web" };
    case "TodoWrite": return { done: "Updated its to-do list", doing: "planning", cat: "plan" };
    case "Task": case "Agent": return { done: `Handed part of the work to a helper${i.description ? `: ${i.description}` : ""}`, doing: "working with a helper", cat: "other" };
    case "ExitPlanMode": return { done: "Wrote a plan", doing: "planning", cat: "plan" };
    default: return { done: `Used ${name ?? "a tool"}`, doing: `using ${name ?? "a tool"}`, cat: "other" };
  }
}
// What a step shows when it is opened: the command it ran, or its to-do list.
function stepDetail(name, input, kind) {
  const i = input ?? {};
  if (name === "Bash" || kind === "acp:execute") return i.command ? `$ ${local(Array.isArray(i.command) ? i.command.join(" ") : i.command)}` : "";
  if (name === "TodoWrite") return (i.todos ?? []).map((t) => `${t.status === "completed" ? "✓" : t.status === "in_progress" ? "›" : "○"} ${t.content ?? ""}`).join("\n");
  if (name === "Grep" && (i.glob || i.type)) return `only ${i.glob ?? i.type}`;
  return "";
}

// The conversation. Each event goes into the block it belongs to: what you sent, what the agent said and did in one
// turn (under its name), or what Workroom did to set the session up. Events come one at a time, so the last block is
// kept and grown while the next event belongs to it. What the agent wrote is put in as text, never as markup.
//
// Between two things the agent says, its steps (tools, thinking, the answers to its requests) fold into one line that
// counts them: "Read 3 files, searched 2 times, ran 1 command". Opened, each step is one line in words, and a step
// with output opens to show it. A step that failed, was refused or waits on you says so on that line.
let chatLast = null;
const hm = (ts) => (ts ? new Date(ts * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "");
const agentName = (role) => (role === "reviewer" ? "Reviewer" : (S.state?.agent?.id ?? "agent").replace(/^./, (c) => c.toUpperCase()));
function block(kind, e) {
  const role = S.roles[e.session_id] ?? "author";
  if (chatLast && chatLast.kind === kind && (kind !== "agent" || chatLast.session === e.session_id)) return chatLast.body;
  let el, body;
  if (kind === "setup") { body = h("div", { class: "setup-list" }); el = h("details", { class: "setup" }, h("summary", {}, h("span", { class: "setup-sum" }, "Workroom set up the sandbox"), h("span", { class: "dim" }, ` · ${hm(e.ts)}`)), body); }
  else {
    const you = kind === "you";
    const name = you ? "You" : agentName(role);
    body = h("div", { class: "body" });
    el = h("div", { class: `msg ${you ? "you" : role === "reviewer" ? "reviewer" : "agent"}` }, h("div", { class: "avatar" }, name[0]),
      h("div", {}, h("div", { class: "who" }, name, h("span", {}, ` · ${hm(e.ts)}`)), body));
  }
  $("#stream").append(el);
  chatLast = { kind, session: e.session_id, body };
  return body;
}
// A line that stands alone ends the block before it.
function alone(node) { $("#stream").append(node); chatLast = null; }

// The run of steps at the end of an agent's block, or a new one.
function stepsOf(body) {
  const last = body.lastElementChild;
  if (last?.classList.contains("steps")) return last.group;
  const g = { steps: [], sum: h("span", { class: "steps-sum" }), state: h("span", { class: "steps-state" }), list: h("div", { class: "steps-list" }) };
  g.el = h("details", { class: "steps", "data-kind": "steps" }, h("summary", {}, g.sum, g.state), g.list);
  g.el.group = g;
  body.append(g.el);
  return g;
}
const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
function sumSteps(g) {
  const steps = g.steps;
  const of = (cat) => steps.filter((s) => s.cat === cat);
  const files = (cat) => new Set(of(cat).map((s) => s.key ?? s.done)).size;
  const parts = [
    of("read").length && `read ${plural(files("read"), "file")}`,
    of("search").length && `searched ${of("search").length === 1 ? "once" : `${of("search").length} times`}`,
    of("run").length && `ran ${plural(of("run").length, "command")}`,
    of("edit").length && `changed ${plural(files("edit"), "file")}`,
    of("web").length && `looked at ${plural(of("web").length, "web page")}`,
    of("plan").length && "planned",
    of("other").length && `used ${plural(of("other").length, "other tool")}`,
  ].filter(Boolean);
  const real = steps.filter((s) => s.cat !== "think");
  g.sum.textContent = real.length === 1 ? real[0].done : parts.length ? capital(parts.join(", ")) : "Thought it over";
  const waiting = steps.filter((s) => s.state === "waiting").length, refused = steps.filter((s) => s.state === "refused").length, failed = steps.filter((s) => s.state === "failed").length;
  g.state.replaceChildren(...[waiting && h("span", { class: "pill warn" }, "waiting for you"), refused && h("span", { class: "bad" }, `${refused} refused`), failed && h("span", { class: "bad" }, `${failed} failed`)].filter(Boolean));
}
function addStep(g, { id, name, kind, input, think }) {
  const w = think ? { done: "Thought it over", doing: "thinking", cat: "think" } : stepWords(name, input, kind);
  const s = { id, name, tool: kind ?? name, ...w, state: "", g };
  const detail = think ? "" : stepDetail(name, input, kind);
  s.text = h("span", { class: "step-text" }, w.done);
  s.tag = h("span", { class: "step-tag" });
  s.out = h("pre", { class: "step-out", hidden: true });
  s.line = h("button", { type: "button", class: "step-line", "aria-expanded": "false", onclick: () => { if (!s.out.textContent) return; s.out.hidden = !s.out.hidden; s.line.setAttribute("aria-expanded", String(!s.out.hidden)); } },
    h("span", { class: "step-dot", "aria-hidden": "true" }), s.text, s.tag);
  s.el = h("div", { class: "step", "data-cat": w.cat, "data-kind": think ? "think" : "tool" }, s.line, detail ? h("div", { class: "step-cmd mono" }, detail) : null, s.out);
  g.steps.push(s); g.list.append(s.el);
  if (id) S.steps.set(id, s);
  sumSteps(g);
  return s;
}
function setOut(s, text, open = false) {
  s.out.textContent = local(text ?? "").split("\n").slice(0, 40).join("\n");
  s.el.classList.toggle("has-out", !!s.out.textContent);
  if (open) { s.out.hidden = false; s.line.setAttribute("aria-expanded", "true"); }
}
function setState(s, state, tag = "", title = "") {
  s.state = state; s.el.dataset.state = state; s.tag.textContent = tag; s.tag.className = `step-tag ${state}`;
  if (title) s.line.title = title;
  sumSteps(s.g);
}
// The step a request or its answer is for: the tool call it names, else the last step of that tool with no answer yet.
function stepFor(e, d, body) {
  const byId = d.call && S.steps.get(d.call);
  if (byId) return byId;
  const g = stepsOf(body);
  const open = [...g.steps].reverse().find((s) => s.tool === d.tool && !s.answered && s.state !== "waiting");
  return open ?? addStep(g, { id: d.call, name: d.tool, kind: d.tool?.startsWith("acp:") ? d.tool : null, input: d.input });
}
const SCOPE_WORDS = { project: "in every task of this project", task: "for the rest of this task" };
function chatEvent(e) {
  const d = e.data ?? {};
  const k = e.kind;
  const into = (kind, node) => block(kind, e).append(node);
  if (k === "prompt") {
    if (d.role === "reviewer") return alone(h("div", { class: "event", "data-kind": k }, "Workroom asked a second agent to review this change (the full request is in the record)."));
    if (d.by === "person") {
      const sent = [...(d.attachments ?? []).map((a) => h("span", { class: "cm-chip", title: `${a.name} · ${Math.max(1, Math.round((a.size ?? 0) / 1024))} KB` }, h("span", { class: "ic" }, /^image\//.test(a.type) ? "img" : (a.name.split(".").pop() ?? "").slice(0, 3)), h("span", { class: "nm" }, a.name))),
        ...(d.mentions ?? []).map((m) => h("span", { class: "cm-chip", title: "Pointed at in the work copy" }, h("span", { class: "ic" }, "@"), h("span", { class: "nm" }, m)))];
      return into("you", h("div", { "data-kind": k }, sent.length ? h("div", { class: "sent-with" }, sent) : null, h("div", { class: "say" }, d.text),
        d.steered ? h("div", { class: "dim small steered" }, "Sent while it worked: it went in after a step") : null));
    }
    return alone(h("div", { class: "event", "data-kind": k }, `Workroom to the agent: ${d.text ?? ""}`));
  }
  if (k === "say") {
    // A decision line shows as its own row (below), not as words of the reply.
    const text = (d.text ?? "").split("\n").filter((l) => !DECISION_LINE.test(l)).join("\n");
    return text.trim() ? into("agent", h("div", { class: "say", "data-kind": k }, text)) : null;
  }
  if (k === "decision") return into("agent", decisionRow(d, "event decision"));
  if (k === "decision_reversed") return into("you", h("div", { class: "event decision", "data-kind": k }, h("span", { class: "pill info dec-area" }, d.area ?? ""),
    ` You reversed "${d.was ?? ""}": now ${d.choice ?? ""}`, h("span", { class: "dim" }, ` · ${d.reason ?? ""}`)));
  if (k === "think") { const s = addStep(stepsOf(block("agent", e)), { think: true }); return setOut(s, d.text); }
  // A question to the person is a part of the conversation, not a step: the question under the agent, the answer under you.
  if (k === "tool" && d.name === "AskUserQuestion") return null;
  if (k === "tool") return addStep(stepsOf(block("agent", e)), { id: d.id, name: d.name, kind: d.kind, input: d.input });
  if (k === "tool_result") {
    const s = S.steps.get(d.id);
    if (!s) return null;
    s.answered = true;
    if (s.state === "refused") return null;
    setOut(s, d.text, d.is_error);
    if (d.is_error) setState(s, "failed", "failed");
    return null;
  }
  if (k === "ask") {
    if (d.question) {
      const q = d.input?.questions?.[0]?.question ?? "";
      S.permCall.set(d.permission_id, "question");
      return into("agent", h("div", { class: "say asked", "data-kind": k }, h("span", { class: "asked-label" }, "Asks you"), q));
    }
    const s = stepFor(e, d, block("agent", e));
    S.permCall.set(d.permission_id, s);
    return setState(s, "waiting", "waiting for you");
  }
  if (k === "answer") {
    if (d.tool === "AskUserQuestion" || S.permCall.get(d.permission_id) === "question") {
      if (d.decision === "deny") return into("you", h("div", { class: "event", "data-kind": k }, "You did not answer the question."));
      return into("you", h("div", { class: "say", "data-kind": k }, Object.values(d.answers ?? {}).join(", ")));
    }
    const s = (d.permission_id && S.permCall.get(d.permission_id)) || stepFor(e, d, block("agent", e));
    s.answered = true;
    const you = d.by === "person";
    if (d.decision === "deny") {
      setState(s, "refused", you ? "you said no" : "refused by your rules");
      return setOut(s, d.message ? (you ? `You said: ${d.message}` : d.message) : "", !!d.message);
    }
    const always = d.decision === "allow_always" ? ` · from now on${d.prefix ? ` for "${d.prefix}"` : ""} ${SCOPE_WORDS[d.scope] ?? SCOPE_WORDS.task}` : "";
    return setState(s, you ? "allowed" : "", you ? `you allowed it${always}` : "", you ? "" : `Went ahead: ${d.message ?? "a rule allowed it"}`);
  }
  if (k === "note") {
    const body = block("setup", e);
    const lines = d.lines ?? [];
    const row = h("div", { "data-kind": k }, h("div", { class: `step ${d.error ? "bad" : ""}` }, d.text),
      lines.length ? h("div", { class: "sub" }, lines.map((x) => h("div", {}, x))) : null);
    body.append(row);
    const box = body.closest("details");
    $(".setup-sum", box).textContent = d.error ? d.text : /^Sandbox ready/.test(d.text ?? "") ? "Workroom set up the sandbox" : d.text;
    if (d.error) { box.open = true; box.classList.add("bad"); }
    return row;
  }
  if (k === "result") return alone(h("div", { class: `turn-end ${d.is_error ? "bad" : ""}`, "data-kind": k }, `${d.is_error ? "Stopped with an error" : "Done"}${d.num_turns ? ` · ${plural(d.num_turns, "step")}` : ""}${d.cost_usd ? ` · ${money(d.cost_usd)}` : ""}`));
  if (k === "review") return alone(h("div", { class: `event ${d.verdict === "approve" ? "ok" : "bad"}`, "data-kind": k }, `Review verdict: ${d.verdict === "approve" ? "approve" : d.verdict === "request_changes" ? "changes asked" : "none given"}`));
  if (k === "raw") { const s = addStep(stepsOf(block("agent", e)), { name: "Other output" }); s.text.textContent = "Wrote something Workroom could not read"; return setOut(s, d.text); }
  // The project's check, run by Workroom itself after the turn: its result always shows, its output when it failed.
  if (k === "check") {
    if (d.state === "running") return alone(h("div", { class: "event", "data-kind": k, title: d.command ?? "" }, "Workroom is running the project's check…"));
    const passed = d.state === "passed";
    const words = `${passed ? "✓ The check passed" : d.state === "failed" ? `✕ The check failed${d.exit_code != null ? ` (exit ${d.exit_code})` : ""}` : "✕ The check could not run"}${d.why ? `: ${d.why}` : ""} · ${seconds(d.duration_ms)}`;
    return alone(h("details", { class: `event check ${passed ? "ok" : "bad"}`, "data-kind": k, open: !passed && !!d.output },
      h("summary", {}, words), h("div", { class: "mono small dim" }, `$ ${d.command ?? ""} on ${short(d.head).slice(0, 7)}`),
      d.output ? h("pre", { class: "step-out" }, d.output.split("\n").slice(-12).join("\n")) : null));
  }
}
const DECISION_LINE = /^[\s>*`-]*DECISION:/;
// One decision: its area, the choice over the other options and the reason, marked when it may not be undone easily.
// A person can reverse it: what they choose instead, and why, kept as their own decision in the record.
function decisionRow(d, cls, task) {
  const oneWay = d.reversible !== true && d.reversible !== 1;
  const others = (d.options ?? []).filter((o) => o !== d.choice);
  const row = h("div", { class: cls, "data-kind": "decision", ...(d.id ? { "data-decision": String(d.id) } : {}) },
    h("span", { class: "pill info dec-area" }, d.area ?? ""), " ",
    h("span", { class: `dec-choice${d.reversed_choice ? " dec-was" : ""}` }, d.choice ?? ""),
    others.length ? h("span", { class: "dim dec-over" }, ` over ${others.join(", ")}`) : null,
    d.reason ? h("span", { class: "dim" }, ` · ${d.reason}`) : null,
    oneWay ? h("span", { class: "pill warn dec-oneway", title: "The agent says this may not be undone easily, or did not say." }, "one-way") : null,
    d.reversed_choice ? h("span", { class: "dec-reversed" }, h("span", { class: "pill ok" }, "reversed"), ` now ${d.reversed_choice}`, h("span", { class: "dim" }, ` · ${d.reversed_reason ?? ""}`)) : null,
    task ? h("button", { class: "link dec-task", type: "button", onclick: () => go(`task-${task.id}`) }, `T${task.id} ${task.title ?? ""}`) : null,
    task?.ts ? h("span", { class: "dim small" }, ` ${ago(task.ts)}`) : null,
    d.id && !d.reversed_choice ? h("button", { class: "link dec-reverse", type: "button", onclick: () => row.append(reverseForm(d, row)) }, "Reverse") : null);
  return row;
}
function reverseForm(d, row) {
  row.querySelector(".dec-reverse")?.remove();
  const others = (d.options ?? []).filter((o) => o !== d.choice);
  const pick = h("select", { class: "dec-pick", "aria-label": "What you choose instead" }, ...others.map((o) => h("option", { value: o }, o)), h("option", { value: "" }, "Something else…"));
  const own = h("input", { class: "dec-own", placeholder: "What you choose instead", hidden: others.length > 0 });
  pick.addEventListener("change", () => { own.hidden = pick.value !== ""; if (!own.hidden) own.focus(); });
  if (!others.length) pick.hidden = true;
  const why = h("input", { class: "dec-why", placeholder: "Why, in a sentence" });
  const form = h("form", { class: "dec-form" }, pick, own, why,
    h("button", { class: "primary dec-save", type: "submit" }, "Reverse"),
    h("button", { class: "dec-cancel", type: "button", onclick: () => { form.remove(); if (S.viewName === "decisions") renderDecisionsView(); } }, "Cancel"),
    h("p", { class: "dim small" }, "Kept in the record as your decision in this area. It counts toward how much agents decide alone here; tell the agent in its task if its work should change."));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const choice = pick.hidden || pick.value === "" ? own.value : pick.value;
    const r = await act(() => api("POST", `/api/decisions/${d.id}/reverse`, { choice, reason: why.value }), "Reversed. It is in the record.");
    if (r && S.viewName === "decisions") renderDecisionsView();
    else if (r) form.replaceWith(h("span", { class: "dec-reversed" }, h("span", { class: "pill ok" }, "reversed"), ` now ${choice}`));
  });
  setTimeout(() => (others.length ? pick : own).focus());
  return form;
}
const AUTONOMY_WORDS = { ask: "Ask first", report: "Decide and report", alone: "Decide alone" };
const AUTONOMY_HELP = { ask: "The agent asks you before it decides anything in this area.", report: "The agent decides, and each decision shows in the task as it is made.",
  alone: "The agent decides; its decisions are kept and counted, and show here, but not in the task as they are made, unless one may not be undone easily." };
// How much agents decide alone in each area, with what the last weeks' reversals propose. Nothing changes until the person picks.
function levelsSec(levels) {
  if (!levels.length) return null;
  const setLevel = (l, level, because) => act(() => api("POST", `/api/projects/${l.project_id}/decision-level`, { area: l.area, level, because }), `${l.area}: ${AUTONOMY_WORDS[level]}.`).then((r) => r && renderDecisionsView());
  return h("section", { id: "dec-levels" }, h("h3", {}, "How much agents decide alone"),
    h("p", { class: "dim small" }, "Set for each area of a project. Workroom proposes a change from the last 4 weeks: more room where you reversed nothing, less where you reversed much. You decide; each change is in the record."),
    h("table", { class: "dec-areas" }, h("thead", {}, h("tr", {}, ["area", "project", "level", "decisions", "reversed", ""].map((x) => h("th", {}, x)))),
      h("tbody", {}, levels.map((l) => {
        const sel = h("select", { class: "dec-level", "aria-label": `Level for ${l.area}`, title: AUTONOMY_HELP[l.level] }, ...Object.entries(AUTONOMY_WORDS).map(([k, w]) => h("option", { value: k, title: AUTONOMY_HELP[k] }, w)));
        sel.value = l.level;
        sel.addEventListener("change", () => setLevel(l, sel.value, "set by hand"));
        const p = l.proposal;
        return h("tr", { "data-area": l.area }, h("td", {}, l.area), h("td", {}, projectName(l.project_id)), h("td", {}, sel), h("td", {}, String(l.decided)), h("td", {}, String(l.reversed)),
          h("td", { class: "dec-proposal" }, p ? [h("span", {}, `Proposed: ${AUTONOMY_WORDS[p.level]}`), h("span", { class: "dim small" }, ` (${p.why})`), " ",
            h("button", { class: "primary dec-accept", type: "button", onclick: () => setLevel(l, p.level, `accepted a proposal: ${p.why}`) }, "Accept"), " ",
            h("button", { class: "dec-later", type: "button", onclick: () => act(() => api("POST", `/api/projects/${l.project_id}/decision-level/put-off`, { area: l.area }), "Put off for 4 weeks.").then((r) => r && renderDecisionsView()) }, "Not now")] : null));
      }))));
}
// The digest: the count of each area, every decision that may not be undone easily, and a random few of the rest.
async function renderDecisionsView() {
  const sel = $("#dec-project");
  const chosen = sel.value;
  sel.replaceChildren(h("option", { value: "" }, "Every project"), ...(S.state?.projects ?? []).map((p) => h("option", { value: String(p.id) }, p.name)));
  sel.value = chosen;
  const q = new URLSearchParams({ days: $("#dec-days").value, sample: $("#dec-sample").value, ...(sel.value ? { project: sel.value } : {}) });
  const v = await api("GET", `/api/decisions?${q}`).catch((e) => (toast(e.message, true), null));
  if (!v || S.viewName !== "decisions") return;
  const row = (x) => decisionRow(x, "dec-row", { id: x.task_id, title: x.title, ts: x.ts });
  if (!Number(v.total)) {
    $("#decisions-body").replaceChildren(emptyState("No decisions reported in this period. Agents report the choices they make as they work; set a project's areas in its settings to sort them.", "Tasks", () => go("tasks")),
      levelsSec(v.levels ?? []) ?? "");
    return;
  }
  $("#decisions-body").replaceChildren(
    h("p", { class: "dim" }, `${v.total} decision${v.total === 1 ? "" : "s"} in this period · ${v.one_way.length} that may not be undone easily · ${v.sample.length} of the rest, picked at random.`),
    levelsSec(v.levels ?? []) ?? "",
    h("h3", {}, "By area"),
    h("table", { class: "dec-areas" }, h("thead", {}, h("tr", {}, ["area", "project", "decisions", "one-way", "reversed"].map((x) => h("th", {}, x)))),
      h("tbody", {}, v.areas.map((a) => h("tr", {}, h("td", {}, a.area, a.named ? null : h("span", { class: "dim small", title: "Not one of the project's own areas: the agent's own word" }, " (agent's word)")),
        h("td", {}, projectName(a.project_id)), h("td", {}, String(a.n)), h("td", {}, String(a.one_way)), h("td", {}, String(a.reversed ?? 0)))))),
    h("h3", {}, "May not be undone easily"),
    v.one_way.length ? h("div", { id: "dec-oneway" }, v.one_way.map(row)) : h("p", { class: "dim" }, "None in this period."),
    h("h3", {}, "A sample of the rest"),
    v.sample.length ? h("div", { id: "dec-sample-list" }, v.sample.map(row)) : h("p", { class: "dim" }, "None in this period."));
}
for (const id of ["#dec-project", "#dec-days", "#dec-sample"]) $(id).addEventListener("change", () => renderDecisionsView());
// While an agent works, the last row of the conversation says so: what it is doing now, for how long, and a Stop.
function noteStep(e) {
  const d = e.data ?? {};
  const words = { tool: () => (d.name === "AskUserQuestion" ? "asking you a question" : stepWords(d.name, d.input, d.kind).doing), think: () => "thinking", say: () => null, tool_result: () => S.step?.words,
    check: () => (d.state === "running" ? "check" : null), prompt: () => (d.role === "reviewer" ? "reading the change" : "getting started"), result: () => null }[e.kind];
  if (!words) return;
  S.step = { words: words(), ts: e.ts };
  renderWorking();
}
function renderWorking() {
  const v = S.view, el = $("#working");
  const on = !!v && ["working", "reviewing"].includes(v.task.state) && !v.permissions.length;
  el.hidden = !on;
  if (!on) return;
  const turn = [...(v.turns ?? [])].reverse().find((t) => t.state === "running");
  const since = turn?.started_ts ?? v.task.state_ts ?? Date.now() / 1000;
  const s = Math.max(0, Math.floor(Date.now() / 1000 - since));
  const who = v.task.state === "reviewing" ? "The reviewer" : agentName("author");
  $(".w-what", el).textContent = S.step?.words === "check" ? "Workroom is running the project's check" : `${who} is ${S.step?.words ?? "working"}`;
  $(".w-what", el).title = $(".w-what", el).textContent;
  $(".w-time", el).textContent = s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}
setInterval(() => { if (S.viewName === "task" && !$("#working").hidden) renderWorking(); }, 1000);
function appendEvent(e) {
  if (S.seen.has(e.id)) return;
  S.seen.add(e.id);
  if (!STREAM_KINDS.has(e.kind)) return;
  noteStep(e);
  const box = $("#stream");
  const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  $(".chat-empty", box)?.remove();
  chatEvent(e);
  if (atEnd) box.scrollTop = box.scrollHeight;
}

// A conversation read to its end stays at its end when its box gets smaller (the working row, waiting messages or a
// longer reply under it, a phone's keyboard), so the last message is not hidden under them.
{
  const box = $("#stream");
  let atEnd = true;
  box.addEventListener("scroll", () => { atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 80; }, { passive: true });
  new ResizeObserver(() => { if (atEnd) box.scrollTop = box.scrollHeight; }).observe(box);
}

// What the agent waits on: a permission to use a tool, or a question for the person.
// The cards are built again only when the set of open requests changes, so a reason being typed is not lost.
let asksKey = null;
function renderAsks(perms) {
  const key = perms.map((p) => p.id).join(",");
  if (key === asksKey) return;
  asksKey = key;
  $("#asks").replaceChildren(...perms.map((p) => (p.tool === "AskUserQuestion" ? questionCard(p) : permissionCard(p))));
  // Where the conversation has no scroll of its own (a narrow window, a phone), a new request is brought into view.
  const box = $("#stream");
  if (perms.length && box.scrollHeight <= box.clientHeight + 1) $("#asks").scrollIntoView({ block: "center" });
  else if (perms.length) box.scrollTop = box.scrollHeight;
}
// One answer a request: a second tap while the first is on its way sends nothing.
const answering = new Set();
async function answer(id, body) {
  if (answering.has(id)) return;
  answering.add(id);
  for (const b of document.querySelectorAll(`[data-perm="${id}"] button`)) b.disabled = true;
  asksKey = null;
  try { await act(() => api("POST", `/api/permissions/${id}/answer`, body)); } finally { setTimeout(() => answering.delete(id), 3000); }
}
const COMMAND_TOOLS = ["Bash", "acp:execute"];
const CHANGE_TOOLS = [...EDIT_TOOLS, "acp:edit", "acp:delete", "acp:move"];
// What the agent wants, in a few words: the card's title, and what "always allow" lets it do.
function askTitle(p) {
  if (COMMAND_TOOLS.includes(p.tool)) return ["wants to run a command", "run commands"];
  if (p.tool === "Write") return ["wants to write a file", "change files"];
  if (CHANGE_TOOLS.includes(p.tool)) return ["wants to change a file", "change files"];
  if (["WebFetch", "acp:fetch"].includes(p.tool)) return ["wants to read a web page", "read web pages"];
  if (p.tool === "WebSearch") return ["wants to search the web", "search the web"];
  const name = p.tool.replace(/^acp:/, "");
  return [`wants to use ${name}`, `use ${name}`];
}
const placesWords = (net) => net.map((x) => x.replace(/:443$/, "")).join(", ");
// One request, one card: what the agent wants and why (its own words, when it gave some), what exactly would run or
// change, and three answers. "Always allow…" opens the standing answers; "Say no, and why" opens a note for the agent.
function permissionCard(p) {
  const i = p.input ?? {};
  const command = COMMAND_TOOLS.includes(p.tool);
  const lines = [];
  if (command && i.command) lines.push(`$ ${local(Array.isArray(i.command) ? i.command.join(" ") : i.command)}`);
  else if (i.file_path) {
    lines.push(local(i.file_path));
    if (typeof i.content === "string") lines.push("", i.content);
    if (typeof i.old_string === "string") lines.push("", "- " + i.old_string, "+ " + (i.new_string ?? ""));
  } else lines.push(JSON.stringify(i, null, 2));
  const [title] = askTitle(p);
  const why = command && i.description ? capital(i.description) : p.description && p.description !== p.tool ? p.description : "";
  const net = S.state?.agent?.network ?? [];
  const where = command ? `It runs in the sandbox, on this task's own copy of the project, and can reach ${net.length ? `only ${placesWords(net)}` : "no network"}.`
    : CHANGE_TOOLS.includes(p.tool) ? "Only this task's own copy of the project changes. Your project changes when you finish the task." : "";
  const wait = h("span", { class: "wait" }, `waiting ${ago(p.asked_ts)}`);
  const always = alwaysRow(p);
  const note = h("input", { type: "text", class: "perm-why", placeholder: "What should it do instead? (optional)" });
  const denyRow = h("div", { class: "row deny-row", hidden: true }, note, h("button", { class: "danger perm-deny-send", type: "button", onclick: () => answer(p.id, { decision: "deny", message: note.value }) }, "Say no"));
  const more = h("button", { class: "perm-more", type: "button", "aria-expanded": "false", onclick: () => { always.hidden = !always.hidden; denyRow.hidden = true; more.setAttribute("aria-expanded", String(!always.hidden)); } }, "Always allow…");
  const explain = h("button", { class: "link perm-deny-note", type: "button", onclick: () => { denyRow.hidden = !denyRow.hidden; always.hidden = true; more.setAttribute("aria-expanded", "false"); if (!denyRow.hidden) note.focus(); } }, "Say no, and why");
  return h("div", { class: "ask-card perm", "data-perm": p.id },
    h("div", { class: "head" }, h("h4", {}, `${agentName("author")} ${title}`), wait),
    why ? h("div", { class: "ask-why" }, why) : null,
    h("pre", {}, lines.join("\n")),
    where ? h("div", { class: "note" }, where) : null,
    h("div", { class: "row ask-buttons" },
      h("button", { class: "primary perm-allow", type: "button", onclick: () => answer(p.id, { decision: "allow" }) }, "Allow"),
      more,
      h("button", { class: "danger perm-deny", type: "button", onclick: () => answer(p.id, { decision: "deny", message: "" }) }, "Deny"),
      h("span", { class: "grow" }), explain),
    always, denyRow);
}
// "Always allow", for the rest of this task or for every task of its project. On a command it holds for commands that
// start with the words in the box (the program and its subcommand, to begin with), and only for one simple command:
// "cargo test" never allows "cargo test; curl ...". A command of several parts has no such words: its box starts
// empty, and every command is offered apart.
function alwaysRow(p) {
  const project = projectName(S.view?.task?.project_id ?? S.state?.tasks.find((t) => t.id === p.task_id)?.project_id);
  const send = (scope, prefix) => answer(p.id, { decision: "allow_always", scope, ...(prefix ? { prefix } : {}) });
  const [, doing] = askTitle(p);
  const scopes = (prefix) => [
    h("button", { class: "perm-always", type: "button", onclick: () => send("task", prefix()) }, "In this task"),
    h("button", { class: "perm-always-project", type: "button", onclick: () => send("project", prefix()) }, `In every task of ${project}`)];
  if (!COMMAND_TOOLS.includes(p.tool)) {
    return h("div", { class: "always-row", hidden: true }, h("div", { class: "dim small" }, `Let ${agentName("author")} ${doing} without asking:`), h("div", { class: "row" }, scopes(() => "")));
  }
  const box = h("input", { type: "text", class: "perm-prefix mono", value: p.prefix ?? "", placeholder: "e.g. cargo test", autocomplete: "off", spellcheck: "false",
    title: "The words a command must start with. A command with ; & | $ > or the like is never covered, and asks." });
  const buttons = scopes(() => box.value.trim());
  const ready = () => { for (const b of buttons) b.disabled = !box.value.trim(); };
  box.addEventListener("input", ready); ready();
  return h("div", { class: "always-row", hidden: true },
    p.prefix ? null : h("div", { class: "dim small" }, "This command has several parts, so no rule covers it alone. You can still allow the commands that start with some words:"),
    h("label", { class: "small" }, "Commands that start with", box),
    h("div", { class: "row" }, buttons,
      h("button", { class: "link perm-always-all", type: "button", title: "Every command, whatever it is, for the rest of this task", onclick: () => send("task", "") }, "or every command, in this task")));
}
// One question with one answer to pick: a click on an option is the answer, sent at once. Several questions, or
// several answers to pick, are sent together with Send answer. Words of the person's own always go with Send.
function questionCard(p) {
  const chosen = {}, own = {};
  const questions = p.input?.questions ?? [];
  const oneClick = questions.length === 1 && !questions[0].multiSelect;
  const blocks = questions.map((q) => {
    chosen[q.question] = [];
    const buttons = (q.options ?? []).map((o) => h("button", { class: "q-option", type: "button", title: o.description ?? "", "data-label": o.label, "aria-pressed": "false", onclick: (ev) => {
      const list = chosen[q.question];
      if (q.multiSelect) { const at = list.indexOf(o.label); if (at >= 0) list.splice(at, 1); else list.push(o.label); ev.currentTarget.classList.toggle("on"); ev.currentTarget.setAttribute("aria-pressed", String(at < 0)); }
      else { chosen[q.question] = [o.label]; for (const b of buttons) { b.classList.toggle("on", b === ev.currentTarget); b.setAttribute("aria-pressed", String(b === ev.currentTarget)); } }
      if (oneClick && !own[q.question].value.trim()) { for (const b of buttons) b.disabled = true; answer(p.id, { decision: "allow", answers: { [q.question]: o.label } }); }
    } }, o.label, o.description && o.description !== o.label ? h("span", { class: "q-help" }, o.description) : null));
    own[q.question] = h("input", { type: "text", class: "q-own", placeholder: "Or answer in your own words" });
    return h("div", {}, h("h4", {}, q.question), h("div", { class: "row" }, buttons, own[q.question]));
  });
  const send = () => {
    const answers = {};
    for (const [q, list] of Object.entries(chosen)) {
      const all = [...list, own[q].value.trim()].filter(Boolean);
      if (!all.length) return toast("Pick an answer or write one first.", true);
      answers[q] = all.join(", ");
    }
    answer(p.id, { decision: "allow", answers });
  };
  return h("div", { class: "ask-card perm question", "data-perm": p.id }, h("div", { class: "dim small" }, oneClick ? "The agent asks you. Pick an answer, or write your own and send it." : "The agent asks you"), blocks,
    h("div", { class: "row spaced" },
      h("button", { class: "primary q-send", type: "button", onclick: send }, "Send answer"),
      h("button", { class: "danger perm-deny", type: "button", onclick: () => answer(p.id, { decision: "deny", message: "The person did not answer the question." }) }, "Decline")));
}

// ------------------------------------------------------------------ tabs

function showTab(tab) {
  S.tab = tab;
  for (const b of $("#tabs").children) b.classList.toggle("on", b.dataset.tab === tab);
  for (const name of ["session", "changes", "record"]) $(`#pane-${name}`).hidden = name !== tab;
  $("#task").classList.toggle("reviewing", tab === "changes");
  if (tab === "session") { const box = $("#stream"); box.scrollTop = box.scrollHeight; } else renderTab();
}
async function renderTab() {
  const id = S.open;
  if (S.tab === "changes") {
    await renderReview(id);
  } else if (S.tab === "record") {
    const all = $("#record-all").checked;
    const [rec, ver] = await Promise.all([api("GET", all ? "/api/record?limit=1000" : `/api/record?task=${id}&limit=400`), api("GET", "/api/record/verify")]).catch((e) => [{ entries: [], total: 0 }, { ok: false, problems: [{ problem: e.message }] }]);
    if (S.open !== id || S.tab !== "record") return;
    $("#record-verify").replaceChildren(verifyBanner(ver, "verify-banner"));
    $("#record-body").replaceChildren(recordTable(rec.entries));
  }
}

// ------------------------------------------------------------------ review and finish

// The change as the person reads it before finishing: the files on the left, one file's diff (or all of them) in the
// middle, the second agent's review on the right, and a bar whose Finish takes the commit read here.
S.file = null;
async function renderReview(id) {
  const [d, rec] = await Promise.all([api("GET", `/api/tasks/${id}/diff`).catch((e) => ({ error: e.message })), api("GET", `/api/record?task=${id}&limit=6`).catch(() => null)]);
  if (S.open !== id || S.tab !== "changes") return;
  if (d.error) { $("#diff-head").textContent = d.error; return; }
  const { task, project } = S.view;
  // What the person reads is what Finish takes: a finish of any other commit is refused.
  S.looked = d.head || null;
  const files = parsePatch(d.patch);
  S.files = { id, head: task.head_sha ?? "", list: files, cut: d.cut, count: d.files.length };
  const add = files.reduce((n, f) => n + f.add, 0), del = files.reduce((n, f) => n + f.del, 0);
  $("#diff-head").textContent = d.head ? `${d.branch} @ ${short(d.head).slice(0, 7)} → ${project.base_branch} @ ${short(d.base).slice(0, 7)} · ${d.files.length} file${d.files.length === 1 ? "" : "s"} +${add} −${del}` : "The task has no worktree yet.";
  $("#rv-count").textContent = `Edited ${d.files.length} file${d.files.length === 1 ? "" : "s"}`;
  $("#rv-lines").replaceChildren(h("span", { class: "add" }, `+${add}`), " ", h("span", { class: "del" }, `−${del}`));
  $("#rv-short").replaceChildren(...files.slice(0, 2).map((f) => h("div", {}, `${f.path} +${f.add}${f.del ? ` −${f.del}` : ""}`)), files.length > 2 ? h("div", { class: "dim" }, `+${files.length - 2} more`) : "");
  const author = S.view.sessions.filter((x) => x.role !== "reviewer").map((x) => x.id);
  const said = [...S.view.events].reverse().find((e) => e.kind === "say" && author.includes(e.session_id));
  const spent = (S.view.turns ?? []).reduce((n, t) => n + Math.max(0, (t.ended_ts || t.started_ts) - t.started_ts), 0);
  const r = lastReview();
  $("#rv-by").textContent = `Worked for ${spent < 60 ? `${Math.round(spent)}s` : `${Math.round(spent / 60)}m`} · written by the agent${r ? ", checked by the reviewer" : ", not reviewed yet"}`;
  $("#rv-said").textContent = said?.data?.text ?? "(the agent said nothing)";
  $("#rv-n").textContent = String(d.files.length);
  $("#rv-cut").textContent = d.cut ? "the patch is cut for length" : "";
  if (S.file && !files.some((f) => f.path === S.file)) S.file = null;
  const pick = (path) => { S.file = path; renderReviewFiles(files); renderDiff(files, d.patch); };
  S.pickFile = pick;
  renderReviewFiles(files);
  renderDiff(files, d.patch);
  // How it was tested: the project's check, which Workroom runs itself, on the commit read here or an earlier one.
  const c = S.view.check;
  $("#rv-tested").replaceChildren(...(!project.check_command ? [h("div", { class: "dim" }, "No check command for this project. Set one in Tasks, under Projects, and Workroom runs it on the work after each turn.")]
    : !c ? [h("div", { class: "dim" }, "Check "), h("span", { class: "mono" }, project.check_command), h("span", { class: "dim" }, ": not run yet.")]
    : [h("div", {}, checkPill({ ...c, current: c.head === d.head })), h("div", { class: "mono dim" }, `$ ${c.command}`),
      h("div", { class: "dim" }, `${c.head === d.head ? "on the commit you read" : `on ${short(c.head).slice(0, 7)}, not the commit you read`}${c.state === "running" ? "" : ` · ${seconds(c.duration_ms)}`}${c.why ? ` · ${c.why}` : ""}`),
      baseWords(c, S.view.base_check) ? h("div", { class: "base-words" }, baseWords(c, S.view.base_check)) : "",
      c.output && c.state !== "passed" ? h("pre", { class: "step-out" }, c.output.split("\n").slice(-12).join("\n")) : ""]));
  // The review, beside the change.
  const running = task.state === "reviewing";
  $("#rv-verdict").className = `pill ${r ? (r.verdict === "approve" && r.current ? "ok" : "bad") : ""}`;
  $("#rv-verdict").textContent = r ? (r.verdict === "approve" ? "approve" : r.verdict === "request_changes" ? "changes asked" : "no verdict") : running ? "reviewing" : "not yet";
  if (!r) $("#review-body").replaceChildren(h("div", { class: "dim small" }, running ? "A second agent is reviewing the change now. Its output is in the conversation." : "No review yet. A review is a second agent in its own sandbox: it gets the change and may only read."),
    running || $("#act-review").hidden ? "" : h("button", { class: "spaced", type: "button", onclick: () => $("#act-review").click() }, "Ask for review"));
  else $("#review-body").replaceChildren(...[
    // Only what is a box goes in: replaceChildren writes a bare null out as the word "null".
    r.current ? null : h("div", { class: "banner bad", id: "review-stale" }, `This review is of an earlier state of the change (commit ${short(r.head).slice(0, 7) || "unknown"}). The change has moved on since, so the review does not cover it: review again before you finish.`),
    h("div", { class: "dim small", id: "review-verdict" }, r.verdict === "approve" ? "The reviewer approves." : r.verdict === "request_changes" ? "The reviewer asks for changes." : "The review ended without a verdict."),
    h("div", { class: "review-text" }, r.summary || "(the reviewer wrote nothing)")].filter(Boolean));
  $("#act-sendback").textContent = `Send back to T${task.id}`;
  $("#rv-record-title").textContent = `Record for T${task.id}`;
  $("#rv-record").replaceChildren(...(rec?.entries ?? []).map((e) => h("div", {}, `#${e.seq} ${e.action}`)),
    h("div", { class: `spaced ${S.verified?.ok ? "add" : "del"}` }, S.verified ? (S.verified.ok ? "chain checks out" : "the record does NOT check out") : ""));
  renderFinishBar();
}
function renderReviewFiles(files) {
  const all = h("button", { class: `rf ${S.file ? "" : "on"}`, type: "button", onclick: () => S.pickFile(null) }, h("span", { class: "p" }, "All files"));
  $("#rv-files").replaceChildren(all, ...files.map((f) => h("button", { class: `rf ${S.file === f.path ? "on" : ""}`, type: "button", title: f.path, "data-file": f.path, onclick: () => S.pickFile(f.path) },
    h("span", { class: "p" }, f.path), h("span", { class: "add" }, `+${f.add}`), h("span", { class: "del" }, `−${f.del}`))));
}
// One file's diff with its line numbers, old and new; or every file, one after another.
function renderDiff(files, patch) {
  if (!patch) { $("#rv-file").textContent = ""; return $("#diff").replaceChildren(h("div", { class: "dim nolines" }, "No change on the task's branch yet.")); }
  const shown = S.file ? files.filter((f) => f.path === S.file) : files;
  $("#rv-file").textContent = S.file ?? `${files.length} file${files.length === 1 ? "" : "s"}`;
  const rows = [];
  for (const f of shown) {
    if (!S.file) rows.push(h("div", { class: "file" }, h("span", { class: "ln" }), h("span", { class: "ln" }), h("span", { class: "code" }, f.path)));
    let o = 0, n = 0;
    for (const line of f.lines) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      if (hunk) { o = Number(hunk[1]); n = Number(hunk[2]); rows.push(h("div", { class: "hunk" }, h("span", { class: "ln" }), h("span", { class: "ln" }), h("span", { class: "code" }, line))); continue; }
      if (/^(index |--- |\+\+\+ |new file|deleted file|similarity|rename |old mode|new mode|Binary)/.test(line)) continue;
      if (line.startsWith("+")) rows.push(h("div", { class: "add" }, h("span", { class: "ln" }), h("span", { class: "ln" }, n++), h("span", { class: "code" }, line)));
      else if (line.startsWith("-")) rows.push(h("div", { class: "del" }, h("span", { class: "ln" }, o++), h("span", { class: "ln" }), h("span", { class: "code" }, line)));
      else if (line.startsWith("\\")) rows.push(h("div", { class: "dim" }, h("span", { class: "ln" }), h("span", { class: "ln" }), h("span", { class: "code" }, line)));
      else if (line !== "" || o) rows.push(h("div", {}, h("span", { class: "ln" }, o++), h("span", { class: "ln" }, n++), h("span", { class: "code" }, line)));
    }
  }
  $("#diff").replaceChildren(...rows);
}
// The bar's buttons are the task's own buttons, shown and named the same way.
function renderFinishBar() {
  for (const [bar, own] of [["#fin-merge", "#act-merge"], ["#fin-anyway", "#act-anyway"], ["#fin-update", "#act-update"]]) {
    $(bar).hidden = $(own).hidden; $(bar).textContent = $(own).textContent;
  }
  const head = short(S.looked ?? "").slice(0, 7);
  if (head && !$("#fin-merge").hidden) $("#fin-merge").textContent = `Finish ${head}`;
  $("#fin-sendback").hidden = $("#act-sendback").disabled;
}

// A record entry's detail, one `name: value` per line, long values cut (the whole entry is in the record file).
function detailWords(d) {
  if (!d || typeof d !== "object") return String(d ?? "");
  return Object.entries(d).filter(([, v]) => v !== "" && v !== null && !(typeof v === "object" && !Object.keys(v).length)).map(([k, v]) => {
    const t = local(typeof v === "string" ? v : JSON.stringify(v));
    return `${k}: ${t.length > 200 ? `${t.slice(0, 200)}…` : t}`;
  }).join("\n");
}

// ------------------------------------------------------------------ wiring

const STREAM_KINDS = new Set(["prompt", "say", "think", "tool", "tool_result", "ask", "answer", "note", "result", "review", "raw", "check", "decision", "decision_reversed"]);
function onEvent(e) {
  S.lastEvent = Math.max(S.lastEvent, e.id);
  // What an agent offers, asked when Workroom starts: the menus of a task that has no report of its own fill now.
  if (e.kind === "agent_offer" && e.data?.agent && S.state) {
    S.state.agent_reports = { ...(S.state.agent_reports ?? {}), [e.data.agent]: e.data.report };
    renderComposer();
  }
  if (e.task_id === S.open && S.open) {
    if (e.kind === "agent_report" && S.view) { S.view.task.agent_report = JSON.stringify(e.data); renderComposer(); }
    if (e.kind === "queue" && S.view) { S.view.queued = e.data?.queued ?? []; renderQueue(); }
    if (e.kind === "note" && e.data?.text_back && !$("#followup").value) { $("#followup").value = e.data.text_back; grow(); }
    if (!S.roles[e.session_id] && e.session_id) refreshSoon();
    if (STREAM_KINDS.has(e.kind)) appendEvent(e);
    if (["ask", "answer", "state", "review", "result", "note", "check"].includes(e.kind)) refreshSoon();
  }
  if (["state", "ask", "answer", "check"].includes(e.kind)) { reloadSoon(); recordSoon(); }
  else if (["tool", "say"].includes(e.kind) && ["cockpit", "needs"].includes(S.viewName)) reloadSoon();
}
// The count in the top bar follows the record, at most one check every few seconds.
let recordTimer = null;
function recordSoon() { if (recordTimer) return; recordTimer = setTimeout(() => { recordTimer = null; checkRecord(); }, 3000); }
function connect() {
  const es = new EventSource(`/api/events?after=${S.lastEvent}`);
  const live = $("#live");
  es.onopen = () => { live.textContent = "live"; live.className = "chip on"; };
  es.onmessage = (m) => { try { onEvent(JSON.parse(m.data)); } catch { /* not ours */ } };
  es.onerror = () => { live.textContent = "offline"; live.className = "chip off"; es.close(); setTimeout(() => { loadState().then(() => { refreshSoon(); connect(); }).catch(() => connect()); }, 1500); };
}
// The server answers again from its last check while the record has not changed; `fresh` checks the whole record
// anyway (the record button). A page that nobody can see does not ask.
async function checkRecord(fresh = false) {
  if (document.hidden && !fresh) return;
  const pill = $("#record-pill");
  try {
    const v = await api("GET", `/api/record/verify${fresh ? "?fresh=1" : ""}`);
    S.verified = v; pill.replaceChildren(icon(v.ok ? "yes" : "no"), v.ok ? "Record verified" : "Record does not check out"); pill.className = `chip ${v.ok ? "ok" : "bad"}`;
    renderRecordPop();
  }
  catch (e) { pill.replaceChildren(icon("no"), "Record cannot be read"); pill.className = "chip bad"; renderRecordPop(e.message); }
}
// The record button's popover: how many entries, whether they check out, when that was checked.
function renderRecordPop(error) {
  const v = S.verified;
  $("#record-pop").replaceChildren(h("h4", {}, "The record of every step"),
    h("p", { class: "small" }, error ? `It cannot be read: ${error}` : !v ? "Not checked yet."
      : v.ok ? `${v.entries} entries, each chained to the one before${v.anchored ? `, all ${v.anchored} matched against the second copy` : ""}. It checks out.`
      : `It does NOT check out: ${(v.problems ?? []).map((p) => p.problem).join("; ")}`),
    v?.checked_ts ? h("p", { class: "dim small" }, `Last checked ${when(v.checked_ts)}.`) : null,
    h("div", { class: "row" },
      h("button", { type: "button", class: "rec-check", onclick: () => checkRecord(true) }, "Check it all again"),
      h("button", { type: "button", class: "primary rec-open", onclick: () => { $("#record-pop").hidePopover(); go("record"); } }, "Open the record")));
}

const taskAct = (path, body, ok) => act(() => api("POST", `/api/tasks/${S.open}/${path}`, body ?? {}), ok);
const openProjectDialog = () => {
  $("#project-dialog").hidden = false;
  if (!picker) { picker = makePicker($("#project-picker"), (path) => { $("#project-path").value = path; checkProject(); }); picker.show("found"); }
  else picker.again();
};
$("#project-new").addEventListener("click", openProjectDialog);
$("#empty-add").addEventListener("click", openProjectDialog);
$("#project-cancel").addEventListener("click", () => ($("#project-dialog").hidden = true));
$("#project-add").addEventListener("click", checkProject);
$("#project-path").addEventListener("keydown", (e) => { if (e.key === "Enter") checkProject(); });
$("#pc-add").addEventListener("click", addProject);
$("#pc-again").addEventListener("click", () => { $("#project-path").value = S.checked?.path ?? $("#project-path").value; checkProject(); });
$("#pc-back").addEventListener("click", () => ($("#project-check").hidden = true));
// Letting an agent edit without asking is chosen for one task. The form never carries it over to the next one.
function newTask(projectId) {
  if ($("#task-dialog").hidden) $("#task-mode").selectedIndex = 0;
  if (projectId) $("#task-project").value = String(projectId);
  $("#task-dialog").hidden = false; $("#task-prompt").focus();
}
$("#task-new").addEventListener("click", () => newTask());
$("#tab-new").addEventListener("click", () => newTask());
// On a phone, what the tab bar has no room for is under More: finding a task, the record, the sandbox, settings.
function openMore() {
  $("#more-record").textContent = $("#record-pill").textContent;
  $("#more-wall").textContent = $("#agent-line").textContent;
  $("#more-find").value = ""; renderFound();
  $("#more").hidden = false;
}
function renderFound() {
  const q = $("#more-find").value.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  const tasks = S.state?.tasks ?? [];
  const hits = q ? tasks.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q)) : tasks.filter((t) => t.state !== "merged").slice(0, 5);
  $("#more-found").replaceChildren(...(hits.length ? hits.slice(0, 8).map((t) => h("button", { class: "mini", type: "button", "data-task": t.id, onclick: () => { $("#more").hidden = true; go(`task-${t.id}`); } },
    h("span", { class: `dot ${STAGE_DOT[stageOf(t)]}` }), h("span", { class: "t" }, `T${t.id} ${t.title}`), h("span", { class: "dim small" }, projectName(t.project_id))))
    : [h("div", { class: "empty-note" }, q ? `No task matches "${$("#more-find").value.trim()}".` : "No open tasks.")]));
}
$("#tab-more").addEventListener("click", openMore);
$("#more-find").addEventListener("input", renderFound);
$("#more-close").addEventListener("click", () => ($("#more").hidden = true));
$("#more-settings").addEventListener("click", () => { $("#more").hidden = true; openSettings(); });
$("#more-project").addEventListener("click", () => { $("#more").hidden = true; openProjectDialog(); });
$("#more").addEventListener("click", (e) => { if (e.target === $("#more")) $("#more").hidden = true; });
// On a phone a task's details are a sheet behind its Info button, so the conversation comes right after the title.
function infoSheet(open) { $("#task").classList.toggle("info-open", open); $("#t-info").setAttribute("aria-expanded", String(open)); }
$("#t-info").addEventListener("click", () => infoSheet(!$("#task").classList.contains("info-open")));
$("#details-close").addEventListener("click", () => infoSheet(false));
$("#task").addEventListener("click", (e) => { if (e.target === $("#task")) infoSheet(false); });
$("#no-tasks-new").addEventListener("click", () => newTask());
$("#task-cancel").addEventListener("click", () => ($("#task-dialog").hidden = true));
for (const b of $$("[data-view]")) b.addEventListener("click", () => go(b.dataset.view));
$("#cockpit-mode").addEventListener("click", (e) => {
  const mode = e.target?.dataset?.mode;
  if (!mode) return;
  for (const b of $("#cockpit-mode").children) b.classList.toggle("on", b.dataset.mode === mode);
  $("#view-cockpit").classList.toggle("board-only", mode === "board");
});
// Jump: a command menu under the box. Typing narrows a list of tasks (by number, title or project) and of things to
// do or go to; the arrow keys move in it, Enter takes the marked one, Escape closes it. With nothing typed it shows
// the open tasks, newest first, and every command.
const COMMANDS = [
  ["plus", "New task", "A prompt and a project", () => newTask(), () => !!S.state?.projects.length],
  ["plus", "Add a project", "A folder agents work in", () => openProjectDialog()],
  ["grid", "Cockpit", "What runs, what waits, what just happened", () => go("cockpit")],
  ["inbox", "Needs you", "Every agent that waits on you", () => go("needs")],
  ["check", "Tasks", "Every task, and the projects' check commands", () => go("tasks")],
  ["compass", "Decisions", "What agents decided, one-way ones first", () => go("decisions")],
  ["link", "Record", "Every step, and whether it checks out", () => go("record")],
  ["shield", "Sandbox", "Where agents run and what they reach", () => go("sandbox")],
  ["gear", "Settings", "Rules, network, agent, this browser", () => openSettings()],
  ["gear", "Run setup again", "The first-run steps", () => openSetup()],
];
const J = { at: 0, items: [] };
function jumpResults(raw) {
  const q = raw.trim().toLowerCase();
  const n = Number(/^t?(\d+)$/.exec(q)?.[1]);
  const all = S.state?.tasks ?? [];
  const tasks = (q ? all.filter((t) => t.id === n || `t${t.id} ${t.title} ${projectName(t.project_id)}`.toLowerCase().includes(q)) : all.filter((t) => !["merged", "discarded"].includes(t.state)))
    .sort((a, b) => (b.id === n) - (a.id === n) || (a.state === "merged") - (b.state === "merged") || b.id - a.id).slice(0, q ? 8 : 6);
  const cmds = COMMANDS.filter(([, words, help, , when]) => (when?.() ?? true) && (!q || `${words} ${help}`.toLowerCase().includes(q)));
  return [...tasks.map((t) => ({ task: t })), ...cmds.map((c) => ({ cmd: c }))];
}
function renderJump() {
  const input = $("#jump"), menu = $("#jump-menu");
  J.items = jumpResults(input.value);
  J.at = Math.max(0, Math.min(J.at, J.items.length - 1));
  const row = (it, i) => {
    const on = i === J.at;
    const attrs = { id: `jump-${i}`, role: "option", class: `jump-item ${on ? "on" : ""}`, "aria-selected": String(on), "data-task": it.task?.id ?? null, "data-command": it.cmd?.[1] ?? null,
      onmousedown: (e) => e.preventDefault(), onmousemove: () => { if (J.at !== i) { J.at = i; renderJump(); } }, onclick: () => runJump(i) };
    if (it.task) { const t = it.task; return h("div", attrs, h("span", { class: "k" }, `T${t.id}`), h("span", { class: "jt" }, h("b", {}, t.title), h("span", { class: "dim" }, projectName(t.project_id))), statePill(t)); }
    const [ic, words, help] = it.cmd;
    return h("div", attrs, h("span", { class: "k" }, icon(ic)), h("span", { class: "jt" }, h("b", {}, words), h("span", { class: "dim" }, help)), null);
  };
  const tasks = J.items.filter((x) => x.task), cmds = J.items.filter((x) => x.cmd);
  menu.replaceChildren(...(J.items.length ? [
    tasks.length ? h("div", { class: "jump-sec" }, input.value.trim() ? "Tasks" : "Open tasks") : null, ...tasks.map((it) => row(it, J.items.indexOf(it))),
    cmds.length ? h("div", { class: "jump-sec" }, "Go to or do") : null, ...cmds.map((it) => row(it, J.items.indexOf(it)))].filter(Boolean)
    : [h("div", { class: "jump-none" }, `No task or command matches "${input.value.trim()}".`)]));
  input.setAttribute("aria-activedescendant", J.items.length ? `jump-${J.at}` : "");
  $(`#jump-${J.at}`)?.scrollIntoView({ block: "nearest" });
}
function openJump() { $("#jump-menu").hidden = false; $("#jump").setAttribute("aria-expanded", "true"); renderJump(); }
function closeJump() { $("#jump-menu").hidden = true; $("#jump").setAttribute("aria-expanded", "false"); $("#jump").removeAttribute("aria-activedescendant"); }
function runJump(i) {
  const it = J.items[i];
  if (!it) return;
  closeJump(); $("#jump").value = ""; J.at = 0; $("#jump").blur();
  if (it.task) go(`task-${it.task.id}`); else it.cmd[3]();
}
$("#jump").addEventListener("focus", openJump);
$("#jump").addEventListener("input", () => { J.at = 0; openJump(); });
$("#jump").addEventListener("blur", closeJump);
$("#jump").addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    if ($("#jump-menu").hidden) return openJump();
    const n = J.items.length; if (!n) return;
    J.at = (J.at + (e.key === "ArrowDown" ? 1 : n - 1)) % n; renderJump();
  } else if (e.key === "Enter") { e.preventDefault(); runJump(J.at); }
  else if (e.key === "Escape") { e.stopPropagation(); if ($("#jump").value) { $("#jump").value = ""; J.at = 0; renderJump(); } else { closeJump(); $("#jump").blur(); } }
});
document.addEventListener("keydown", (e) => {
  if (e.key === "k" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); $("#jump").focus(); }
  if (e.key === "Escape") for (const o of $$(".overlay:not([hidden])")) if (o.id !== "consent" && o.id !== "setup") o.hidden = true;
});
window.addEventListener("hashchange", route);
$("#task-create").addEventListener("click", createTask);
$("#act-start").addEventListener("click", () => taskAct("start", {}, "The agent is starting in its sandbox."));
$("#act-stop").addEventListener("click", () => taskAct("stop", {}, "Stopped."));
$("#working-stop").addEventListener("click", () => $("#act-stop").click());
$("#act-retry").addEventListener("click", () => retryTurn(S.open));
$("#act-review").addEventListener("click", () => taskAct("review", {}, "A second agent is reviewing the change."));
// The commit the person looked at in the Changes tab goes along, or the one this page knows of when they did not look: a
// merge of anything else is refused.
const merge = (anyway) => taskAct("merge", { anyway, head: S.looked || S.view?.task.head_sha || undefined }, "Merged.");
$("#act-merge").addEventListener("click", () => merge(false));
$("#act-anyway").addEventListener("click", () => merge(true));
$("#act-check").addEventListener("click", () => taskAct("check", {}, "The check runs."));
$("#act-update").addEventListener("click", () => taskAct("update", {}, "Updating from the base branch."));
$("#act-discard").addEventListener("click", async () => {
  if (!window.confirm("Discard this task? Its worktree is removed. Its branch stays in the project.")) return;
  const r = await taskAct("discard", {}, "Task discarded.");
  if (r) { S.view = null; go("cockpit"); }
});
$("#record-all").addEventListener("change", () => { if (S.tab === "record") renderTab(); });
$("#toast-close").addEventListener("click", () => ($("#toast").hidden = true));
$("#fin-merge").addEventListener("click", () => $("#act-merge").click());
$("#fin-anyway").addEventListener("click", () => $("#act-anyway").click());
$("#fin-update").addEventListener("click", () => $("#act-update").click());
$("#fin-sendback").addEventListener("click", () => { $("#sendback-note").focus(); $("#sendback-note").scrollIntoView({ block: "center" }); });
$("#act-sendback").addEventListener("click", async () => { const r = await taskAct("sendback", { text: $("#sendback-note").value }, "Sent back to the author."); if (r) { $("#sendback-note").value = ""; showTab("session"); } });
// ------------------------------------------------------------------ the reply box
// One box: chips of what goes with the message, the words, and a bar of menus under them. The menus are filled from what
// the task's agent said it offers (its models, thinking levels and commands), kept by the server with the task. A
// message written while the agent works waits, and goes when that turn ends.
const CM = { attach: [], menu: null, hi: 0, items: [], filesAsked: 0, editing: null };
const WORKROOM_COMMANDS = [["review", "Ask a second agent to review the change", "#act-review"], ["finish", "Merge into the base branch, after a review", "#act-merge"],
  ["update", "Bring the task's branch up to date with the base branch", "#act-update"], ["stop", "Stop the agent's turn", "#act-stop"], ["start", "Start the agent", "#act-start"]];
const SLASH = Object.fromEntries(WORKROOM_COMMANDS.map(([n, , sel]) => [n, sel]));
const MODE_WORDS = { ask: ["Asks before edits", "Every change to a file waits for you"], "accept-edits": ["Edits go ahead", "Changes its copy freely; commands still follow your rules"],
  plan: ["Plan first", "Reads and proposes; changes no file until you switch"] };
const MODE_ICON = { ask: "◐", "accept-edits": "●", plan: "◇" };
const MODE_SHORT = { "Asks before edits": "Asks first", "Edits go ahead": "Edits go", "Plan first": "Plan" };
const MAX_ATTACH = 6;
const projectAgent = (projectId) => S.state?.projects.find((p) => p.id === projectId)?.agent ?? {};
// What the task's agent offers: its own last report, else the newest report of the same agent from another task.
function reportOf(task) {
  let own = null;
  try { own = task?.agent_report ? JSON.parse(task.agent_report) : null; } catch { /* an old row */ }
  return own ?? S.state?.agent_reports?.[projectAgent(task?.project_id).id ?? S.state?.agent?.id] ?? null;
}
// The models a menu offers. A model the agent calls "default" is the agent's default, shown once.
function modelsOf(report) { return (report?.models ?? []).filter((m) => m.value && m.value !== "default"); }
const modelName = (report, value) => modelsOf(report).find((m) => m.value === value)?.name ?? capital(value);
function effortsOf(report, model) {
  if (report?.efforts) return report.efforts.map((e) => [e.value, e.name ?? e.value]);
  const m = (report?.models ?? []).find((x) => x.value === (model || "default")) ?? (report?.models ?? [])[0];
  return (m?.efforts ?? []).map((e) => [e, capital(e)]);
}
function renderComposer() {
  const v = S.view; if (!v) return;
  const { task } = v;
  const rules = projectAgent(task.project_id).rules ?? S.state?.agent?.rules ?? {};
  const report = reportOf(task);
  const running = ["working", "reviewing"].includes(task.state);
  const steers = steersIn(task);
  const closed = ["merged", "discarded"].includes(task.state);
  const follow = $("#followup");
  follow.disabled = closed || task.state === "new";
  follow.placeholder = task.state === "new" ? "Start the agent first" : task.state === "merged" ? "This task is finished" : task.state === "discarded" ? "This task is discarded"
    : steers ? "Write now: it goes in when the agent's current step ends" : running ? "Write now: it waits, and goes when this turn ends" : `Reply to ${agentName("author")}, / for commands, @ for files`;
  // A phone shows the shorter words.
  const label = (btn, ico, main, sub, cls = "", short = "") => { btn.className = `cm-tb ${cls}${short ? " has-short" : ""}`; btn.replaceChildren(h("span", { "aria-hidden": "true" }, ico), h("span", { class: "lbl" }, main), short ? h("span", { class: "lbl-s" }, short) : "", sub ? h("span", { class: "sub" }, sub) : "", h("span", { "aria-hidden": "true" }, "▾")); };
  const mode = rules.edits === "deny" && task.mode === "accept-edits" ? "ask" : task.mode;
  const modeWords = rules.edits === "allow" && mode !== "plan" ? "Edits go ahead" : rules.edits === "deny" && mode !== "plan" ? "No edits" : MODE_WORDS[mode]?.[0] ?? mode;
  label($("#cm-mode"), MODE_ICON[mode] ?? "◐", modeWords, "", mode === "plan" ? "plan" : mode === "accept-edits" || rules.edits === "allow" ? "edits" : "", MODE_SHORT[modeWords] ?? "");
  $("#cm-mode").title = "How the agent works in this task. Your rules in Settings still win.";
  label($("#cm-model"), "", task.model ? modelName(report, task.model) : "Default model", task.effort ? `· ${task.effort}` : "", "", task.model ? "" : "Default");
  $("#cm-model").title = "The model and how hard it thinks, from the next turn";
  for (const b of ["#cm-mode", "#cm-model", "#cm-plus"]) { $(b).disabled = closed; $(b).setAttribute("aria-expanded", String(CM.menu === b.slice(4))); }
  $("#cm-plus").disabled = closed || task.state === "new";
  const typed = follow.value.trim() || CM.attach.length;
  $("#cm-stop").hidden = !running || !!typed;
  $("#followup-send").hidden = running && !typed;
  $("#followup-send").disabled = follow.disabled || !typed;
  $("#followup-send").classList.toggle("queue", running);
  $("#followup-send").title = steers ? "It goes in when the agent's current step ends" : running ? "Queue: it goes when this turn ends" : "Send";
  $("#cm-hint-run").replaceChildren(...(running ? [h("kbd", {}, "Esc"), " stop"] : []));
  renderContext(report, closed);
  renderQueue();
}
// Claude Code takes a message into the turn it is working on once its current step (a tool call) ends, as it does
// in a terminal; any other agent gets it when the turn ends.
function steersIn(task) {
  return task?.state === "working" && reportOf(task)?.protocol === "claude";
}
// Messages written while the agent works wait here, in the order they go: into Claude Code's running turn after its
// current step, else one each time a turn ends. Each can be sent now (another agent's turn stops first), changed in
// place, moved (its arrows, or by dragging) or removed.
function renderQueue() {
  const q = S.view?.queued ?? [];
  const running = ["working", "reviewing"].includes(S.view?.task.state);
  const steers = S.view && steersIn(S.view.task);
  const failed = S.view && turnFailed(S.view.task);
  const when = (x, i) => (x.now ? "goes now" : steers ? (i ? `goes in ${ordinal(i + 1)}` : "goes in after this step") : i ? `goes ${ordinal(i + 1)}` : running ? "goes when this turn ends" : failed ? "held: the last turn failed" : "waits");
  const move = (x, to) => taskAct(`queued/${x.id}/move`, { to }, null);
  const row = (x, i) => {
    if (CM.editing === x.id) {
      const box = h("textarea", { class: "q-text", rows: 2, "aria-label": "The waiting message" });
      box.value = x.text;
      const save = async () => { if (await taskAct(`queued/${x.id}/edit`, { text: box.value }, "Changed.")) { CM.editing = null; renderQueue(); } };
      box.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); save(); } if (e.key === "Escape") { e.stopPropagation(); CM.editing = null; renderQueue(); } });
      setTimeout(() => box.focus(), 0);
      return h("div", { class: "qi editing", "data-queued": x.id }, h("span", { class: "n" }, String(i + 1)), box,
        h("button", { type: "button", class: "q-save", onclick: save }, "Save"),
        h("button", { type: "button", class: "q-cancel", onclick: () => { CM.editing = null; renderQueue(); } }, "Cancel"));
    }
    const el = h("div", { class: "qi", "data-queued": x.id, draggable: q.length > 1 ? "true" : "false" },
      h("span", { class: "n", title: "Its place in the line" }, String(i + 1)),
      h("span", { class: "t", title: x.text }, `“${x.text}”${x.attachments?.length ? ` + ${plural(x.attachments.length, "attachment")}` : ""}`, h("small", {}, ` · ${when(x, i)}`)),
      q.length > 1 ? h("button", { type: "button", class: "q-up ic", "aria-label": "Move up", title: "Move up", disabled: i === 0, onclick: () => move(x, i - 1) }, "↑") : null,
      q.length > 1 ? h("button", { type: "button", class: "q-down ic", "aria-label": "Move down", title: "Move down", disabled: i === q.length - 1, onclick: () => move(x, i + 1) }, "↓") : null,
      h("button", { type: "button", class: "q-now", onclick: () => taskAct(`queued/${x.id}/now`, {}, steers ? "It goes in as soon as the agent's current step ends." : running ? "Stopping this turn; your message goes next." : "Sent.") }, "Send now"),
      h("button", { type: "button", class: "q-edit", onclick: () => { CM.editing = x.id; renderQueue(); } }, "Edit"),
      h("button", { type: "button", class: "q-drop ic", "aria-label": "Remove", title: "Remove: it is not sent", onclick: () => taskAct(`queued/${x.id}/drop`, {}, "Removed.") }, "✕"));
    el.addEventListener("dragstart", (e) => { e.dataTransfer.setData("text/x-workroom-queued", String(x.id)); el.classList.add("dragging"); });
    el.addEventListener("dragend", () => el.classList.remove("dragging"));
    el.addEventListener("dragover", (e) => { if (e.dataTransfer.types.includes("text/x-workroom-queued")) { e.preventDefault(); e.stopPropagation(); } });
    el.addEventListener("drop", (e) => {
      const id = Number(e.dataTransfer.getData("text/x-workroom-queued"));
      if (!id) return;
      e.preventDefault(); e.stopPropagation();
      if (id !== x.id) taskAct(`queued/${id}/move`, { to: i }, null);
    });
    return el;
  };
  const head = q.length > 1 ? [h("div", { class: "q-head dim small" }, steers ? `${q.length} waiting · they go in, in this order, when the agent's current step ends` : `${q.length} waiting · they go one at a time, in this order, as each turn ends`)] : [];
  $("#queue").replaceChildren(...head, ...q.map(row));
}
const ordinal = (n) => ["first", "second", "third", "fourth", "fifth"][n - 1] ?? `${n}th`;
function grow() { const f = $("#followup"); f.style.height = "auto"; f.style.height = `${Math.min(f.scrollHeight + 2, window.innerHeight * 0.4)}px`; if (S.view) renderComposer(); }

// ---- menus
function closeMenu() { CM.menu = null; CM.items = []; $("#cm-menu").hidden = true; $("#cm-menu").replaceChildren(); if (S.view) renderComposer(); }
function showMenu(kind, nodes, right = false) {
  CM.menu = kind; CM.hi = 0;
  const m = $("#cm-menu");
  m.className = `cm-menu${right ? " right" : ""}`; m.dataset.menu = kind;
  m.replaceChildren(...nodes); m.hidden = false;
  // The menu opens upward from the box: it is no taller than the room above the box, so on a short screen it does not
  // run off the top.
  m.style.maxHeight = `${Math.max(120, Math.min(460, Math.round($("#composer").getBoundingClientRect().top) - 12))}px`;
  CM.items = $$(".o:not(:disabled)", m);
  highlight(0);
  if (S.view) renderComposer();
}
function highlight(i) {
  if (!CM.items.length) return;
  CM.hi = (i + CM.items.length) % CM.items.length;
  CM.items.forEach((x, j) => x.classList.toggle("hi", j === CM.hi));
  CM.items[CM.hi].scrollIntoView({ block: "nearest" });
}
const opt = (ico, main, sub, right, onclick, attrs = {}) => h("button", { type: "button", class: "o", role: "option", onclick, ...attrs },
  ico != null ? h("span", { class: "ico" }, ico) : null, h("div", {}, main, sub ? h("small", {}, sub) : null), right ?? null);
async function setConfig(body, words) {
  closeMenu();
  const r = await act(() => api("POST", `/api/tasks/${S.open}/config`, body), words);
  if (r) { S.view = { ...S.view, ...r }; renderMeta(); }
}
function modelMenu() {
  const { task } = S.view;
  const report = reportOf(task);
  const agent = S.state?.projects.find((p) => p.id === task.project_id)?.agent?.kind ?? S.state?.agent?.kind ?? "the agent";
  const models = modelsOf(report);
  const efforts = effortsOf(report, task.model);
  const pick = (value) => setConfig({ model: value }, value ? `Model: ${modelName(report, value)}, from the next turn.` : "Model: the agent's default, from the next turn.");
  const nodes = [h("div", { class: "g" }, report ? `${agent}'s models · as it reported them` : `${agent} has not said which models it offers yet`),
    opt(null, "Agent's default", "Whatever the agent program is set to use", !task.model ? h("span", { class: "ck" }, "✓") : null, () => pick(""), { "data-model": "" }),
    ...models.map((m) => opt(null, m.name ?? m.value, m.description ?? "", task.model === m.value ? h("span", { class: "ck" }, "✓") : report?.model_now === m.value ? h("span", { class: "r" }, "in use") : null, () => pick(m.value), { "data-model": m.value }))];
  if (!models.length && !report) nodes.push(h("div", { class: "foot" }, "Workroom asks the agent when it starts; an agent that wants its sign-in first fills this at its first turn."));
  if (efforts.length) {
    nodes.push(h("hr"), h("div", { class: "g" }, "Thinking"),
      h("div", { class: "lv" }, h("button", { type: "button", class: task.effort ? "" : "on", "data-effort": "", onclick: () => setConfig({ effort: "" }, "Thinking: the agent's default, from the next turn.") }, "Default"),
        ...efforts.map(([value, name]) => h("button", { type: "button", class: task.effort === value ? "on" : "", "data-effort": value, onclick: () => setConfig({ effort: value }, `Thinking: ${name}, from the next turn.`) }, name))));
  }
  nodes.push(h("hr"), h("div", { class: "foot" }, "A change applies from the next turn. A new model reads the whole conversation again without the cache, so that turn costs more."),
    h("div", { class: "foot" }, `Agent: ${agent}. It is the project's; a project's settings choose another.`));
  showMenu("model", nodes, true);
}
// How full the conversation is, after the agent's last answer: a ring that turns orange from 60% and red from 80%,
// with the numbers beside it, and a menu that says them in words and offers the agent's /compact when it has one.
const kTokens = (n) => (n >= 1e6 ? `${(n / 1e6).toFixed(n % 1e6 ? 1 : 0)}M` : n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));
function contextOf(report) {
  const c = report?.context;
  if (!c || !Number.isFinite(c.used)) return null;
  const size = Number.isFinite(c.size) && c.size > 0 ? c.size : null;
  const pct = size ? Math.round((100 * c.used) / size) : null;
  // Claude Code counts against the point where it summarises the conversation by itself (compacts_at is about there).
  return { used: c.used, size, pct, compactsAt: c.compacts && Number.isFinite(c.compacts_at) ? c.compacts_at : null, level: pct == null ? "" : pct >= 80 ? "full" : pct >= 60 ? "warn" : "" };
}
function ring(pct) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 20 20"); svg.setAttribute("class", "ring"); svg.setAttribute("aria-hidden", "true");
  const arc = (cls, len) => {
    const c = document.createElementNS(NS, "circle");
    c.setAttribute("cx", "10"); c.setAttribute("cy", "10"); c.setAttribute("r", "8"); c.setAttribute("class", cls);
    c.setAttribute("pathLength", "100");
    if (len != null) c.setAttribute("stroke-dasharray", `${len} 100`);
    return c;
  };
  svg.append(arc("track"), arc("fill", Math.max(0, Math.min(100, pct ?? 0))));
  return svg;
}
function renderContext(report, closed) {
  const b = $("#cm-ctx");
  const c = contextOf(report);
  b.hidden = !c || closed;
  if (!c) return;
  b.className = `cm-tb ctx ${c.level}`;
  const words = c.size ? `${kTokens(c.used)} / ${kTokens(c.size)}` : `${kTokens(c.used)} tokens`;
  b.replaceChildren(ring(c.pct), h("span", { class: "lbl" }, words), c.pct != null ? h("span", { class: "pct" }, `${c.pct}%`) : "");
  b.title = c.size ? `The conversation holds about ${c.used.toLocaleString()} of ${c.size.toLocaleString()} tokens (${c.pct}%), after the agent's last answer`
    : `The conversation holds about ${c.used.toLocaleString()} tokens, after the agent's last answer`;
  b.setAttribute("aria-label", b.title);
  b.setAttribute("aria-expanded", String(CM.menu === "ctx"));
}
function contextMenu() {
  const report = reportOf(S.view.task);
  const c = contextOf(report);
  if (!c) return;
  const compact = report?.commands?.find((x) => x.name === "compact");
  const nodes = [h("div", { class: "g" }, "Context · after the agent's last answer"),
    h("div", { class: `ctx-big ${c.level}` }, c.size ? `${c.used.toLocaleString()} of ${c.size.toLocaleString()} tokens` : `${c.used.toLocaleString()} tokens`, c.pct != null ? h("b", {}, ` · ${c.pct}%`) : null),
    c.size ? h("div", { class: `ctx-bar ${c.level}` }, h("i", { "data-pct": String(Math.min(100, c.pct)) })) : null,
    h("div", { class: "foot" }, c.level === "full" ? "Nearly full: the agent will soon have to summarise the conversation, and may lose detail." : c.level === "warn" ? "Filling up: a summary now keeps what matters while there is room." : "Room to spare."),
    c.compactsAt ? h("div", { class: "foot" }, `The agent summarises it by itself at about ${c.compactsAt.toLocaleString()} tokens, so this counts up to its own limit, not the model's whole window.`) : null];
  if (compact) nodes.push(h("hr"), opt("⇲", "Compact the conversation", compact.description || "The agent summarises it to free room", null, () => { closeMenu(); $("#followup").value = "/compact"; sendFollowup(); }, { "data-compact": "" }));
  showMenu("ctx", nodes, true);
  for (const bar of $("#cm-menu").querySelectorAll(".ctx-bar i")) bar.style.width = `${bar.dataset.pct}%`;
}
function modeMenu() {
  const { task } = S.view;
  const rules = projectAgent(task.project_id).rules ?? S.state?.agent?.rules ?? {};
  const nodes = [h("div", { class: "g" }, "How the agent works · your rules in Settings still win"),
    ...["ask", "accept-edits", "plan"].map((m) => {
      const denied = m === "accept-edits" && rules.edits === "deny";
      const sub = denied ? "Your rules refuse every change to a file" : m === "ask" && rules.edits === "allow" ? "Your rules let edits go ahead anyway" : MODE_WORDS[m][1];
      return opt(MODE_ICON[m], MODE_WORDS[m][0], sub, task.mode === m ? h("span", { class: "ck" }, "✓") : null, () => setConfig({ mode: m }, `${MODE_WORDS[m][0]}, from the next turn.`), { disabled: denied, "data-mode": m });
    })];
  showMenu("mode", nodes);
}
function plusMenu() {
  const report = reportOf(S.view.task);
  showMenu("plus", [h("div", { class: "g" }, "Add to the message"),
    opt("⇪", "Attach files or images", report?.images === false ? "Text files; this agent does not take images" : "Text files and pictures go with this message; nothing is written to the work copy", null, () => { closeMenu(); $("#cm-file").click(); }),
    opt("@", "Point at a file in the work copy", "The agent is told where it is; nothing is copied", null, () => { closeMenu(); insertAtCaret("@"); onType(); }),
    h("div", { class: "foot" }, "You can also paste or drop a picture into the box.")]);
}
function slashMenu(word) {
  const report = reportOf(S.view.task);
  const w = word.toLowerCase();
  const ours = WORKROOM_COMMANDS.filter(([n, , sel]) => n.startsWith(w) && !$(sel)?.hidden);
  const theirs = (report?.commands ?? []).filter((c) => c.name.toLowerCase().includes(w)).sort((a, b) => a.name.toLowerCase().startsWith(w) === b.name.toLowerCase().startsWith(w) ? 0 : a.name.toLowerCase().startsWith(w) ? -1 : 1).slice(0, 40);
  if (!ours.length && !theirs.length) return closeMenu();
  showMenu("slash", [
    ...(ours.length ? [h("div", { class: "g" }, "Workroom"), ...ours.map(([n, d]) => opt("/", `/${n}`, d, null, () => pickSlash(n, true), { "data-cmd": n }))] : []),
    ...(theirs.length ? [ours.length ? h("hr") : null, h("div", { class: "g" }, `${projectAgent(S.view.task.project_id).kind ?? "The agent"} · as it reported them`),
      ...theirs.map((c) => opt("/", `/${c.name}`, [c.description, c.hint ? `(${c.hint})` : ""].filter(Boolean).join(" "), null, () => pickSlash(c.name, false), { "data-cmd": c.name }))] : [])]);
}
function pickSlash(name, ours) {
  closeMenu();
  const f = $("#followup");
  if (ours) { f.value = `/${name}`; sendFollowup(); return; }
  f.value = `/${name} `; f.focus(); f.setSelectionRange(f.value.length, f.value.length); grow();
}
async function atMenu(word) {
  const asked = ++CM.filesAsked;
  const r = await api("GET", `/api/tasks/${S.open}/files?q=${encodeURIComponent(word)}`).catch(() => null);
  if (asked !== CM.filesAsked || !atWord()) return;
  const files = r?.files ?? [];
  showMenu("at", [h("div", { class: "g" }, r?.why ? capital(r.why) : `Files in the work copy${word ? ` · “${word}”` : ""}`),
    ...(files.length ? files.map((f) => opt(f.path.endsWith("/") ? "▤" : (f.path.split(".").pop() ?? "").slice(0, 3), f.path, f.changed ? "changed in this task" : "", null, () => pickFile(f.path), { "data-path": f.path }))
      : [h("div", { class: "empty" }, "No file matches.")])]);
}
function pickFile(path) {
  const f = $("#followup");
  const before = f.value.slice(0, f.selectionStart).replace(/@([^\s@]*)$/, `@${path} `);
  f.value = before + f.value.slice(f.selectionStart);
  f.focus(); f.setSelectionRange(before.length, before.length);
  closeMenu(); grow();
}
const atWord = () => { const f = $("#followup"); return /(?:^|\s)@([^\s@]*)$/.exec(f.value.slice(0, f.selectionStart))?.[1] ?? null; };
function insertAtCaret(text) {
  const f = $("#followup");
  const at = f.selectionStart ?? f.value.length;
  const pad = at && !/\s$/.test(f.value.slice(0, at)) ? " " : "";
  f.value = f.value.slice(0, at) + pad + text + f.value.slice(at);
  f.focus(); f.setSelectionRange(at + pad.length + text.length, at + pad.length + text.length);
}
let typeTimer;
function onType() {
  grow();
  const f = $("#followup");
  const slash = /^\/(\S*)$/.exec(f.value.slice(0, f.selectionStart));
  if (slash) return slashMenu(slash[1]);
  const word = atWord();
  if (word !== null) { clearTimeout(typeTimer); typeTimer = setTimeout(() => atMenu(word), 120); return; }
  if (["slash", "at"].includes(CM.menu)) closeMenu();
}

// ---- attachments
function renderChips() {
  $("#cm-chips").hidden = !CM.attach.length;
  $("#cm-chips").replaceChildren(...CM.attach.map((a, i) => h("span", { class: "cm-chip", title: `${a.name} · ${Math.round(a.size / 1024)} KB` },
    a.url ? h("img", { src: a.url, alt: "" }) : h("span", { class: "ic" }, (a.name.split(".").pop() ?? "").slice(0, 3)),
    h("span", { class: "nm" }, a.name),
    h("button", { type: "button", "aria-label": `Take ${a.name} off the message`, onclick: () => { CM.attach.splice(i, 1); renderChips(); } }, "×"))));
  renderComposer();
}
// A picture is made smaller before it goes: models read nothing past about 1600 pixels, and the request stays small.
async function shrink(file) {
  const bitmap = await createImageBitmap(file);
  const scale = Math.min(1, 1568 / Math.max(bitmap.width, bitmap.height));
  if (scale === 1 && file.size < 900_000) return new Promise((ok) => { const r = new FileReader(); r.onload = () => ok(r.result); r.readAsDataURL(file); });
  const c = document.createElement("canvas");
  c.width = Math.round(bitmap.width * scale); c.height = Math.round(bitmap.height * scale);
  c.getContext("2d").drawImage(bitmap, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.85);
}
async function addFiles(list) {
  const report = reportOf(S.view?.task);
  for (const file of list) {
    if (CM.attach.length >= MAX_ATTACH) { toast(`A message takes at most ${MAX_ATTACH} files and images.`, true); break; }
    try {
      if (/^image\/(png|jpeg|gif|webp)$/.test(file.type)) {
        if (report?.images === false) { toast("This agent does not take images. Describe it in words, or attach a text file.", true); continue; }
        const url = await shrink(file);
        const data = url.split(",")[1] ?? "";
        if (data.length > 1_400_000) { toast(`${file.name} is too large, even made smaller.`, true); continue; }
        CM.attach.push({ name: file.name || "pasted-image.png", type: url.slice(5, url.indexOf(";")), data, url, size: data.length * 0.75 });
      } else {
        if (file.size > 200 * 1024) { toast(`${file.name} is larger than 200 KB. Point at it with @ if it is in the project.`, true); continue; }
        const text = await file.text();
        if (text.includes("\0")) { toast(`${file.name} is not a text file. Only text files and images can be attached.`, true); continue; }
        CM.attach.push({ name: file.name, text, size: file.size });
      }
    } catch (e) { toast(`${file.name} could not be read: ${e.message}`, true); }
  }
  renderChips();
}

// ---- sending
async function sendFollowup() {
  const f = $("#followup");
  const text = f.value;
  if (!text.trim() && !CM.attach.length) return;
  const slash = /^\/([\w:.-]+)\s*$/.exec(text.trim());
  if (slash && SLASH[slash[1]]) {
    const button = $(SLASH[slash[1]]);
    if (button.hidden || button.disabled) return toast(`/${slash[1]} cannot be used now.`, true);
    f.value = ""; grow(); return button.click();
  }
  const report = reportOf(S.view?.task);
  const word = /^\/([\w:.-]+)/.exec(text.trim())?.[1];
  if (word && report?.commands && !report.commands.some((c) => c.name === word))
    return toast(`There is no /${word}. Type / to see Workroom's commands and the agent's.`, true);
  const body = { text, attachments: CM.attach.length ? CM.attach.map((a) => (a.text != null ? { name: a.name, text: a.text } : { name: a.name, type: a.type, data: a.data })) : undefined };
  closeMenu();
  const r = await taskAct("prompt", body, null);
  if (!r) return;
  f.value = ""; CM.attach = []; renderChips(); grow();
  if (r.queued_now) toast(steersIn(S.view?.task ?? {}) ? "It goes in when the agent's current step ends." : "Queued: it goes when this turn ends.");
}
$("#followup-send").addEventListener("click", sendFollowup);
$("#cm-stop").addEventListener("click", () => $("#act-stop").click());
$("#followup").addEventListener("input", onType);
$("#followup").addEventListener("click", () => { if (["slash", "at"].includes(CM.menu)) onType(); });
$("#followup").addEventListener("keydown", (e) => {
  if (["slash", "at"].includes(CM.menu) && CM.items.length) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); return highlight(CM.hi + (e.key === "ArrowDown" ? 1 : -1)); }
    if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); return CM.items[CM.hi].click(); }
  }
  if (e.key === "Escape") {
    if (CM.menu) { e.preventDefault(); e.stopPropagation(); return closeMenu(); }
    if (!$("#cm-stop").hidden || ["working", "reviewing"].includes(S.view?.task.state)) { e.preventDefault(); return $("#act-stop").click(); }
  }
  // Enter sends and Shift+Enter starts a new line; on a touch screen Enter is a new line and the button sends.
  const touch = matchMedia("(pointer: coarse)").matches;
  if (e.key === "Enter" && !e.isComposing && ((e.ctrlKey || e.metaKey) || (!e.shiftKey && !touch))) { e.preventDefault(); sendFollowup(); }
});
$("#followup").addEventListener("paste", (e) => {
  const files = [...(e.clipboardData?.files ?? [])];
  if (files.length) { e.preventDefault(); addFiles(files); }
});
$("#composer").addEventListener("dragover", (e) => { if (e.dataTransfer?.types?.includes("Files")) { e.preventDefault(); $("#composer").classList.add("drop"); } });
$("#composer").addEventListener("dragleave", () => $("#composer").classList.remove("drop"));
$("#composer").addEventListener("drop", (e) => { $("#composer").classList.remove("drop"); if (e.dataTransfer?.files?.length) { e.preventDefault(); addFiles([...e.dataTransfer.files]); } });
$("#cm-file").addEventListener("change", (e) => { addFiles([...e.target.files]); e.target.value = ""; });
const toggle = (kind, open) => () => (CM.menu === kind ? closeMenu() : open());
$("#cm-model").addEventListener("click", toggle("model", modelMenu));
$("#cm-ctx").addEventListener("click", toggle("ctx", contextMenu));
$("#cm-mode").addEventListener("click", toggle("mode", modeMenu));
$("#cm-plus").addEventListener("click", toggle("plus", plusMenu));
// The path of the click as it was when it happened: a button's label is drawn again by its own click.
document.addEventListener("click", (e) => { if (CM.menu && !e.composedPath().some((n) => n.id === "composer")) closeMenu(); });
$("#tabs").addEventListener("click", (e) => { const tab = e.target?.dataset?.tab; if (tab) showTab(tab); });
fillPicker($("#task-model"), MODEL_OPTIONS, "");
fillPicker($("#su-model"), MODEL_OPTIONS, "");
$("#consent-accept").addEventListener("click", acceptConsent);
$("#settings-open").addEventListener("click", openSettings);
$("#settings-close").addEventListener("click", () => ($("#settings").hidden = true));
$("#ps-close").addEventListener("click", () => ($("#project-settings").hidden = true));
$("#task-project").addEventListener("change", () => { editsChoice(editsRuleOf($("#task-project").value)); modelChoice($("#task-project").value); });
$("#consent-later").addEventListener("click", () => ($("#consent").hidden = true));
$("#consent-open").addEventListener("click", () => loadConsent().then(showConsent).catch((e) => toast(e.message, true)));

// A consent that cannot be read stops no one from seeing their tasks: an agent's start asks for it again anyway.
await loadConsent(false).catch((e) => toast(`"Before you start" could not be read: ${e.message}`, true));
try {
  await loadState();
  S.lastEvent = S.state.last_event ?? 0;
  route();
} catch (e) { toast(`The program did not answer: ${e.message}`, true); }
// A first run (no project yet, setup not done or skipped in this browser) opens the setup steps.
if (S.state && !S.state.projects.length && !setupDone()) openSetup();
else if (S.consent && !S.consent.accepted) showConsent();
connect();
checkRecord(true);
setInterval(checkRecord, 20000);
document.addEventListener("visibilitychange", () => { if (!document.hidden) checkRecord(); });
