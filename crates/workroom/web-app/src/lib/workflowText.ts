// A workflow is its YAML file: the page changes the text, never a copy of its own. Each change here touches only the
// lines it is about, so the person's comments, blank lines and the spacing they lined up stay as they wrote them.
// What the text means is the program's to say (POST /api/orgs/ORG/workflows with "check"); the page keeps a model of
// the steps that each change here updates at once (`apply`), and the program's reading replaces it.
//
// The changes read the block form the docs write (`steps:` then `- id: ...`, `outcomes:` then `word: step`). A step
// or a list written in flow form (`{id: a}`, `outcomes: {a: b}`) is changed in the Text tab: `edit` says so.

export const CATEGORIES = ["backlog", "active", "waiting", "done", "stopped"] as const;

export type Step = {
  id: string; name: string; category: string; agent?: string; prompt?: string; access?: string; show?: string[];
  max_visits?: number; on_cap?: string; manual?: boolean; on?: Record<string, unknown[]>; outcomes?: Record<string, string>;
};
export type Edge = { from: string; to: string; word: string; kind: "outcome" | "move_to" | "on_cap" };
export type Model = { name: string; about: string; start: string; steps: Step[] };

export type Op =
  | { op: "top"; key: "name" | "about" | "start" | "id"; value: string }
  | { op: "key"; step: string; key: string; value: string | boolean | undefined }
  | { op: "add"; step: string; name: string; category: string }
  | { op: "remove"; step: string }
  | { op: "outcome"; step: string; word: string; to: string }
  | { op: "drop-outcome"; step: string; word: string }
  | { op: "rename-outcome"; step: string; word: string; to: string }
  | { op: "rename-step"; step: string; to: string }
  | { op: "action"; step: string; trigger: "enter" | "turn_end"; action: "start_agent" | "use_outcome"; on: boolean };

export class FlowForm extends Error {}

// The arrows of a model: outcomes, move_to actions and on_cap, as the program works them out.
export function edgesOf(steps: Step[]): Edge[] {
  const edges: Edge[] = [];
  for (const s of steps) {
    for (const [word, to] of Object.entries(s.outcomes ?? {})) edges.push({ from: s.id, to: String(to), word, kind: "outcome" });
    for (const list of Object.values(s.on ?? {})) {
      for (const a of Array.isArray(list) ? list : []) {
        const to = a && typeof a === "object" ? (a as Record<string, unknown>).move_to : undefined;
        if (typeof to === "string") edges.push({ from: s.id, to, word: "", kind: "move_to" });
      }
    }
    if (s.on_cap) edges.push({ from: s.id, to: s.on_cap, word: "", kind: "on_cap" });
  }
  return edges;
}

// What makes a step's agent work, as the program runs a workflow (docs/workflows.md, How a workflow runs): only a
// `start_agent` starts it, and only a `use_outcome` after its turn follows the word it reports. A step with an agent and
// neither does nothing when an item comes in. The panel turns these two on and off; any other list is the Text tab's.
export const STARTS = { trigger: "enter", action: "start_agent" } as const;
export const FOLLOWS = { trigger: "turn_end", action: "use_outcome" } as const;
const listOf = (s: Step, trigger: string): unknown[] => (Array.isArray(s.on?.[trigger]) ? s.on![trigger] : []);
export const has = (s: Step, a: { trigger: string; action: string }) => listOf(s, a.trigger).includes(a.action);
// The list is the one action or nothing, so a switch says all there is of it.
export const plain = (s: Step, a: { trigger: string; action: string }) => listOf(s, a.trigger).every((x) => x === a.action);
// The steps that name an agent or a prompt that nothing starts: an item that comes in waits there (the program's
// warning on the file says the same).
export const final = (s: Step) => s.category === "done" || s.category === "stopped";
export function idleSteps(steps: Step[]): Step[] {
  return steps.filter((s) => !final(s) && (!!s.agent || !!s.prompt) && !Object.values(s.on ?? {}).some((l) => Array.isArray(l) && l.includes("start_agent")));
}

