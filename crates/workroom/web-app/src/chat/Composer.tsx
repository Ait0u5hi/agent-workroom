// The task's reply box, on assistant-ui (the composer, its queue, Stop, / and @) with a Lexical input that turns
// @ files and / commands into chips, and the page's one menu (shadcn/ui's DropdownMenu, on Base UI) for the model,
// its thinking, the mode, + and context. @ also offers the person's other tasks: one picked goes as its summary, an
// attachment the server builds. The task view stays the
// source of truth: it hands this box a view of the task and the actions it may take, and draws the conversation.
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type ReactNode } from "react";
import {
  AssistantRuntimeProvider, AttachmentPrimitive, ComposerPrimitive, useAui, useAuiState, useExternalStoreRuntime,
  type AppendMessage, type AttachmentAdapter, type CompleteAttachment, type ExternalThreadQueueAdapter,
  type PendingAttachment, type ThreadMessageLike, type TriggerAdapter, type TriggerItem, unstable_useTriggerPopoverScopeContext as usePopover,
} from "@assistant-ui/react";
import { $isDirectiveNode, LexicalComposerInput } from "@assistant-ui/react-lexical";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { $dfs } from "@lexical/utils";
import { Brain, Check, ListTodo, Star } from "lucide-react";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import { StatePill } from "../task/pills";

// ---- what the page hands over
export type Choice = { value: string; name: string; sub?: string; on?: boolean; inUse?: boolean; disabled?: boolean; ico?: string };
export type Queued = { id: number; label: string; text: string; when: string };
// Another task the person can point at with @: its number, title, the project it is on, and the task as the state lists it.
export type PastTask = { id: number; title: string; project: string; task: unknown };
export type View = {
  taskId: number;
  disabled: boolean; plusDisabled: boolean; closed: boolean; running: boolean; steers: boolean;
  placeholder: string; sendTitle: string;
  mode: { ico: string; words: string; short: string; cls: string; title: string };
  modeMenu: { head: string; items: Choice[] };
  model: { main: string; sub: string; short: string; title: string };
  effort: null | { main: string; title: string };
  modelMenu: { head: string; items: Choice[]; note: string; efforts: Choice[]; foot: string[] };
  ctx: null | { cls: string; words: string; pct: string; title: string; head: string; big: string; bigPct: string; bar: number | null; level: string; foot: string[]; compact: string | null };
  plus: { attachSub: string };
  queue: { head: string; items: Queued[] };
  slash: { ours: { name: string; desc: string }[]; theirs: { name: string; desc: string }[]; theirsHead: string };
  images: boolean; maxAttach: number;
  // Words that came back from a turn stopped before it began: put into an empty box once.
  textBack: null | { n: number; text: string };
};
export type Bridge = {
  send(text: string, attachments: unknown[]): Promise<boolean>;
  stop(): void;
  queue(id: number, action: "now" | "drop" | "edit" | "move", body?: Record<string, unknown>): Promise<boolean>;
  config(body: Record<string, string>, words: string): void;
  files(q: string): Promise<{ files: { path: string; changed?: boolean }[]; why?: string } | null>;
  // The person's other tasks whose title holds the words, newest first; and one's summary, as the server builds it.
  tasks(q: string): PastTask[];
  summary(id: number): Promise<{ name: string; text: string } | null>;
  ours(name: string): void;
  // Whether one of Workroom's own commands can be used now (its button is shown).
  usable(name: string): boolean;
  toast(text: string, bad?: boolean): void;
};

