// What the agent waits on: a permission to use a tool, or a question for the person. One card a request.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { CHAT_WORDS } from "../lib/chats";
import { Markdown } from "../lib/Markdown";
import { useEffect, useRef, useState } from "react";
import { act, api } from "../lib/api";
import { agentName, capital, local, ordinal } from "../lib/words";
import { toast } from "../shell/toast";
import { ago, useNow } from "../lib/time";

const EDIT_TOOLS = ["Write", "Edit", "MultiEdit", "NotebookEdit"];
export const COMMAND_TOOLS = ["Bash", "acp:execute"];
const CHANGE_TOOLS = [...EDIT_TOOLS, "acp:edit", "acp:delete", "acp:move"];

// One answer a request: a second tap while the first is on its way sends nothing.
const answering = new Set<string | number>();
export async function answer(id: string | number, body: Record<string, unknown>) {
  if (answering.has(id)) return;
  answering.add(id);
  try { await act(() => api("POST", `/api/permissions/${id}/answer`, body)); } finally { setTimeout(() => answering.delete(id), 3000); }
}

// The answer a card sends; its buttons are off while it is on its way, and until the card goes.
export function useAnswer(id: string | number): [boolean, (body: Record<string, unknown>) => void] {
  const [busy, setBusy] = useState(false);
  return [busy, (body) => { setBusy(true); void answer(id, body).finally(() => setTimeout(() => setBusy(false), 3000)); }];
}

// What the agent wants, in a few words: the card's title, and what "always allow" lets it do.
function askTitle(p: any): [string, string] {
  if (COMMAND_TOOLS.includes(p.tool)) return ["wants to run a command", "run commands"];
  if (p.tool === "Write") return ["wants to write a file", "change files"];
  if (CHANGE_TOOLS.includes(p.tool)) return ["wants to change a file", "change files"];
  if (["WebFetch", "acp:fetch"].includes(p.tool)) return ["wants to read a web page", "read web pages"];
  if (p.tool === "WebSearch") return ["wants to search the web", "search the web"];
  const name = String(p.tool).replace(/^acp:/, "");
  return [`wants to use ${name}`, `use ${name}`];
}
const diffLines = (mark: "-" | "+", text: string) => text.split("\n").map((l) => `${mark} ${l}`);
const placesWords = (net: string[]) => net.map((x) => x.replace(/:443$/, "")).join(", ");
// Where the asking agent works and what it reaches, as the server made its sandbox: its own account's places (the
// task view's `network`, from its account, not what new work runs as), what a command it runs reaches (`commands`:
// Claude Code's command sandbox takes the network from its commands, another program's reach what it does), and a
// quick chat's scratch folder, or a team chat agent's (its chat is a quick chat), not a copy of a project. `network`
// null: the settings no longer offer what it runs as, and its sandbox is not made again, so nothing is said about it.
export type Place = { chat: boolean; room?: boolean; network: string[] | null; commands: string[] | null };
export const placeOf = (v: any, room = false): Place => ({ chat: !!v?.chat, room, network: Array.isArray(v?.network) ? v.network : null,
  commands: Array.isArray(v?.commands_network) ? v.commands_network : Array.isArray(v?.network) ? v.network : null });
const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));
// What a command reaches; when that is less than the agent itself reaches, the agent's own places are named too, so
// the card does not read as if the agent could not reach its model.
function reachWords(place: Place) {
  const { network: net, commands: cmd } = place;
  if (cmd === null) return "";
  if (!cmd.length) return net?.length ? `, with no network (only the agent itself reaches ${placesWords(net)})` : ", with no network";
  if (net && !sameList(net, cmd)) return `, and can reach only ${placesWords(cmd)} (the agent itself reaches ${placesWords(net)})`;
  return `, and can reach only ${placesWords(cmd)}`;
}
const workIn = (place: Place) => (place.room ? "in its own scratch folder in this team chat, not in a project"
  : place.chat ? "in this chat's own scratch folder, not in a project" : "on this task's own copy of the project");