// The same change on the model, so the graph follows at once.
export function apply(m: Model, o: Op): Model {
  const steps: Step[] = m.steps.map((s) => ({ ...s, outcomes: s.outcomes ? { ...s.outcomes } : undefined }));
  const at = (id: string) => steps.find((s) => s.id === id);
  switch (o.op) {
    case "top": return o.key === "id" ? m : { ...m, [o.key]: o.value };
    case "key": { const s = at(o.step); if (s) (s as Record<string, unknown>)[o.key] = o.value === "" ? undefined : o.value; break; }
    case "add": steps.push({ id: o.step, name: o.name, category: o.category }); return { ...m, steps, start: m.start || o.step };
    case "remove": {
      const left = steps.filter((s) => s.id !== o.step);
      const into = (a: unknown) => !!a && typeof a === "object" && (a as Record<string, unknown>).move_to === o.step;
      for (const s of left) {
        if (s.outcomes) for (const [w, to] of Object.entries(s.outcomes)) if (to === o.step) delete s.outcomes[w];
        if (s.on_cap === o.step) s.on_cap = undefined;
        // Its move_to actions go as the text's do, and a trigger left with none with them.
        if (s.on) {
          const on = Object.fromEntries(Object.entries(s.on)
            .map(([t, list]) => [t, Array.isArray(list) ? list.filter((a) => !into(a)) : list] as const)
            .filter(([t, list]) => !Array.isArray(list) || list.length > 0 || (s.on![t] as unknown[]).length === 0));
          s.on = Object.keys(on).length ? on : undefined;
        }
      }
      return { ...m, steps: left, start: m.start === o.step ? left[0]?.id ?? "" : m.start };
    }
    case "outcome": { const s = at(o.step); if (s) s.outcomes = { ...s.outcomes, [o.word]: o.to }; break; }
    case "drop-outcome": { const s = at(o.step); if (s?.outcomes) delete s.outcomes[o.word]; break; }
    case "rename-outcome": {
      const s = at(o.step);
      if (s?.outcomes) s.outcomes = Object.fromEntries(Object.entries(s.outcomes).map(([w, t]) => [w === o.word ? o.to : w, t]));
      break;
    }
    case "rename-step": {
      const was = o.step, to = (v: string) => (v === was ? o.to : v);
      for (const s of steps) {
        if (s.id === was) s.id = o.to;
        if (s.outcomes) s.outcomes = Object.fromEntries(Object.entries(s.outcomes).map(([w, t]) => [w, to(String(t))]));
        if (s.on_cap) s.on_cap = to(s.on_cap);
        if (s.on) {
          s.on = Object.fromEntries(Object.entries(s.on).map(([t, list]) => [t, Array.isArray(list) ? list.map((a) => {
            const mv = a && typeof a === "object" ? (a as Record<string, unknown>).move_to : undefined;
            return typeof mv === "string" ? { ...(a as object), move_to: to(mv) } : a;
          }) : list]));
        }
      }
      return { ...m, steps, start: to(m.start) };
    }
    case "action": {
      const s = at(o.step);
      if (!s) break;
      const list = listOf(s, o.trigger).filter((x) => x !== o.action);
      if (o.on) list.push(o.action);
      const on: Record<string, unknown[]> = { ...s.on };
      if (list.length) on[o.trigger] = list; else delete on[o.trigger];
      s.on = Object.keys(on).length ? on : undefined;
      break;
    }
  }
  return { ...m, steps };
}

// ------------------------------------------------------------------------------------------------------------
// The text, line by line.

const ind = (l: string) => l.length - l.trimStart().length;
const quiet = (l: string) => /^\s*(#.*)?$/.test(l); // blank, or only a comment
const pad = (n: number) => " ".repeat(n);
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\-]/g, "\\$&");