// ---- attachments: text files go as text, pictures as base64 made no larger than models read. A past task's summary is
// a text file that names its task: the server builds the summary again from the task as the message is taken.
type Picked = { name: string; text?: string; type?: string; data?: string; url?: string; size: number; task?: number };
const picked = new WeakMap<File, Picked>();
const summaries = new WeakMap<File, number>();
async function shrink(file: File): Promise<string> {
  const bitmap = await createImageBitmap(file);
  const scale = Math.min(1, 1568 / Math.max(bitmap.width, bitmap.height));
  if (scale === 1 && file.size < 900_000) return new Promise((ok) => { const r = new FileReader(); r.onload = () => ok(String(r.result)); r.readAsDataURL(file); });
  const c = document.createElement("canvas");
  c.width = Math.round(bitmap.width * scale); c.height = Math.round(bitmap.height * scale);
  c.getContext("2d")!.drawImage(bitmap, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.85);
}
function attachments(view: () => View, bridge: Bridge): AttachmentAdapter {
  return {
    // Every file comes to `add`, which says what it refuses. assistant-ui reads "*" as any file; "*/*" matches no type
    // at all there (it takes "*" for a kind of file), so it refused every file before `add` saw it, and said nothing.
    accept: "*",
    async add({ file }) {
      const v = view();
      const refuse = (why: string): never => { bridge.toast(why, true); throw new Error(why); };
      if (/^image\/(png|jpeg|gif|webp)$/.test(file.type)) {
        if (!v.images) refuse("This agent does not take images. Describe it in words, or attach a text file.");
        const url = await shrink(file);
        const data = url.split(",")[1] ?? "";
        if (data.length > 1_400_000) refuse(`${file.name} is too large, even made smaller.`);
        picked.set(file, { name: file.name || "pasted-image.png", type: url.slice(5, url.indexOf(";")), data, url, size: data.length * 0.75 });
      } else {
        if (file.size > 200 * 1024) refuse(`${file.name} is larger than 200 KB. Point at it with @ if it is in the project.`);
        const text = await file.text();
        if (text.includes("\0")) refuse(`${file.name} is not a text file. Only text files and images can be attached.`);
        picked.set(file, { name: file.name, text, size: file.size, task: summaries.get(file) });
      }
      const p = picked.get(file)!;
      return { id: crypto.randomUUID(), type: p.url ? "image" : "document", name: p.name, contentType: file.type, file, status: { type: "requires-action", reason: "composer-send" } } satisfies PendingAttachment;
    },
    async remove() {},
    async send(a: PendingAttachment): Promise<CompleteAttachment> {
      const p = picked.get(a.file)!;
      return { ...a, status: { type: "complete" }, content: p.url ? [{ type: "image", image: p.url }] : [{ type: "text", text: p.text ?? "" }] };
    },
  };
}
// What Workroom's prompt route takes, from what the composer hands over.
function body(m: AppendMessage): [string, unknown[]] {
  const text = m.content.map((p) => (p.type === "text" ? p.text : "")).join("");
  const files = (m.attachments ?? []).map((a) => {
    const p = a.file ? picked.get(a.file) : undefined;
    if (p?.task != null) return { name: p.name, task: p.task };
    return p?.text != null ? { name: p.name, text: p.text } : { name: p?.name ?? a.name, type: p?.type, data: p?.data };
  });
  return [text, files];
}

// ---- / and @: chips in the input that go to the agent as plain "/name" and "@path"
const formatter = {
  serialize: (item: TriggerItem) => (item.type === "file" ? `@${item.id}` : item.type === "task" ? `@task:${item.id}` : `/${item.id}`),
  parse: (text: string) => {
    const out: ({ kind: "text"; text: string } | { kind: "mention"; type: string; label: string; id: string })[] = [];
    const re = /(^\/[\w:.-]+|(?<=^|\s)@[^\s@]+)/g;
    let at = 0;
    for (const m of text.matchAll(re)) {
      if (m.index! > at) out.push({ kind: "text", text: text.slice(at, m.index) });
      const file = m[0].startsWith("@");
      out.push({ kind: "mention", type: file ? "file" : "command", label: m[0], id: m[0].slice(1) });
      at = m.index! + m[0].length;
    }
    if (at < text.length) out.push({ kind: "text", text: text.slice(at) });
    return out;
  },
};
function Chip({ label }: { label: string }) { return <span className="cm-dir">{label}</span>; }
// A task picked under @ leaves no chip in the words: it goes as an attachment. This plugin of the input takes the chip
// the pick put there out again (by the task's number), where the cursor is.
type Unchip = { current: ((id: string) => void) | null };
function TaskUnchip({ to }: { to: Unchip }) {
  const [editor] = useLexicalComposerContext();
  useEffect(() => {
    to.current = (id) => editor.update(() => {
      for (const { node } of $dfs()) if ($isDirectiveNode(node) && node.getDirectiveItem().type === "task" && node.getDirectiveItem().id === id) node.remove();
    });
    return () => { to.current = null; };
  }, [editor, to]);
  return null;
}