const changesWhere = (place: Place) => (place.room ? "Only the agent's own scratch folder changes: a team chat has no project of yours to change."
  : place.chat ? "Only this chat's own scratch folder changes: a chat has no project of yours to change."
  : "Only this task's own copy of the project changes. Your project changes when you finish the task.");
// The turn a request came from only reads the work (`access: read` on its step when it started).
export const askedReading = (v: any, p: any) => !!(v?.turns ?? []).find((t: any) => t.id === p.turn_id)?.read_only;

// A command that writes files asks every time; one the agent's file tool makes shows as a diff and follows the rule
// for edits.
const WRITES = /<<-?\s*['"]?\w+|\bsed\s+(-\w*\s+)*-i|\btee\b|(^|[^<>&\d=-])>>?(?!\s*\/dev\/)\s*[\w./~-]|\.write(_text|_bytes)?\(|\bwriteFile(Sync)?\(/;
const commandOf = (p: any) => { const c = p.input?.command; return Array.isArray(c) ? c.join(" ") : String(c ?? ""); };
const writesFiles = (p: any) => COMMAND_TOOLS.includes(p.tool) && WRITES.test(commandOf(p));
function namedFiles(cmd: string) {
  const found = cmd.match(/(?:[\w.~-]+\/)*[\w-]+\.(?:rs|js|mjs|cjs|ts|tsx|jsx|py|rb|go|java|kt|swift|c|h|cc|cpp|hpp|cs|php|lua|luau|sh|toml|ya?ml|json|md|txt|html|css|scss|sql|csv|lock|cfg|ini|xml|svg)\b/g) ?? [];
  return [...new Set(found)].slice(0, 4);
}
const USE_EDIT = "Not as a shell command: make this change with your file edit tool (Edit or Write), and change files that way from now on. Every shell command waits for the person's answer; file edits follow their rule for edits and show as a diff.";
// The lines a card adds when the same turn keeps asking: that this is a new request (with its number), and what a
// file-writing command changes, with an answer that tells the agent to edit with its file tool instead.
export function AskNew({ p }: { p: any }) {
  const n = Number(p.asked_before ?? 0);
  return n > 0 ? <div className="ask-new">New request, the {ordinal(n + 1)} in this turn. Your answer to the last one went through.</div> : null;
}
export function AskWrites({ p, busy, ans }: { p: any; busy: boolean; ans: (body: Record<string, unknown>) => void }) {
  if (!writesFiles(p)) return null;
  const files = namedFiles(commandOf(p));
  return <div className="ask-writes">{files.length ? `This command changes ${files.join(", ")}. ` : "This command writes files. "}
    A command asks every time; an edit made with the agent's file tool shows as a diff and follows your rule for edits.{" "}
    <button className="link ask-use-edit" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: USE_EDIT })}>Ask it to use its edit tool</button></div>;
}