// "key: value  # comment" split so the value can be replaced and the rest kept.
type KV = { key: string; keyAt: number; valueAt: number; value: string; tail: string };
function kv(line: string, from: number): KV | null {
  const m = /^("(?:[^"\\]|\\.)*"|'[^']*'|[^\s:#'"{[\]},-][^:#]*?|-[^\s:#][^:#]*?):(\s+|$)/.exec(line.slice(from));
  if (!m) return null;
  const valueAt = from + m[0].length;
  const rest = line.slice(valueAt);
  let q = "", cut = rest.length;
  for (let i = 0; i < rest.length; i++) {
    const c = rest[i];
    if (q) { if (c === q && !(q === '"' && rest[i - 1] === "\\")) q = ""; }
    else if (c === '"' || c === "'") q = c;
    else if (c === "#" && (i === 0 || /\s/.test(rest[i - 1]))) { cut = i; break; }
  }
  const value = rest.slice(0, cut).trimEnd();
  return { key: unquote(m[1].trim()), keyAt: from, valueAt, value, tail: rest.slice(value.length) };
}
function unquote(v: string): string {
  if (v.startsWith('"')) { try { return JSON.parse(v); } catch { return v.slice(1, -1); } }
  if (v.startsWith("'")) return v.slice(1, -1).replace(/''/g, "'");
  return v;
}
// A value written so YAML 1.2 reads it back as the same text.
function scalar(v: string | number | boolean): string {
  if (typeof v !== "string") return String(v);
  const plain = /^[A-Za-z_./][\w ./()+'-]*$/.test(v) && !/\s$/.test(v) && !/^(true|false|null|~)$/i.test(v);
  return plain ? v : JSON.stringify(v);
}

type Entry = { key: string; line: number; end: number; kv: KV };
type Item = { start: number; end: number; keyIndent: number; id: string; keys: Map<string, Entry> };
type Block = { line: number; end: number; seqIndent: number; items: Item[] };

// The lines under a key at `indent`, from `line`: up to the next line that is not deeper.
function under(lines: string[], line: number, indent: number, limit: number): number {
  let e = line + 1;
  while (e < limit && (quiet(lines[e]) || ind(lines[e]) > indent)) e++;
  while (e > line + 1 && quiet(lines[e - 1])) e--;
  return e;
}

function stepsOf(lines: string[]): Block | null {
  const line = lines.findIndex((l) => /^steps:\s*(#.*)?$/.test(l));
  if (line < 0) return null;
  let end = line + 1;
  while (end < lines.length && (quiet(lines[end]) || ind(lines[end]) > 0 || /^-/.test(lines[end]))) end++;
  const first = lines.slice(line + 1, end).find((l) => !quiet(l));
  const seqIndent = first && /^\s*-(\s|$)/.test(first) ? ind(first) : 2;
  const starts: number[] = [];
  for (let i = line + 1; i < end; i++) if (!quiet(lines[i]) && ind(lines[i]) === seqIndent && /^\s*-(\s|$)/.test(lines[i])) starts.push(i);
  const items = starts.map((s, n) => {
    let e = n + 1 < starts.length ? starts[n + 1] : end;
    while (e > s + 1 && quiet(lines[e - 1])) e--;
    const dash = /^(\s*-\s+)/.exec(lines[s]);
    const keyIndent = dash ? dash[1].length : seqIndent + 2;
    const keys = new Map<string, Entry>();
    for (let i = s; i < e; i++) {
      if (i > s && (quiet(lines[i]) || ind(lines[i]) !== keyIndent)) continue;
      const k = kv(lines[i], keyIndent);
      if (k) keys.set(k.key, { key: k.key, line: i, end: under(lines, i, keyIndent, e), kv: k });
    }
    return { start: s, end: e, keyIndent, id: unquote(keys.get("id")?.kv.value ?? ""), keys };
  });
  return { line, end, seqIndent, items };
}

function item(lines: string[], id: string): Item {
  const it = stepsOf(lines)?.items.find((x) => x.id === id);
  if (!it) throw new FlowForm(`the step ${id} is not written in the form this view changes`);
  return it;
}

// The value of a key replaced, its comment kept. A key written with no value but a comment (`agent:  # later`) gets a
// space between the new value and the comment: `reviewer# later` would be read as one value.
function setValue(lines: string[], e: Entry, v: string) {
  const l = lines[e.line];
  const gap = e.kv.valueAt === l.length && !l.endsWith(" ") ? " " : "";
  const sep = e.kv.tail && !/^\s/.test(e.kv.tail) ? " " : "";
  lines.splice(e.line, e.end - e.line, l.slice(0, e.kv.valueAt) + gap + v + sep + e.kv.tail);
}

function setTopLine(lines: string[], key: string, v: string) {
  const i = lines.findIndex((l) => l.startsWith(`${key}:`));
  if (i >= 0) {
    const k = kv(lines[i], 0);
    if (!k) return;
    const end = under(lines, i, 0, lines.length);
    if (v === "" && key === "about") { lines.splice(i, end - i); return; }
    setValue(lines, { key, line: i, end, kv: k }, scalar(v));
    return;
  }
  if (v === "") return;
  const after = ["name", "id", "schema"].map((k) => lines.findIndex((l) => l.startsWith(`${k}:`))).find((x) => x >= 0) ?? -1;
  lines.splice(after + 1, 0, `${key}: ${scalar(v)}`);
}

// The entries of a block map under `e` (outcomes: word: step), each with its line.
function children(lines: string[], e: Entry): { indent: number; list: { key: string; line: number; kv: KV }[] } {
  const v = e.kv.value;
  if (v && v !== "{}") throw new FlowForm("outcomes written on one line are changed in the Text tab");
  const list: { key: string; line: number; kv: KV }[] = [];
  let indent = -1;
  for (let i = e.line + 1; i < e.end; i++) {
    if (quiet(lines[i])) continue;
    if (indent < 0) indent = ind(lines[i]);
    if (ind(lines[i]) !== indent) continue;
    const k = kv(lines[i], indent);
    if (k) list.push({ key: k.key, line: i, kv: k });
  }
  return { indent, list };
}

function lastContent(lines: string[], it: Item): number {
  let i = it.end - 1;
  while (i > it.start && quiet(lines[i])) i--;
  return i;
}

// One arrow into `id` taken away from the other steps; false when there is none left.
function dropArrowInto(lines: string[], id: string): boolean {
  const moveFlow = new RegExp(`\\{\\s*move_to:\\s*["']?${esc(id)}["']?\\s*\\}\\s*,?\\s*`);
  const moveBlock = new RegExp(`^\\s*-\\s*move_to:\\s*["']?${esc(id)}["']?\\s*(#.*)?$`);
  for (const x of stepsOf(lines)?.items ?? []) {
    const cap = x.keys.get("on_cap");
    if (cap && unquote(cap.kv.value) === id) { lines.splice(cap.line, cap.end - cap.line); return true; }
    const outs = x.keys.get("outcomes");
    if (outs && !outs.kv.value) {
      const c = children(lines, outs);
      const hit = c.list.find((k) => unquote(k.kv.value) === id);
      if (hit) { if (c.list.length === 1) lines.splice(outs.line, outs.end - outs.line); else lines.splice(hit.line, 1); return true; }
    }
    for (let i = x.start; i < x.end; i++) {
      if (moveFlow.test(lines[i])) {
        lines[i] = lines[i].replace(moveFlow, "").replace(/,\s*\]/, "]");
        if (/^\s*-\s*$/.test(lines[i])) dropAction(lines, i); // `- {move_to: x}`: the item is gone
        return true;
      }
      if (moveBlock.test(lines[i])) { dropAction(lines, i); return true; }
    }
  }
  return false;
}

// The line before `i` that it is written under: less deep, or as deep and not an item when `i` is an item
// (`turn_end:` then `- move_to: x` at the same depth is a list too).
function parentOf(lines: string[], i: number): number {
  const d = ind(lines[i]), item = /^\s*-(\s|$)/.test(lines[i]);
  for (let p = i - 1; p >= 0; p--) {
    if (quiet(lines[p])) continue;
    if (ind(lines[p]) < d || (item && ind(lines[p]) === d && !/^\s*-(\s|$)/.test(lines[p]))) return p;
  }
  return -1;
}
function hasChildren(lines: string[], p: number): boolean {
  for (let j = p + 1; j < lines.length; j++) {
    if (quiet(lines[j])) continue;
    return ind(lines[j]) > ind(lines[p]) || (ind(lines[j]) === ind(lines[p]) && /^\s*-(\s|$)/.test(lines[j]));
  }
  return false;
}
const TRIGGER_KEYS = ["on", "enter", "turn_end", "comment", "children_done", "unblocked"];

// An action of a step's `on:` list taken away. A trigger left with no action would read as null, which the program
// refuses (on.turn_end must be a list), so it goes too, and `on:` when it was the last.
function dropAction(lines: string[], i: number) {
  let p = parentOf(lines, i);
  lines.splice(i, 1);
  while (p >= 0) {
    const k = /^\s*-(\s|$)/.test(lines[p]) ? null : kv(lines[p], ind(lines[p]));
    if (!k || k.value !== "" || !TRIGGER_KEYS.includes(k.key) || hasChildren(lines, p)) return;
    const up = parentOf(lines, p);
    lines.splice(p, 1);
    p = up;
  }
}

// A step's id changed, and every place the file names it: `start`, outcomes, `on_cap` and `move_to`. Only for a step the
// file has not been saved with (the editor asks `renamable`): a saved id is what tasks, the record and the layout name.
function renameStep(lines: string[], was: string, to: string) {
  const it = item(lines, was);
  const id = it.keys.get("id")!;
  setValue(lines, id, scalar(to));
  const word = `["']?${esc(was)}["']?`;
  const moveFlow = new RegExp(`(\\{\\s*move_to:\\s*)${word}(\\s*\\})`, "g");
  const moveBlock = new RegExp(`^(\\s*-\\s*move_to:\\s*)${word}(\\s*(#.*)?)$`);
  for (const x of stepsOf(lines)?.items ?? []) {
    const cap = x.keys.get("on_cap");
    if (cap && unquote(cap.kv.value) === was) setValue(lines, cap, scalar(to));
    const outs = x.keys.get("outcomes");
    if (outs && !outs.kv.value) {
      for (const k of children(lines, outs).list) {
        if (unquote(k.kv.value) === was) setValue(lines, { key: k.key, line: k.line, end: k.line + 1, kv: k.kv }, scalar(to));
      }
    } else if (outs && outs.kv.value !== "{}" && new RegExp(`:\\s*${word}\\s*[,}]`).test(outs.kv.value)) {
      throw new FlowForm("outcomes written on one line are changed in the Text tab");
    }
    for (let i = x.start; i < x.end; i++) {
      lines[i] = lines[i].replace(moveFlow, `$1${scalar(to)}$2`).replace(moveBlock, `$1${scalar(to)}$2`);
    }
  }
  const start = lines.findIndex((l) => l.startsWith("start:"));
  if (start >= 0 && unquote(kv(lines[start], 0)?.value ?? "") === was) setTopLine(lines, "start", to);
}

// One of a step's actions (`start_agent` on enter, `use_outcome` on turn_end) written or taken away. A list in block
// form (`- start_agent`) or on one line (`[start_agent]`) is changed where it is; a trigger left with no action goes,
// and `on:` with its last trigger. A step with no `on:` gets one, above its outcomes, in the form the docs write.
function setAction(lines: string[], step: string, trigger: string, action: string, on: boolean) {
  const it = item(lines, step);
  const onE = it.keys.get("on");
  if (!onE) {
    if (!on) return;
    const outs = it.keys.get("outcomes");
    const at = outs ? outs.line : lastContent(lines, it) + 1;
    lines.splice(at, 0, `${pad(it.keyIndent)}on:`, `${pad(it.keyIndent + 2)}${trigger}: [${action}]`);
    return;
  }
  if (onE.kv.value && onE.kv.value !== "{}") throw new FlowForm("triggers written on one line are changed in the Text tab");
  if (onE.kv.value === "{}") {
    if (!on) return;
    lines[onE.line] = lines[onE.line].slice(0, onE.kv.valueAt).trimEnd() + onE.kv.tail.replace(/^\s*$/, "");
    lines.splice(onE.line + 1, 0, `${pad(it.keyIndent + 2)}${trigger}: [${action}]`);
    return;
  }
  let indent = -1;
  const list: { key: string; line: number; kv: KV }[] = [];
  for (let i = onE.line + 1; i < onE.end; i++) {
    if (quiet(lines[i])) continue;
    if (indent < 0) indent = ind(lines[i]);
    if (ind(lines[i]) !== indent) continue;
    const k = kv(lines[i], indent);
    if (k) list.push({ key: k.key, line: i, kv: k });
  }
  const hit = list.find((k) => k.key === trigger);
  if (!hit) {
    if (!on) return;
    // `enter` first, as the docs write it; another trigger after the ones there.
    const end = trigger === "enter" && list.length ? list[0].line : list.length ? under(lines, list[list.length - 1].line, indent, onE.end) : onE.line + 1;
    lines.splice(end, 0, `${pad(indent >= 0 ? indent : it.keyIndent + 2)}${trigger}: [${action}]`);
    return;
  }
  const v = hit.kv.value;
  if (v.startsWith("[")) {
    if (!v.endsWith("]") || /[{}[\]]/.test(v.slice(1, -1))) throw new FlowForm(`the actions of ${trigger} are changed in the Text tab`);
    const words = v.slice(1, -1).split(",").map((x) => x.trim()).filter(Boolean);
    const plainWords = words.map(unquote);
    if (on === plainWords.includes(action)) return;
    const next = on ? [...words, action] : words.filter((x) => unquote(x) !== action);
    if (next.length) { setValue(lines, { key: hit.key, line: hit.line, end: hit.line + 1, kv: hit.kv }, `[${next.join(", ")}]`); return; }
    // The trigger had only this action: it goes, and `on:` when it was the last.
    dropAction(lines, hit.line);
    return;
  }
  if (v) throw new FlowForm(`the actions of ${trigger} are changed in the Text tab`);
  // A block list under the trigger: `- start_agent`, one a line.
  // Its items are deeper than the trigger, or as deep and written as items (YAML takes both).
  let end = hit.line + 1;
  while (end < onE.end && (quiet(lines[end]) || ind(lines[end]) > indent || (ind(lines[end]) === indent && /^\s*-(\s|$)/.test(lines[end])))) end++;
  const items: number[] = [];
  for (let i = hit.line + 1; i < end; i++) if (!quiet(lines[i]) && /^\s*-(\s|$)/.test(lines[i]) && ind(lines[i]) <= indent + 2) items.push(i);
  const mine = items.find((i) => new RegExp(`^\\s*-\\s*["']?${esc(action)}["']?\\s*(#.*)?$`).test(lines[i]));
  if (on) {
    if (mine !== undefined) return;
    const last = items.length ? items[items.length - 1] : -1;
    const at = last >= 0 ? under(lines, last, ind(lines[last]), end) : hit.line + 1;
    const dash = last >= 0 ? ind(lines[last]) : indent + 2;
    lines.splice(at, 0, `${pad(dash)}- ${action}`);
    return;
  }
  if (mine !== undefined) dropAction(lines, mine);
}

function textOp(lines: string[], o: Op) {
  switch (o.op) {
    case "top": setTopLine(lines, o.key, o.value); return;
    case "key": {
      const it = item(lines, o.step);
      const e = it.keys.get(o.key);
      if (o.value === undefined || o.value === "") { if (e && e.line !== it.start) lines.splice(e.line, e.end - e.line); return; }
      if (e) { setValue(lines, e, scalar(o.value)); return; }
      const near = ["category", "name", "id"].map((k) => it.keys.get(k)).find(Boolean);
      lines.splice(near ? near.end : it.start + 1, 0, `${pad(it.keyIndent)}${o.key}: ${scalar(o.value)}`);
      return;
    }
    case "add": {
      const b = stepsOf(lines);
      const body = [`- id: ${scalar(o.step)}`, `  name: ${scalar(o.name)}`, `  category: ${o.category}`];
      if (!b) { while (lines.length && lines[lines.length - 1] === "") lines.pop(); lines.push("", "steps:", ...body.map((l) => pad(2) + l), ""); }
      else {
        let at = b.end;
        while (at > b.line + 1 && quiet(lines[at - 1])) at--;
        lines.splice(at, 0, ...(b.items.length ? [""] : []), ...body.map((l) => pad(b.seqIndent) + l));
      }
      if (!lines.some((l) => /^start:\s*\S/.test(l))) setTopLine(lines, "start", o.step);
      return;
    }
    case "remove": {
      const it = item(lines, o.step);
      let from = it.start;
      const to = lastContent(lines, it) + 1;
      if (from > 0 && lines[from - 1] === "" && (to >= lines.length || lines[to] === "" || ind(lines[to]) === 0)) from--;
      lines.splice(from, to - from);
      // The arrows into it go with it: outcomes, on_cap and move_to.
      for (let n = 0; n < 500 && dropArrowInto(lines, o.step); n++);
      const start = lines.findIndex((l) => l.startsWith("start:"));
      if (start >= 0 && unquote(kv(lines[start], 0)?.value ?? "") === o.step) {
        const first = stepsOf(lines)?.items[0]?.id;
        if (first) setTopLine(lines, "start", first);
      }
      return;
    }
    case "outcome": {
      const it = item(lines, o.step);
      const e = it.keys.get("outcomes");
      if (!e) { lines.splice(lastContent(lines, it) + 1, 0, `${pad(it.keyIndent)}outcomes:`, `${pad(it.keyIndent + 2)}${scalar(o.word)}: ${scalar(o.to)}`); return; }
      const c = children(lines, e);
      const hit = c.list.find((k) => k.key === o.word);
      if (hit) { setValue(lines, { key: hit.key, line: hit.line, end: hit.line + 1, kv: hit.kv }, scalar(o.to)); return; }
      if (e.kv.value === "{}") lines[e.line] = lines[e.line].slice(0, e.kv.valueAt).trimEnd() + e.kv.tail.replace(/^\s*$/, "");
      const at = c.list.length ? c.list[c.list.length - 1].line + 1 : e.line + 1;
      lines.splice(at, 0, `${pad(c.indent >= 0 ? c.indent : it.keyIndent + 2)}${scalar(o.word)}: ${scalar(o.to)}`);
      return;
    }
    case "drop-outcome": {
      const e = item(lines, o.step).keys.get("outcomes");
      if (!e) return;
      const c = children(lines, e);
      const hit = c.list.find((k) => k.key === o.word);
      if (!hit) return;
      if (c.list.length === 1) lines.splice(e.line, e.end - e.line); else lines.splice(hit.line, 1);
      return;
    }
    case "rename-step": renameStep(lines, o.step, o.to); return;
    case "action": setAction(lines, o.step, o.trigger, o.action, o.on); return;
    case "rename-outcome": {
      const e = item(lines, o.step).keys.get("outcomes");
      const hit = e && children(lines, e).list.find((k) => k.key === o.word);
      if (!hit) return;
      const l = lines[hit.line];
      lines[hit.line] = l.slice(0, hit.kv.keyAt) + scalar(o.to) + l.slice(l.indexOf(":", hit.kv.keyAt));
      return;
    }
  }
}

// The text with one change made. Throws FlowForm when the lines it is about are written in a form it does not change.
export function edit(text: string, o: Op): string {
  const lines = text.split("\n");
  textOp(lines, o);
  return lines.join("\n");
}

// A step's id follows its name while the file has not been saved with it and the id is still the one its old name
// gave (`new-step`, `new-step-2`): Add step names a box "New step", and the person names it after. Once saved, an id
// stays: tasks, the record, the layout and the address name a step by it.
export function renamable(step: Step, oldName: string, saved: string[]): boolean {
  if (saved.includes(step.id)) return false;
  const base = newId(oldName, []);
  const n = /-(\d+)$/.exec(step.id)?.[1];
  return step.id === base || (n !== undefined && Number(n) >= 2 && step.id === numbered(base, Number(n)));
}

// The longest word the workflow format takes for an id (MAX_WORD in workflows.rs).
export const MAX_WORD = 40;
// `base` with a number after it, cut first so the whole stays a word the format takes: as the program numbers a named
// agent's id (36 characters of the name, then `-2`, `-3`...).
export function numbered(base: string, n: number): string {
  const end = `-${n}`;
  return `${base.slice(0, MAX_WORD - end.length).replace(/-+$/, "")}${end}`;
}

// An id for a new step from its name: lower-case letters, digits and dashes, starting with a letter, not taken.
export function newId(name: string, taken: string[]): string {
  const base = name.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "-").replace(/^[^a-z]+|-+$/g, "").slice(0, MAX_WORD).replace(/-+$/, "") || "step";
  return freeWord(taken, base);
}

export function freeWord(taken: string[], base = "next"): string {
  let w = base;
  for (let n = 2; taken.includes(w); n++) w = numbered(base, n);
  return w;
}

// A new workflow's text: one step to start from, nothing else imposed.
export function blankText(id: string, name: string): string {
  return `schema: 1\nid: ${id}\nname: ${scalar(name)}\nstart: todo\n\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n`;
}

// Another workflow's text under a new id and name, with its comments. Its schedules are kept as comments: the program
// fires the schedules of every workflow file, so a copy that kept them would make each item twice.
const SCHEDULES_OFF = "# Copied from another workflow: its schedules are off here, so each fires once. To fire them from this one instead, take the # off here and remove them there.";
export function copyText(text: string, id: string, name: string): string {
  const lines = edit(edit(text, { op: "top", key: "id", value: id }), { op: "top", key: "name", value: name }).split("\n");
  const at = lines.findIndex((l) => /^schedules:/.test(l));
  if (at >= 0) {
    const end = topBlockEnd(lines, at);
    for (let i = at; i < end; i++) if (lines[i] !== "") lines[i] = `# ${lines[i]}`;
    lines.splice(at, 0, SCHEDULES_OFF);
  }
  return lines.join("\n");
}

// The check command the example's dialog starts from: a project's own, when it is one line. The example's step runs
// it as one line (POST .../examples/ID refuses a line break), and a text field shows a command of several lines as
// one, so such a command starts the field empty rather than as a line the program then refuses. A tab stays: the
// program takes it, as the shell does.
export function checkPrefill(command: string | undefined): string {
  const c = (command ?? "").trim();
  return /[\r\n]/.test(c) ? "" : c;
}

// Where the value of a key at the top of the file ends: the lines indented under it, a list written at the key's own
// column (`schedules:` then `- id: ...`, as stepsOf reads `steps:`), and a flow list or map (`schedules: [`) through
// its closing bracket, wherever that is.
function topBlockEnd(lines: string[], at: number): number {
  let e = at + 1;
  let depth = flowDepth(lines[at].slice(lines[at].indexOf(":") + 1));
  while (e < lines.length && depth > 0) depth += flowDepth(lines[e++]);
  while (e < lines.length && (quiet(lines[e]) || ind(lines[e]) > 0 || /^-(\s|$)/.test(lines[e]))) e++;
  while (e > at + 1 && quiet(lines[e - 1])) e--;
  return e;
}

// How many flow brackets (`[`, `{`) a line opens and leaves open, less those it closes: outside quotes and a comment.
function flowDepth(line: string): number {
  let depth = 0;
  let quote = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === "\\" && quote === '"') i++;
      else if (c === quote) quote = "";
    } else if (c === '"' || c === "'") quote = c;
    else if (c === "#" && (i === 0 || /\s/.test(line[i - 1]))) break;
    else if (c === "[" || c === "{") depth++;
    else if (c === "]" || c === "}") depth--;
  }
  return depth;
}

// A workflow id from a name, as the format takes it. `default` is never given: default.yaml is what every new task of
// the organization gets, in each project that names no workflow, so a workflow named Default made here would change
// what all of them get without a word. It becomes default-2; the default is made by naming the file so.
export const DEFAULT_ID = "default";
export function workflowId(name: string, taken: string[]): string {
  return newId(name, [...taken, "simple", DEFAULT_ID]);
}