// The bar's menus: one look with every other menu of the page (shadcn/ui's, on Base UI), opening above the box, on the
// popover's solid ground like the kit's Picker, so the conversation under it does not show through. Focus
// stays where it was when one closes, so the words being written keep it.
function Menu({ kind, trigger, children, open, setOpen, right, narrow }: { kind: string; trigger: ReactNode; children: ReactNode; open: string | null; setOpen: (k: string | null) => void; right?: boolean; narrow?: boolean }) {
  return (
    <DropdownMenu modal={false} open={open === kind} onOpenChange={(o) => setOpen(o ? kind : null)}>
      {trigger}
      <DropdownMenuContent id="cm-menu" data-menu={kind} side="top" align={right ? "end" : "start"} sideOffset={6} collisionPadding={8} finalFocus={false}
        className={cn("cm-menu bar-menu bg-popover max-h-[min(460px,var(--available-height))] p-1.5", narrow ? "w-[min(280px,calc(100vw-16px))]" : right ? "w-[min(340px,calc(100vw-16px))]" : "w-[min(420px,calc(100vw-16px))]")}>
        {children}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
// A heading, a note and a line between groups, as every menu of the page draws them.
const Head = ({ children }: { children: ReactNode }) => <div className="px-2 pt-1.5 pb-1 text-xs font-medium text-muted-foreground">{children}</div>;
const Foot = ({ children }: { children: ReactNode }) => <div className="px-2 pt-1.5 pb-1 text-xs text-muted-foreground">{children}</div>;
const ITEM = "items-start gap-2.5 px-2 py-2";
const Opt = ({ c, attr, onClick, star }: { c: Choice; attr: Record<string, string>; onClick: () => void; star?: ReactNode }) => (
  <DropdownMenuItem className={ITEM} disabled={c.disabled} onClick={onClick} {...attr}>
    {c.ico != null ? <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted font-mono text-xs text-muted-foreground" aria-hidden="true">{c.ico}</span> : null}
    <span className="min-w-0 flex-1"><span className="block truncate">{c.name}</span>{c.sub ? <span className="block text-xs text-muted-foreground">{c.sub}</span> : null}</span>
    {star}
    {c.on ? <Check className="mt-0.5 size-4 shrink-0 text-primary" aria-label="chosen" /> : c.inUse ? <span className="mt-0.5 shrink-0 text-xs text-muted-foreground">in use</span> : null}
  </DropdownMenuItem>
);

// Favourite models, kept in this browser: starred ones are listed first in the model menu.
const FAV_KEY = "workroom.models.favourite";
function readFavs(): string[] { try { const v = JSON.parse(localStorage.getItem(FAV_KEY) ?? "[]"); return Array.isArray(v) ? v.filter((x) => typeof x === "string") : []; } catch { return []; } }
function useFavs(): [string[], (value: string) => void] {
  const [favs, setFavs] = useState<string[]>(readFavs);
  const toggle = (value: string) => setFavs((now) => {
    const next = now.includes(value) ? now.filter((x) => x !== value) : [...now, value];
    try { localStorage.setItem(FAV_KEY, JSON.stringify(next)); } catch { /* private window: kept for this page only */ }
    return next;
  });
  return [favs, toggle];
}
// The star beside a model: pressed, it keeps the menu open and moves the model to the top.
function FavStar({ name, on, toggle }: { name: string; on: boolean; toggle: () => void }) {
  const stop = (e: { stopPropagation(): void; preventDefault(): void }) => { e.stopPropagation(); e.preventDefault(); };
  return (
    <span role="button" tabIndex={-1} data-star={on ? "on" : "off"} aria-pressed={on} aria-label={on ? `Take ${name} off favourites` : `Add ${name} to favourites`}
      title={on ? "Favourite: listed first. Press to take it off." : "Add to favourites: listed first"}
      className={cn("-my-1 grid size-7 shrink-0 place-items-center rounded-md transition-[color,opacity,background-color] duration-(--wb-dur-micro) hover:bg-foreground/10 motion-reduce:transition-none",
        on ? "text-primary" : "text-muted-foreground opacity-40 group-hover/dropdown-menu-item:opacity-100 group-data-highlighted/dropdown-menu-item:opacity-100")}
      onPointerDown={stop} onPointerUp={stop} onMouseUp={stop} onClick={(e) => { stop(e); toggle(); }}>
      <Star className={cn("size-4", on && "fill-current")} />
    </span>
  );
}
const Label = ({ ico, main, sub, short }: { ico?: string; main: string; sub?: string; short?: string }) => (
  <>{ico ? <span aria-hidden="true">{ico}</span> : null}<span className="lbl">{main}</span>{short ? <span className="lbl-s">{short}</span> : null}{sub ? <span className="sub">{sub}</span> : null}<span aria-hidden="true">▾</span></>
);
function Ring({ pct }: { pct: number | null }) {
  return (
    <svg viewBox="0 0 20 20" className="ctx-ring" aria-hidden="true">
      <circle cx="10" cy="10" r="8" className="track" pathLength={100} />
      <circle cx="10" cy="10" r="8" className="fill" pathLength={100} strokeDasharray={`${Math.max(0, Math.min(100, pct ?? 0))} 100`} />
    </svg>
  );
}

function QueueRow({ x, i, n, v, bridge }: { x: Queued; i: number; n: number; v: View; bridge: Bridge }) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(x.text);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { if (editing) box.current?.focus(); }, [editing]);
  const save = async () => { if (await bridge.queue(x.id, "edit", { text })) setEditing(false); };
  if (editing) return (
    <div className="qi editing" data-queued={x.id}>
      <span className="n">{i + 1}</span>
      <textarea ref={box} className="q-text" rows={2} aria-label="The waiting message" value={text} onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); save(); } if (e.key === "Escape") { e.stopPropagation(); setEditing(false); } }} />
      <button type="button" className="q-save" onClick={save}>Save</button>
      <button type="button" className="q-cancel" onClick={() => setEditing(false)}>Cancel</button>
    </div>
  );
  return (
    <div className="qi" data-queued={x.id} draggable={n > 1}
      onDragStart={(e) => e.dataTransfer.setData("text/x-workroom-queued", String(x.id))}
      onDragOver={(e) => { if (e.dataTransfer.types.includes("text/x-workroom-queued")) { e.preventDefault(); e.stopPropagation(); } }}
      onDrop={(e) => { const id = Number(e.dataTransfer.getData("text/x-workroom-queued")); if (!id) return; e.preventDefault(); e.stopPropagation(); if (id !== x.id) bridge.queue(id, "move", { to: i }); }}>
      <span className="n" title="Its place in the line">{i + 1}</span>
      <span className="t" title={x.text}>{x.label}<small> · {x.when}</small></span>
      {n > 1 ? <button type="button" className="q-up ic" aria-label="Move up" title="Move up" disabled={i === 0} onClick={() => bridge.queue(x.id, "move", { to: i - 1 })}>↑</button> : null}
      {n > 1 ? <button type="button" className="q-down ic" aria-label="Move down" title="Move down" disabled={i === n - 1} onClick={() => bridge.queue(x.id, "move", { to: i + 1 })}>↓</button> : null}
      <button type="button" className="q-now" onClick={() => bridge.queue(x.id, "now")}>Send now</button>
      <button type="button" className="q-edit" onClick={() => { setText(x.text); setEditing(true); }} disabled={v.closed}>Edit</button>
      <button type="button" className="q-drop ic" aria-label="Remove" title="Remove: it is not sent" onClick={() => bridge.queue(x.id, "drop")}>✕</button>
    </div>
  );
}