// One request, one card: what the agent wants and why (its own words, when it gave some), what exactly would run or
// change, and three answers. "Always allow…" opens the standing answers; "Say no, and why" opens a note for the agent.
export function PermissionCard({ p, projectName, speaker, place }: { p: any; projectName: string; speaker?: string | null; place: Place }) {
  const [open, setOpen] = useState<"" | "always" | "deny">("");
  const [note, setNote] = useState("");
  const [busy, ans] = useAnswer(p.id);
  // How long it has waited counts on while the card is up: nothing else redraws it while the turn waits on the person.
  useNow(1000);
  const noteRef = useRef<HTMLInputElement>(null);
  useEffect(() => { if (open === "deny") noteRef.current?.focus(); }, [open]);
  const i = p.input ?? {};
  const command = COMMAND_TOOLS.includes(p.tool);
  const lines: string[] = [];
  if (command && i.command) lines.push(`$ ${local(Array.isArray(i.command) ? i.command.join(" ") : i.command)}`);
  else if (i.file_path) {
    lines.push(local(i.file_path));
    if (typeof i.content === "string") lines.push("", i.content);
    // Every line of the old text and of the new one is marked, as a diff marks them, not only each one's first.
    if (typeof i.old_string === "string") lines.push("", ...diffLines("-", i.old_string), ...diffLines("+", String(i.new_string ?? "")));
  } else lines.push(JSON.stringify(i, null, 2));
  const [title] = askTitle(p);
  const why = command && i.description ? capital(i.description) : p.description && p.description !== p.tool ? p.description : "";
  const where = command ? `It runs in the sandbox, ${workIn(place)}${reachWords(place)}.`
    : CHANGE_TOOLS.includes(p.tool) ? changesWhere(place) : "";
  return (
    <div className="ask-card perm" data-perm={p.id}>
      <div className="head"><h4>{`${agentName("author", speaker)} ${title}`}</h4><span className="wait">{`waiting ${ago(p.asked_ts)}`}</span></div>
      <AskNew p={p} />
      {why ? <div className="ask-why">{why}</div> : null}
      <pre>{lines.join("\n")}</pre>
      <AskWrites p={p} busy={busy} ans={ans} />
      {where ? <div className="note">{where}</div> : null}
      <div className="row ask-buttons">
        <button className="primary perm-allow" type="button" disabled={busy} onClick={() => ans({ decision: "allow" })}>Allow</button>
        <button className="perm-more" type="button" disabled={busy} aria-expanded={open === "always"} onClick={() => setOpen(open === "always" ? "" : "always")}>Always allow…</button>
        <button className="danger perm-deny" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: "" })}>Deny</button>
        <span className="grow" />
        <button className="link perm-deny-note" type="button" disabled={busy} onClick={() => setOpen(open === "deny" ? "" : "deny")}>Say no, and why</button>
      </div>
      <AlwaysRow p={p} hidden={open !== "always"} projectName={projectName} speaker={speaker} busy={busy} ans={ans} />
      <div className="row deny-row" hidden={open !== "deny"}>
        <input ref={noteRef} type="text" className="perm-why" aria-label="What it should do instead" placeholder="What should it do instead? (optional)" value={note} onChange={(e) => setNote(e.target.value)} />
        <button className="danger perm-deny-send" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: note })}>Say no</button>
      </div>
      {/* An agent spoken to over ACP gets a no without words (the protocol has no place for them): they follow it. */}
      {open === "deny" && String(p.tool ?? "").startsWith("acp:")
        ? <div className="note perm-why-later">This agent hears only the no while it works. Your words go to it as your next message, when this turn ends.</div> : null}
    </div>
  );
}