// A / or @ list: no taller than the room above the box, so on a short screen it does not run off the top.
// assistant-ui draws a closed list's children too (its behaviour lives there), so the list itself shows only when open.
// How many tasks a bare @ shows above the files: the newest, of every project.
const RECENT_TASKS = 5;

function Pop({ kind, head, children }: { kind: string; head?: ReactNode; children: ReactNode }) {
  const { open } = usePopover();
  return open ? <PopList kind={kind} head={head}>{children}</PopList> : null;
}
function PopList({ kind, head, children }: { kind: string; head?: ReactNode; children: ReactNode }) {
  const el = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const box = el.current?.closest(".composer");
    if (el.current && box) el.current.style.maxHeight = `${Math.max(120, Math.min(460, Math.round(box.getBoundingClientRect().top) - 12))}px`;
  });
  return <div ref={el} id="cm-menu" data-menu={kind} className="cm-menu trig">{head}{children}</div>;
}

function Box({ v, bridge, restore }: { v: View; bridge: Bridge; restore: { current: ((t: string) => void) | null } }) {
  const aui = useAui();
  restore.current = (t) => { if (aui.composer().getState().isEmpty) aui.composer().setText(t); };
  const backed = useRef(0);
  useEffect(() => {
    if (!v.textBack || v.textBack.n === backed.current) return;
    backed.current = v.textBack.n;
    if (aui.composer().getState().isEmpty) aui.composer().setText(v.textBack.text);
  }, [v.textBack, aui]);
  const [open, setOpen] = useState<string | null>(null);
  const empty = useAuiState((s) => s.composer.isEmpty);
  const attached = useAuiState((s) => s.composer.attachments.length > 0);
  const [files, setFiles] = useState<{ q: string; list: { path: string; changed?: boolean }[]; why?: string }>({ q: "\u0000", list: [] });
  const asked = useRef("\u0000");
  // The tasks the list shows now, by number, for the rows to draw them.
  const pastTasks = useRef(new Map<string, PastTask>());
  const fileAdapter: TriggerAdapter = useMemo(() => ({
    categories: () => [],
    categoryItems: () => [],
    search: (q: string) => {
      if (asked.current !== q) {
        asked.current = q;
        bridge.files(q).then((r) => { if (asked.current === q) setFiles({ q, list: r?.files ?? [], why: r?.why }); });
      }
      const found = files.list.map((f) => ({ id: f.path, type: "file", label: f.path, description: f.changed ? "changed in this task" : undefined }));
      // A message that takes no attachment now takes no task either. Tasks come first, above the files: a bare @ shows
      // the newest few, so a long list of files never hides them; words after the @ look through more.
      const all = v.plusDisabled ? [] : bridge.tasks(q);
      const tasks = q.trim() ? all : all.slice(0, RECENT_TASKS);
      pastTasks.current = new Map(tasks.map((t) => [String(t.id), t]));
      return [...tasks.map((t) => ({ id: String(t.id), type: "task", label: t.title, description: t.project })), ...found];
    },
  }), [files, bridge, v.plusDisabled]);
  // A task picked under @: its chip leaves the words, and its summary, as the server builds it, joins the attachments.
  const unchip: Unchip = useRef<((id: string) => void) | null>(null);
  const pickTask = async (it: TriggerItem) => {
    unchip.current?.(it.id);
    const s = await bridge.summary(Number(it.id));
    if (!s) return;
    if (aui.composer().getState().attachments.some((a) => a.name === s.name)) return;
    const file = new File([s.text], s.name, { type: "text/markdown" });
    summaries.set(file, Number(it.id));
    aui.composer().addAttachment(file).catch(() => { /* refused: the toast said why */ });
  };
  const cmdAdapter: TriggerAdapter = useMemo(() => ({
    categories: () => [],
    categoryItems: () => [],
    search: (q: string) => {
      const w = q.toLowerCase();
      const ours = v.slash.ours.filter((c) => c.name.startsWith(w) && bridge.usable(c.name)).map((c) => ({ id: c.name, type: "ours", label: `/${c.name}`, description: c.desc }));
      const theirs = v.slash.theirs.filter((c) => c.name.toLowerCase().includes(w))
        .sort((a, b) => Number(b.name.toLowerCase().startsWith(w)) - Number(a.name.toLowerCase().startsWith(w))).slice(0, 40)
        .map((c) => ({ id: c.name, type: "command", label: `/${c.name}`, description: c.desc }));
      return [...ours, ...theirs];
    },
  }), [v.slash, bridge]);
  const items = (list: readonly TriggerItem[], ico: (it: TriggerItem) => string, attr: string, from = 0) => list.map((it, i) => (
    <ComposerPrimitive.TriggerPopoverItem key={`${it.type}:${it.id}`} item={it} index={from + i} className="o" {...{ [attr]: it.id }}>
      <span className="ico">{ico(it)}</span><div>{it.label}{it.description ? <small>{it.description}</small> : null}</div>
    </ComposerPrimitive.TriggerPopoverItem>
  ));
  // A task under @: its title, then its project and where it stands, as the page's lists show them.
  const taskRows = (list: readonly TriggerItem[], from: number) => list.map((it, i) => {
    const t = pastTasks.current.get(it.id);
    return (
      <ComposerPrimitive.TriggerPopoverItem key={`task:${it.id}`} item={it} index={from + i} className="o" data-task={it.id}>
        <span className="ico"><ListTodo className="size-3.5" aria-hidden="true" /></span>
        <div className="min-w-0 flex-1">
          <span className="block truncate">{it.label}</span>
          <small className="flex min-w-0 items-center gap-1.5"><span className="truncate">{it.description}</span>{t ? <StatePill task={t.task} /> : null}</small>
        </div>
      </ComposerPrimitive.TriggerPopoverItem>
    );
  });
  const atList = (list: readonly TriggerItem[]) => {
    const found = list.filter((x) => x.type === "file"), tasks = list.filter((x) => x.type === "task");
    return (
      <>
        {tasks.length ? <><div className="g">{asked.current.trim() && asked.current !== "\u0000" ? "Tasks" : "Recent tasks"} · their summary goes with your message</div>{taskRows(tasks, 0)}<hr /></> : null}
        <div className="g">{files.why ? files.why : `Files in the work copy${files.q && files.q !== "\u0000" ? ` · “${files.q}”` : ""}`}</div>
        {found.length ? items(found, (it) => (it.id.endsWith("/") ? "▤" : (it.id.split(".").pop() ?? "").slice(0, 3)), "data-path", tasks.length) : <div className="empty">No file matches.</div>}
      </>
    );
  };
  const groups = (list: readonly TriggerItem[]) => {
    const ours = list.filter((x) => x.type === "ours"), theirs = list.filter((x) => x.type !== "ours");
    return (
      <>
        {ours.length ? <div className="g">Workroom</div> : null}
        {items(ours, () => "/", "data-cmd")}
        {theirs.length ? <>{ours.length ? <hr /> : null}<div className="g">{v.slash.theirsHead}</div></> : null}
        {items(theirs, () => "/", "data-cmd")}
      </>
    );
  };
  // Files to attach, from the file chooser or a paste, go through the composer's adapter, which refuses what the agent
  // cannot take (and says why in a toast). The chooser's field stays in the box, not in the + menu: a file chooser
  // takes the window's focus, the menu closes behind it, and a field inside the menu would go with it, and its files
  // with it.
  const picker = useRef<HTMLInputElement>(null);
  const take = (files: File[]) => { for (const f of files) aui.composer().addAttachment(f).catch(() => { /* refused: the toast said why */ }); };
  // A paste that holds files (a screenshot, a copied picture) attaches them; one of words alone is left to the input.
  const pasted = (e: ClipboardEvent) => {
    if (v.plusDisabled) return;
    const cd = e.clipboardData;
    const files = cd?.files?.length ? [...cd.files] : [...(cd?.items ?? [])].filter((i) => i.kind === "file").map((i) => i.getAsFile()).filter((f): f is File => !!f);
    if (!files.length) return;
    e.preventDefault(); e.stopPropagation();
    take(files);
  };
  const typed = !empty;
  const ctx = v.ctx;
  // The default first, then the starred models, then the rest, each in the order the agent gave.
  const [favs, toggleFav] = useFavs();
  const [dflt, ...rest] = v.modelMenu.items;
  const models = dflt ? [dflt, ...rest.filter((c) => favs.includes(c.value)), ...rest.filter((c) => !favs.includes(c.value))] : [];
  return (
    <ComposerPrimitive.Root className="cm-root" onPasteCapture={pasted}>
      <input ref={picker} id="cm-file" type="file" multiple hidden tabIndex={-1} aria-label="Files or images to attach"
        onChange={(e) => { const files = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; take(files); }} />
      <ComposerPrimitive.AttachmentDropzone className="cm-drop">
        <div id="queue" className="queue-list" aria-live="polite">
          {v.queue.items.length > 1 ? <div className="q-head dim small">{v.queue.head}</div> : null}
          {v.queue.items.map((x, i) => <QueueRow key={x.id} x={x} i={i} n={v.queue.items.length} v={v} bridge={bridge} />)}
        </div>
        <div id="cm-chips" className="cm-chips" hidden={!attached}>
            <ComposerPrimitive.Attachments>
              {({ attachment }) => (
                <AttachmentPrimitive.Root className="cm-chip" title={attachment.name} data-task={attachment.file ? summaries.get(attachment.file) : undefined}>
                  {attachment.file && picked.get(attachment.file)?.url ? <img src={picked.get(attachment.file)!.url} alt="" />
                    : attachment.file && summaries.has(attachment.file) ? <span className="ic" title="A task's summary"><ListTodo className="size-3.5" aria-hidden="true" /></span>
                    : <span className="ic">{(attachment.name.split(".").pop() ?? "").slice(0, 3)}</span>}
                  <span className="nm"><AttachmentPrimitive.Name /></span>
                  <AttachmentPrimitive.Remove aria-label={`Take ${attachment.name} off the message`}>×</AttachmentPrimitive.Remove>
                </AttachmentPrimitive.Root>
              )}
            </ComposerPrimitive.Attachments>
        </div>
        <ComposerPrimitive.TriggerPopoverRoot>
          <LexicalComposerInput id="followup" className="cm-input" aria-label="Message" placeholder={v.placeholder} formatter={formatter} directiveChip={Chip}
            submitMode={matchMedia("(pointer: coarse)").matches ? "ctrlEnter" : "enter"} cancelOnEscape><TaskUnchip to={unchip} /></LexicalComposerInput>
          <ComposerPrimitive.TriggerPopover char="/" adapter={cmdAdapter} className="cm-pop">
            <ComposerPrimitive.TriggerPopover.Action formatter={formatter} removeOnExecute={false}
              onExecute={(it) => { if (it.type === "ours") { aui.composer().setText(""); bridge.ours(it.id); } }} />
            <Pop kind="slash"><ComposerPrimitive.TriggerPopoverItems>{(list) => (list.length ? groups(list) : <div className="empty">No command matches.</div>)}</ComposerPrimitive.TriggerPopoverItems></Pop>
          </ComposerPrimitive.TriggerPopover>
          <ComposerPrimitive.TriggerPopover char="@" adapter={fileAdapter} className="cm-pop">
            <ComposerPrimitive.TriggerPopover.Directive formatter={formatter} onInserted={(it) => { if (it.type === "task") void pickTask(it); }} />
            <Pop kind="at">
              <ComposerPrimitive.TriggerPopoverItems>
                {(list) => (list.length ? atList(list) : <>{files.why ? <div className="g">{files.why}</div> : null}<div className="empty">No file or task matches.</div></>)}
              </ComposerPrimitive.TriggerPopoverItems>
            </Pop>
          </ComposerPrimitive.TriggerPopover>
        </ComposerPrimitive.TriggerPopoverRoot>
        <div className="cm-bar">
          <Menu kind="plus" open={open} setOpen={setOpen} trigger={
            <DropdownMenuTrigger id="cm-plus" className="cm-tb round" disabled={v.plusDisabled} aria-label="Attach a file or image, or point at a file" title="Attach or point at a file">+</DropdownMenuTrigger>}>
            <Head>Add to the message</Head>
            {/* It opens the box's own file chooser field (above), which stays when the menu closes. */}
            <DropdownMenuItem className={ITEM} data-attach="" onClick={() => picker.current?.click()}>
              <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted font-mono text-xs text-muted-foreground" aria-hidden="true">⇪</span>
              <span className="min-w-0 flex-1"><span className="block">Attach files or images</span><span className="block text-xs text-muted-foreground">{v.plus.attachSub}</span></span>
            </DropdownMenuItem>
            <Opt c={{ value: "at", ico: "@", name: "Point at a file in the work copy", sub: "The agent is told where it is; nothing is copied" }} attr={{ "data-point": "" }}
              onClick={() => { const t = aui.composer().getState().text; aui.composer().setText(`${t}${t && !/\s$/.test(t) ? " " : ""}@`); }} />
            <Foot>You can also paste or drop a picture into the box.</Foot>
          </Menu>
          <Menu kind="mode" open={open} setOpen={setOpen} trigger={
            <DropdownMenuTrigger id="cm-mode" className={`cm-tb ${v.mode.cls}${v.mode.short ? " has-short" : ""}`} disabled={v.closed} title={v.mode.title}><Label ico={v.mode.ico} main={v.mode.words} short={v.mode.short} /></DropdownMenuTrigger>}>
            <Head>{v.modeMenu.head}</Head>
            {v.modeMenu.items.map((c) => <Opt key={c.value} c={c} attr={{ "data-mode": c.value }} onClick={() => bridge.config({ mode: c.value }, `${c.name}, from the next turn.`)} />)}
          </Menu>
          <span className="grow" />
          {ctx ? (
            <Menu kind="ctx" right open={open} setOpen={setOpen} trigger={
              <DropdownMenuTrigger id="cm-ctx" className={`cm-tb ctx ${ctx.cls}`} disabled={v.closed} title={ctx.title} aria-label={ctx.title}><Ring pct={ctx.bar} /><span className="lbl">{ctx.words}</span>{ctx.pct ? <span className="pct">{ctx.pct}</span> : null}</DropdownMenuTrigger>}>
              <Head>{ctx.head}</Head>
              <div className={`ctx-big wb-num ${ctx.level}`}>{ctx.big}{ctx.bigPct ? <b>{ctx.bigPct}</b> : null}</div>
              {ctx.bar != null ? <div className={`ctx-bar ${ctx.level}`}><i style={{ width: `${Math.min(100, ctx.bar)}%` }} /></div> : null}
              {ctx.foot.map((f) => <Foot key={f}>{f}</Foot>)}
              {ctx.compact != null ? <><DropdownMenuSeparator /><Opt c={{ value: "compact", name: "Compact the conversation", sub: ctx.compact, ico: "⇲" }} attr={{ "data-compact": "" }} onClick={() => void bridge.send("/compact", [])} /></> : null}
            </Menu>
          ) : null}
          <Menu kind="model" right open={open} setOpen={setOpen} trigger={
            <DropdownMenuTrigger id="cm-model" className={`cm-tb${v.model.short ? " has-short" : ""}`} disabled={v.closed} title={v.model.title}><Label main={v.model.main} sub={v.model.sub} short={v.model.short} /></DropdownMenuTrigger>}>
            <Head>{v.modelMenu.head}</Head>
            {models.map((c) => <Opt key={c.value || "default"} c={c} attr={{ "data-model": c.value }}
              star={c.value ? <FavStar name={c.name} on={favs.includes(c.value)} toggle={() => toggleFav(c.value)} /> : undefined}
              onClick={() => bridge.config({ model: c.value }, c.value ? `Model: ${c.name}, from the next turn.` : "Model: the agent's default, from the next turn.")} />)}
            {v.modelMenu.note ? <Foot>{v.modelMenu.note}</Foot> : null}
            <DropdownMenuSeparator />
            {v.modelMenu.items.length > 2 ? <Foot>Star a model to keep it at the top of this list.</Foot> : null}
            {v.modelMenu.foot.map((f) => <Foot key={f}>{f}</Foot>)}
          </Menu>
          {v.effort ? (
            <Menu kind="effort" right narrow open={open} setOpen={setOpen} trigger={
              <DropdownMenuTrigger id="cm-effort" className="cm-tb effort" disabled={v.closed} title={v.effort.title} aria-label={v.effort.main}>
                <Brain className="size-3.5 shrink-0" aria-hidden="true" /><Label main={v.effort.main} /></DropdownMenuTrigger>}>
              <Head>Thinking · how hard the model works on each turn</Head>
              {v.modelMenu.efforts.map((e) => <Opt key={e.value || "default"} c={e} attr={{ "data-effort": e.value }}
                onClick={() => bridge.config({ effort: e.value }, e.value ? `Thinking: ${e.name}, from the next turn.` : "Thinking: the agent's default, from the next turn.")} />)}
              <DropdownMenuSeparator />
              <Foot>More thinking is slower and costs more. A change applies from the next turn.</Foot>
            </Menu>
          ) : null}
          {v.running && !typed
            ? <ComposerPrimitive.Cancel id="cm-stop" className="cm-send stop" aria-label="Stop the agent" title="Stop the agent (Esc)"><i /></ComposerPrimitive.Cancel>
            : <ComposerPrimitive.Send id="followup-send" className={`cm-send${v.running ? " queue" : ""}`} aria-label="Send" title={v.sendTitle} disabled={v.disabled || !typed}>↑</ComposerPrimitive.Send>}
        </div>
      </ComposerPrimitive.AttachmentDropzone>
    </ComposerPrimitive.Root>
  );
}

function App({ store, bridge }: { store: Store; bridge: Bridge }) {
  const [v, setV] = useState<View>(store.view!);
  useEffect(() => store.listen(setV), [store]);
  const vRef = useRef(v); vRef.current = v;
  // The box empties as a message goes; a message the page refused comes back into it, to be fixed and sent again.
  const restore = useRef<((t: string) => void) | null>(null);
  const send = async (m: AppendMessage) => { const [t, a] = body(m); if (!(await bridge.send(t, a))) { restore.current?.(t); throw new Error("not sent"); } };
  // Workroom keeps the waiting messages itself: a message sent while the agent works joins its queue there.
  const queue: ExternalThreadQueueAdapter = useMemo(() => {
    const items = v.queue.items.map((x) => ({ id: String(x.id), prompt: x.text, parts: [{ type: "text" as const, text: x.text }] }));
    return {
      items, steerItems: [],
      enqueue: (m) => { void send(m).catch(() => {}); },
      steer: (m) => { void send(m).catch(() => {}); },
      move: (id, p) => { if (p.lane === "steer") void bridge.queue(Number(id), "now"); },
      edit: (id, m) => { void bridge.queue(Number(id), "edit", { text: body(m)[0] }); },
      remove: (id) => { void bridge.queue(Number(id), "drop"); },
    };
  }, [v.queue]);
  const adapter = useMemo(() => attachments(() => vRef.current, bridge), [bridge]);
  const runtime = useExternalStoreRuntime({
    messages: NONE, isRunning: v.running, isDisabled: v.disabled, convertMessage: (m: ThreadMessageLike) => m,
    onNew: send, onCancel: async () => bridge.stop(), queue, adapters: { attachments: adapter },
  });
  return <AssistantRuntimeProvider runtime={runtime}><Box v={v} bridge={bridge} restore={restore} /></AssistantRuntimeProvider>;
}

// The conversation is drawn by the page; this box holds none of it.
const NONE: ThreadMessageLike[] = [];

class Store {
  view: View | null = null;
  private fns = new Set<(v: View) => void>();
  listen(fn: (v: View) => void) { this.fns.add(fn); return () => { this.fns.delete(fn); }; }
  set(v: View) { this.view = v; for (const fn of this.fns) fn(v); }
}


// The box as a part of a React page: the page hands it the view and the actions, and it keeps the rest. Give it a key
// of the task's id, so nothing typed for one task goes to another.
export function ChatBox({ view, bridge }: { view: View; bridge: Bridge }) {
  const store = useMemo(() => { const s = new Store(); s.view = view; return s; }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { store.set(view); }, [view, store]);
  return <App store={store} bridge={bridge} />;
}