// "Always allow", for the rest of this task or for every task of its project. On a command it holds for commands that
// start with the words in the box (the program and its subcommand, to begin with). A line of several commands
// (pipes, ;, &&, ||) goes ahead when each of its commands is allowed by its words or only reads: "cargo test" allows
// "cargo test 2>&1 | tail", never "cargo test; curl ...". A line with more than one command that does more than read,
// or one with a variable, a command inside it or output to a file, has no such words: its box starts empty.
function AlwaysRow({ p, hidden, projectName, speaker, busy, ans }: { p: any; hidden: boolean; projectName: string; speaker?: string | null; busy: boolean; ans: (body: Record<string, unknown>) => void }) {
  const [prefix, setPrefix] = useState<string>(p.prefix ?? "");
  const send = (scope: string, words: string) => ans({ decision: "allow_always", scope, ...(words ? { prefix: words } : {}) });
  const [, doing] = askTitle(p);
  if (!COMMAND_TOOLS.includes(p.tool)) {
    return <div className="always-row" hidden={hidden}>
      <div className="dim small">{`Let ${agentName("author", speaker)} ${doing} without asking:`}</div>
      <div className="row">
        <button className="perm-always" type="button" disabled={busy} onClick={() => send("task", "")}>In this task</button>
        <button className="perm-always-project" type="button" disabled={busy} onClick={() => send("project", "")}>{projectName === CHAT_WORDS ? "In every quick chat" : `In every task of ${projectName}`}</button>
      </div>
    </div>;
  }
  const none = !prefix.trim();
  return <div className="always-row" hidden={hidden}>
    {p.prefix ? (/[;&|]/.test(p.input?.command ?? "") ? <div className="dim small">A line of several commands goes ahead when each of them is allowed by its words or only reads.</div> : null)
      : <div className="dim small">No words cover this line alone. You can still allow the commands that start with some words:</div>}
    <label className="small">Commands that start with<input type="text" className="perm-prefix mono" value={prefix} onChange={(e) => setPrefix(e.target.value)} placeholder="e.g. cargo test" autoComplete="off" spellCheck={false}
      title="The words a command must start with. In a line of several commands, each must be allowed or only read; a line with $, ` or output to a file asks." /></label>
    <div className="row">
      <button className="perm-always" type="button" disabled={busy || none} onClick={() => send("task", prefix.trim())}>In this task</button>
      <button className="perm-always-project" type="button" disabled={busy || none} onClick={() => send("project", prefix.trim())}>{projectName === CHAT_WORDS ? "In every quick chat" : `In every task of ${projectName}`}</button>
      <button className="link perm-always-all" type="button" disabled={busy} title="Every command, whatever it is, for the rest of this task" onClick={() => send("task", "")}>or every command, in this task</button>
    </div>
  </div>;
}

// Plan mode's last step: the agent asks to start work on its plan (Claude Code's ExitPlanMode). The request carries
// the plan, the text of the file the agent wrote it in, so the person reads what they approve. A request without one
// (the agent could not write its plan, or an older program) says so instead of showing an empty request. In a turn that
// only reads the work (`access: read` on its step: `reads`) nothing can be carried out: the card says the agent goes on
// reading and reports, and approving switches nothing, as the server does.
export const PLAN_TOOL = "ExitPlanMode";
export const planOf = (p: any): string => (typeof p?.input?.plan === "string" ? p.input.plan.trim() : "");
const KEEP_PLANNING = "The person wants you to keep planning: change nothing yet.";
export function PlanCard({ p, place, reads = false }: { p: any; place: Place; reads?: boolean }) {
  const [open, setOpen] = useState(false);
  const [note, setNote] = useState("");
  const [busy, ans] = useAnswer(p.id);
  const noteRef = useRef<HTMLInputElement>(null);
  useEffect(() => { if (open) noteRef.current?.focus(); }, [open]);
  const plan = planOf(p);
  return (
    <div className="ask-card perm plan" data-perm={p.id}>
      <div className="head"><h4>{`${agentName("author")} wants to start work on this plan`}</h4><span className="wait">{`waiting ${ago(p.asked_ts)}`}</span></div>
      <AskNew p={p} />
      {plan ? <div className="say md-say plan-text"><Markdown text={plan} /></div>
        : <div className="ask-why plan-none">No plan text was sent with this request. Read what the agent said above before you let it start, or ask it for its plan.</div>}
      {reads
        ? <div className="note plan-reads">This step only reads the work, so the agent can read here and change no file: every change it tries is refused. Go on: it goes on in this turn, reading only, and reports what it found and what it would change. The task keeps its mode for the next step that changes the work. Keep planning: it hears what you write.</div>
        : <div className="note">Start work: the task leaves plan mode and the agent goes on in this turn. Each change it makes then follows your rules for edits. {changesWhere(place)} Keep planning: it changes nothing yet, and hears what you write.</div>}
      <div className="row ask-buttons">
        <button className="primary perm-allow plan-start" type="button" disabled={busy} onClick={() => ans({ decision: "allow" })}>{reads ? "Go on, reading only" : "Start work"}</button>
        <button className="plan-keep" type="button" disabled={busy} aria-expanded={open} onClick={() => setOpen(!open)}>Keep planning…</button>
      </div>
      <div className="row deny-row" hidden={!open}>
        <input ref={noteRef} type="text" className="perm-why" aria-label="What to change in the plan" placeholder="What should change in the plan? (optional)" value={note} onChange={(e) => setNote(e.target.value)} />
        <button className="danger perm-deny plan-keep-send" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: note.trim() ? `${KEEP_PLANNING} ${note.trim()}` : KEEP_PLANNING })}>Keep planning</button>
      </div>
    </div>
  );
}

// One question with one answer to pick: a tap on an option is the answer, sent at once. Several questions, or several
// answers to pick, are sent together with Send answer. Words of the person's own always go with Send.
export function QuestionCard({ p }: { p: any }) {
  const questions: any[] = p.input?.questions ?? [];
  const oneClick = questions.length === 1 && !questions[0].multiSelect;
  const [chosen, setChosen] = useState<Record<string, string[]>>(() => Object.fromEntries(questions.map((q) => [q.question, []])));
  const [own, setOwn] = useState<Record<string, string>>({});
  const [busy, ans] = useAnswer(p.id);
  const pick = (q: any, label: string) => {
    const list = chosen[q.question] ?? [];
    const next = q.multiSelect ? (list.includes(label) ? list.filter((x) => x !== label) : [...list, label]) : [label];
    setChosen({ ...chosen, [q.question]: next });
    if (oneClick && !(own[q.question] ?? "").trim()) ans({ decision: "allow", answers: { [q.question]: label } });
  };
  const send = () => {
    const answers: Record<string, string> = {};
    for (const q of questions) {
      const all = [...(chosen[q.question] ?? []), (own[q.question] ?? "").trim()].filter(Boolean);
      if (!all.length) return toast("Pick an answer or write one first.", true);
      answers[q.question] = all.join(", ");
    }
    ans({ decision: "allow", answers });
  };
  return (
    <div className="ask-card perm question" data-perm={p.id}>
      <div className="dim small">{oneClick ? "The agent asks you. Pick an answer, or write your own and send it." : "The agent asks you"}</div>
      {questions.map((q) => (
        <div key={q.question}>
          <h4>{q.question}</h4>
          <div className="row">
            {(q.options ?? []).map((o: any) => {
              const on = (chosen[q.question] ?? []).includes(o.label);
              return <button key={o.label} className={`q-option${on ? " on" : ""}`} type="button" title={o.description ?? ""} data-label={o.label} aria-pressed={on} disabled={busy} onClick={() => pick(q, o.label)}>
                {o.label}{o.description && o.description !== o.label ? <span className="q-help">{o.description}</span> : null}</button>;
            })}
            <input type="text" className="q-own" aria-label="Your own answer" placeholder="Or answer in your own words" value={own[q.question] ?? ""} onChange={(e) => setOwn({ ...own, [q.question]: e.target.value })} />
          </div>
        </div>
      ))}
      <div className="row spaced">
        <button className="primary q-send" type="button" disabled={busy} onClick={send}>Send answer</button>
        <button className="danger perm-deny" type="button" disabled={busy} onClick={() => ans({ decision: "deny", message: "The person did not answer the question." })}>Decline</button>
      </div>
    </div>
  );
}

// The card for one request that waits for the person, by what the agent asks: a question, to start work on its
// plan, or to use a tool. The task's chat and a team chat show the same cards.
// `v` is the view of the task that asks.
// `room`: the card is shown in a team chat, where the asking agent works in a scratch folder of its own.
export function AskCard({ p, v, projectName, speaker, room = false }: { p: any; v: any; projectName: string; speaker?: string | null; room?: boolean }) {
  if (p.tool === "AskUserQuestion") return <QuestionCard p={p} />;
  if (p.tool === PLAN_TOOL) return <PlanCard p={p} place={placeOf(v, room)} reads={askedReading(v, p)} />;
  return <PermissionCard p={p} projectName={projectName} speaker={speaker} place={placeOf(v, room)} />;
}
