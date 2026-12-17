// Agents, each framed as a person of the organization open in the side column: who it is, how it thinks, what it can
// use, and how it works on its own. An agent is a Markdown file with a short header in the organization's `agents/`
// folder; this page and a text editor change the same file. Below them, the agent programs of this machine with their
// sign-in, which stays each program's own: the page shows the command to run in a terminal on this machine.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle, Bot, Brain, Check, CircleDashed, Copy, Globe, KeyRound, MessageSquarePlus, Plus, RotateCw, Shield, Terminal, Trash2, Wrench, X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Sheet, SheetContent, SheetDescription, SheetTitle } from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { AgentAvatar } from "@/components/workbench/agent-avatar";
import { restEnds } from "./accounts-shared";
import { useConfirm } from "@/components/workbench/confirm";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { logAction } from "@/components/workbench/log";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { useOrgPlace } from "../lib/org";
import { queryClient } from "../lib/query";
import { go, place } from "../lib/route";
import { toast } from "../shell/toast";
import { newTask } from "../views/NewTask";
import { Page } from "./Page";

type Agent = {
  id: string; ok: boolean; file?: string; problem?: string;
  name: string; about: string; kind: string; account: string; model: string; effort: string; mode: string; tools: string[]; instructions: string;
  // What it may do with messages between agents (docs/messages.md); "" is both. Absent where Workroom has no such key yet.
  messages?: string;
};
type Draft = Omit<Agent, "ok" | "file" | "problem" | "id"> & { id?: string };
const BLANK: Draft = { name: "", about: "", kind: "claude", account: "", model: "", effort: "", mode: "", tools: [], instructions: "", messages: "" };
const draftOf = (a: Agent): Draft => ({ id: a.id, name: a.name, about: a.about ?? "", kind: a.kind, account: a.account ?? "", model: a.model ?? "",
  effort: a.effort ?? "", mode: a.mode ?? "", tools: a.tools ?? [], instructions: a.instructions ?? "", messages: a.messages === "both" ? "" : a.messages ?? "" });
const same = (a: Draft, b: Draft) => JSON.stringify({ ...a, tools: [...a.tools].sort() }) === JSON.stringify({ ...b, tools: [...b.tools].sort() });

const MODES: PickOption[] = [
  { value: "", label: "Asks first", description: "Each change and command waits for your answer, as your rules say" },
  { value: "accept-edits", label: "Edits without asking", description: "Changes files in its own copy without asking; commands still ask" },
  { value: "plan", label: "Plans first", description: "Says what it would do before it changes anything" },
];
// What an agent may do with messages between agents; it only narrows what Settings allows every agent.
const MESSAGES: PickOption[] = [
  { value: "", label: "Sends and is messaged", description: "It may message other items’ agents, and they may message it" },
  { value: "send", label: "Sends only", description: "It may message others; no agent messages it, and it cannot ask for an answer" },
  { value: "receive", label: "Is messaged only", description: "Other agents may message it; it sends none" },
  { value: "off", label: "No messages", description: "It is given no message tools" },
];
const MODE_WORDS: Record<string, string> = { "": "Asks first", ask: "Asks first", "accept-edits": "Edits without asking", plan: "Plans first" };
const EFFORTS = ["low", "medium", "high", "xhigh", "max"];

// ------------------------------------------------------------------ what the page reads

// The built-in organization's agents keep the key they have always had; New task reads each project's own (below).
const agentsKey = (org: string) => (org === "default" ? ["named-agents"] : ["org-agents", org]);
function useAgents(org: string) {
  return useQuery<any>({ queryKey: agentsKey(org), refetchOnMount: "always",
    queryFn: () => api("GET", org === "default" ? "/api/agents" : `/api/orgs/${org}/agents`) });
}
const usePrograms = () => useQuery<any>({ queryKey: ["agent-programs"], staleTime: 60_000, queryFn: () => api("GET", "/api/agent-programs") });
const useAccounts = () => useQuery<any>({ queryKey: ["accounts"], staleTime: 10_000, queryFn: () => api("GET", "/api/accounts") });
const useTools = () => useQuery<any>({ queryKey: ["mcp"], staleTime: 10_000, queryFn: () => api("GET", "/api/mcp") });
const useBudgets = () => useQuery<any>({ queryKey: ["budgets"], staleTime: 10_000, queryFn: () => api("GET", "/api/budgets") });

// Everything that shows an agent is read again; the page waits for its own list before it shows the saved agent.
const again = (org: string) => {
  const mine = queryClient.invalidateQueries({ queryKey: agentsKey(org) });
  // New task's list for a project of any organization starts with the same word, so it is read again too.
  if (org !== "default") void queryClient.invalidateQueries({ queryKey: ["named-agents"] });
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  void queryClient.invalidateQueries({ queryKey: ["mcp"] });
  return mine;
};

// The account an agent runs as: the one its file names, or its program's own login (the account named by the kind).
const accountOf = (a: { kind: string; account: string }, accounts: any[]) => accounts.find((x) => x.id === (a.account || a.kind));
const kindName = (kind: string, kinds: any[]) => kinds.find((k) => k.kind === kind)?.name ?? kind;

type Ready = { tone: "ok" | "warn" | "bad" | "quiet"; words: string; why: string };
function readyOf(a: { kind: string; account: string }, accounts: any[] | undefined): Ready | null {
  if (!accounts) return null;
  const acct = accountOf(a, accounts);
  if (!acct) return { tone: "quiet", words: "Account not known", why: "This machine's settings do not list the account it runs as." };
  if (!acct.found) return { tone: "bad", words: "Not installed", why: `${acct.kind_name} is not installed on this machine.` };
  if (acct.resting_until) return { tone: "warn", words: `Resting until ${restEnds(acct.resting_until)}`, why: "Its account reached its usage limit. No turn starts on it until then." };
  if (acct.key && !acct.key.usable) return { tone: "warn", words: "No key", why: acct.key.why ?? "Its account has no API key set yet: set one on Accounts." };
  if (acct.signed_in === "yes") return { tone: "ok", words: "Ready", why: `${acct.label} is signed in.` };
  if (acct.signed_in === "none") return { tone: "ok", words: "Ready", why: `${acct.label} needs no sign-in.` };
  if (acct.signed_in === "no") return { tone: "warn", words: "Not signed in", why: `Sign it in: ${acct.sign_in_command}` };
  return { tone: "quiet", words: "Sign-in not known", why: acct.sign_in_unknown_why ?? "The program cannot say; a turn says if its sign-in does not work." };
}
function ReadyChip({ r, className }: { r: Ready | null; className?: string }) {
  if (!r) return <span role="status" aria-busy="true" className={cn("h-5 w-16 animate-pulse rounded-full bg-muted", className)}><span className="sr-only">Asking whether it is signed in…</span></span>;
  const Ic = r.tone === "ok" ? Check : r.tone === "quiet" ? CircleDashed : AlertTriangle;
  return (
    <span title={r.why} className={cn("ag-ready inline-flex flex-none items-center gap-1 rounded-full px-2 py-0.5 text-xs font-semibold whitespace-nowrap",
      r.tone === "ok" && "bg-wb-s-green-bg text-wb-s-green", r.tone === "warn" && "bg-wb-s-amber-bg text-wb-s-amber",
      r.tone === "bad" && "bg-destructive/10 text-destructive", r.tone === "quiet" && "bg-muted font-medium text-muted-foreground", className)}>
      <Ic className="size-3" aria-hidden />{r.words}
    </span>
  );
}

// ------------------------------------------------------------------ the list

// A task started as an agent goes in a project of the agent's organization: the first one, as the list has them.
function projectOf(st: any, org: string): number | undefined {
  return st?.projects?.find((p: any) => p.kind !== "chats" && (p.org ?? "default") === org)?.id;
}
const noProject = (org: string, orgName: string) => org === "default" ? "Add a project first" : `Put a project in ${orgName} first`;

function AgentCard({ a, kinds, accounts, selected, canStart, project, onOpen, delay }: {
  a: Agent; kinds: any[]; accounts: any[] | undefined; selected: boolean; canStart: string | null; project: number | undefined; onOpen: () => void; delay: number;
}) {
  if (!a.ok) {
    return (
      <div data-agent={a.id} style={{ animationDelay: `${delay}ms` }}
        className={cn("ag-card wb-enter flex min-w-0 items-center gap-3 rounded-2xl border border-destructive/30 bg-card p-3 pr-4", selected && "ring-2 ring-ring")}>
        <button type="button" className="ag-open flex min-w-0 flex-1 items-center gap-3 rounded-xl text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={onOpen}>
          <span className="grid size-10 flex-none place-items-center rounded-full bg-destructive/10 text-destructive"><AlertTriangle className="size-4" /></span>
          <span className="min-w-0 flex-1">
            <span className="block truncate font-semibold">{a.id}</span>
            <span className="block truncate text-xs text-muted-foreground">{a.problem}</span>
          </span>
        </button>
        <span className="inline-flex flex-none rounded-full bg-destructive/10 px-2 py-0.5 text-xs font-semibold text-destructive">Can’t be used</span>
      </div>
    );
  }
  const acct = accounts ? accountOf(a, accounts) : undefined;
  const runsOn = [kindName(a.kind, kinds), a.account ? acct?.label ?? a.account : null, a.model || null].filter(Boolean).join(" · ");
  return (
    <div data-agent={a.id} style={{ animationDelay: `${delay}ms` }}
      className={cn("ag-card wb-enter wb-hover-lift group flex min-w-0 items-center gap-3 rounded-2xl border bg-card p-3 pr-2", selected ? "border-primary/50 bg-primary/5" : "wb-lift")}>
      <button type="button" aria-label={`Open ${a.name}`} className="ag-open flex min-w-0 flex-1 items-center gap-3 rounded-xl text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={onOpen}>
        <AgentAvatar name={a.name} className="size-10 text-xs" />
        <span className="min-w-0 flex-1">
          <span className="flex min-w-0 items-center gap-2">
            <span className="ag-title truncate font-semibold">{a.name}</span>
          </span>
          <span className="block truncate text-xs text-muted-foreground">{a.about || "No line yet on what it is for"}</span>
          <span className="block truncate font-mono text-[11px] text-muted-foreground">{runsOn}</span>
        </span>
      </button>
      <div className="flex flex-none flex-col items-end gap-1.5">
        <ReadyChip r={readyOf(a, accounts)} />
        <Button variant="ghost" size="icon-sm" className="ag-task wb-press rounded-full" disabled={!!canStart}
          title={canStart ?? `A new task, started as ${a.name}`} aria-label={`New task as ${a.name}`}
          onClick={() => { logAction("agent.task", { id: a.id }); newTask(project, undefined, a.id); }}>
          <MessageSquarePlus />
        </Button>
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ one agent

function Section({ title, hint, icon: Ic, children, id }: { title: string; hint: string; icon: typeof Bot; children: ReactNode; id: string }) {
  return (
    <section id={id} aria-labelledby={`${id}-h`} className="flex flex-col gap-2">
      <div className="flex items-center gap-2 px-1">
        <Ic className="size-4 text-muted-foreground" aria-hidden />
        <h3 id={`${id}-h`} className="text-balance font-display text-base font-bold tracking-tight">{title}</h3>
      </div>
      <p className="px-1 text-xs text-muted-foreground">{hint}</p>
      <div className="flex flex-col divide-y rounded-2xl border bg-background/60">{children}</div>
    </section>
  );
}
function Row({ label, htmlFor, help, children }: { label: string; htmlFor?: string; help?: ReactNode; children: ReactNode }) {
  return (
    <div className="grid gap-1.5 px-4 py-3 min-[900px]:grid-cols-[9rem_minmax(0,1fr)] min-[900px]:items-start min-[900px]:gap-4">
      {htmlFor ? <Label htmlFor={htmlFor} className="pt-2 text-sm font-semibold">{label}</Label> : <span className="pt-2 text-sm font-semibold">{label}</span>}
      <div className="flex min-w-0 flex-col gap-1.5">{children}{help ? <p className="text-xs text-muted-foreground">{help}</p> : null}</div>
    </div>
  );
}
function Fact({ icon: Ic, children }: { icon: typeof Bot; children: ReactNode }) {
  return <li className="flex min-w-0 items-start gap-2 text-sm"><Ic className="mt-0.5 size-4 flex-none text-muted-foreground" aria-hidden /><span className="min-w-0 break-words">{children}</span></li>;
}

function money(b: any) {
  const n = Number(b.limit);
  const amount = b.measure === "usd" ? `$${n.toFixed(2)}` : b.measure === "tokens" ? `${n.toLocaleString()} tokens` : `${n.toLocaleString()} turns`;
  const per = { day: "a day", week: "a week", month: "a month", total: "in all" }[b.period as string] ?? b.period;
  return `${amount} ${per}`;
}

function AgentPanel({ org, orgName, start, kinds, messagesKnown, onClose, onSaved }: {
  org: string; orgName: string; start: Agent | null; kinds: any[]; messagesKnown: boolean; onClose: () => void; onSaved: (id: string) => void;
}) {
  const st = useAppState();
  const programs: any[] = usePrograms().data?.agents ?? [];
  const accountsQ = useAccounts();
  const accounts: any[] | undefined = accountsQ.data?.accounts;
  const toolsQ = useTools();
  const budgetsQ = useBudgets();
  const defaultKind: string | undefined = programs.find((p) => p.default)?.kind;
  // A new agent runs as what new work runs as when nobody chooses (agent.default), until the person picks another.
  // (The agent every project runs is the default with nothing set: that is the machine's default program below.)
  const newWork = accounts?.find((x) => x.new_work_default && !x.always_offered);
  const asNewWork = (x: Draft): Draft => (newWork ? { ...x, kind: newWork.kind, account: newWork.default ? "" : newWork.id } : x);
  const first: Draft = start ? draftOf(start) : newWork ? asNewWork(BLANK) : { ...BLANK, kind: defaultKind ?? "claude" };
  const [d, setD] = useState<Draft>(first);
  // A new agent opened before the programs and accounts have answered starts on "claude". Once they answer it takes
  // what new work runs as, else this machine's default program, unless the person has already chosen how it thinks.
  const [chose, setChose] = useState(false);
  useEffect(() => {
    if (start || chose) return;
    if (newWork) { setD((x) => (x.model || x.effort ? x : asNewWork(x))); return; }
    if (!defaultKind) return;
    setD((x) => (x.kind === defaultKind || x.account || x.model || x.effort ? x : { ...x, kind: defaultKind }));
  }, [start, chose, defaultKind, newWork?.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [confirmDialog, confirm] = useConfirm();
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const dirty = !same(d, first);

  if (start && !start.ok) {
    return (
      <div className="flex flex-col gap-4">
        <PanelHead name={start.id} sub="This agent’s file can’t be used" onClose={onClose} broken />
        <div className="rounded-2xl bg-destructive/10 p-4 text-sm" role="note">
          <p className="font-semibold text-destructive">What is wrong</p>
          <p className="mt-1 break-words">{start.problem}</p>
          <p className="mt-3 text-muted-foreground">Mend it in a text editor and it is used again, with no restart. Its file:</p>
          <p className="mt-1 break-all font-mono text-xs">{start.file}</p>
        </div>
        <div className="flex justify-end">
          <RemoveButton org={org} id={start.id} name={start.id} confirm={confirm} onGone={onClose} />
        </div>
        {confirmDialog}
      </div>
    );
  }

  const prog = programs.find((p) => p.kind === d.kind);
  const progOptions: PickOption[] = kinds.map((k) => {
    const p = programs.find((x) => x.kind === k.kind);
    return { value: k.kind, label: k.name, icon: Terminal,
      description: !p ? (k.kind === "acp" ? "Needs a program named in the settings" : undefined) : p.found ? (p.version ?? "Installed") : "Not installed on this machine" };
  });
  const own = accounts?.find((x) => x.id === d.kind);
  const acctOptions: PickOption[] = [
    { value: "", label: own ? `${own.label}’s own login` : "The program’s own login", description: own?.login_dir ?? "Its default sign-in on this machine", icon: KeyRound },
    ...(accounts ?? []).filter((x) => x.kind === d.kind && !x.default).map((x) => ({ value: x.id, label: x.label, icon: KeyRound,
      description: x.base_url ? `Model server ${x.base_url}` : x.api ? `API key (${x.api})` : x.login_dir ?? x.id })),
  ];
  if (d.account && !acctOptions.some((o) => o.value === d.account)) acctOptions.push({ value: d.account, label: d.account, description: "Not in this machine’s settings" });
  const acct = accounts ? accountOf(d, accounts) : undefined;
  const models: { value: string; name: string }[] = prog?.models ?? [];
  const modelOptions: PickOption[] = [{ value: "", label: "The program’s default", description: "Whatever the program picks when no model is named" },
    ...models.filter((m) => m.value !== "").map((m) => ({ value: m.value, label: m.name, description: m.name !== m.value ? m.value : undefined }))];
  if (d.model && !modelOptions.some((o) => o.value === d.model)) modelOptions.push({ value: d.model, label: d.model, description: "As its file names it" });
  const efforts: string[] = prog?.efforts?.length ? prog.efforts : EFFORTS;
  const effortOptions: PickOption[] = [{ value: "", label: "The program’s default", description: "No thinking level is named" }, ...efforts.map((e) => ({ value: e, label: e }))];
  if (d.effort && !effortOptions.some((o) => o.value === d.effort)) effortOptions.push({ value: d.effort, label: d.effort, description: "As its file names it" });

  const tools: any[] = toolsQ.data?.tools ?? [];
  const toolPlaces: string[] = tools.filter((t) => d.tools.includes(t.id) && t.place).map((t) => String(t.place).replace(/:443$/, ""));
  const service: string[] = (prog?.network ?? []).map((x: string) => x.replace(/:443$/, ""));
  const budgets: any[] = (budgetsQ.data?.budgets ?? []).filter((b: any) => b.scope === `account:${d.account || d.kind}` || b.scope === `org:${org}` || b.scope === "item");

  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("ag-name")?.focus(); return; }
    if (start && !dirty) { toast("Nothing has changed."); return; }
    setBusy(true);
    const base = org === "default" ? "/api/agents" : `/api/orgs/${org}/agents`;
    const body = { name: d.name.trim(), about: d.about.trim(), kind: d.kind, account: d.account, model: d.model.trim(), effort: d.effort, mode: d.mode, tools: d.tools, instructions: d.instructions,
      ...(messagesKnown ? { messages: d.messages ?? "" } : {}) };
    const r = await act(() => api<{ agent: Agent }>("POST", start ? `${base}/${start.id}` : base, body), start ? `Saved ${body.name}.` : `Added ${body.name} to ${orgName}.`);
    setBusy(false);
    if (r) { await again(org); onSaved(r.agent.id); }
  };
  const project = projectOf(st, org);

  return (
    <form id="ag-form" className="flex flex-col gap-5" aria-label={start ? `${start.name}` : "New agent"} onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <PanelHead name={d.name || (start ? start.name : "New agent")} sub={start ? (d.about || "No line yet on what it is for") : `A new agent of ${orgName}`} onClose={onClose}
        ready={start ? readyOf(d, accounts) : null}>
        {start ? (
          <Button type="button" variant="outline" className="ag-task wb-press h-9 rounded-full" disabled={project === undefined}
            title={project === undefined ? noProject(org, orgName) : `A new task, started as ${start.name}`}
            onClick={() => newTask(project, undefined, start.id)}>
            <MessageSquarePlus />New task
          </Button>
        ) : null}
      </PanelHead>

      <Section id="ag-who" title="Who it is" icon={Bot} hint="What you call it and what it is for: how you pick it for a task, and how its turns are named in the record.">
        <Row label="Name" htmlFor="ag-name">
          <Input id="ag-name" value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Careful reviewer" aria-invalid={missing || undefined}
            onChange={(e) => { set("name", e.target.value); setMissing(false); }} />
          {missing ? <p className="text-xs text-destructive">Give it a name first.</p> : null}
        </Row>
        <Row label="What it is for" htmlFor="ag-about">
          <Input id="ag-about" value={d.about} maxLength={300} autoComplete="off" placeholder="One line: when to pick this agent" onChange={(e) => set("about", e.target.value)} />
        </Row>
        <Row label="Its file" help={start ? "A text editor changes the same file; a change made there is not in the record." : "Made when you add it, in the organization’s agents folder."}>
          <span className="pt-2 font-mono text-xs break-all text-muted-foreground">{start?.file ?? `${orgName}: agents/…md`}</span>
        </Row>
      </Section>

      <Section id="ag-thinks" title="How it thinks" icon={Brain} hint="The program it runs, the account whose login or key it runs with, and its model and thinking level.">
        <Row label="Program" help={prog && !prog.found ? `${prog.name} is not installed on this machine: see Agent programs below.` : undefined}>
          <div id="ag-kind"><Picker name="agent-kind" className="max-w-none" label="Program" options={progOptions} value={d.kind}
            onChange={(v) => { setChose(true); setD((x) => ({ ...x, kind: v, account: v === x.kind ? x.account : "", model: v === x.kind ? x.model : "", effort: v === x.kind ? x.effort : "" })); }} /></div>
        </Row>
        <Row label="Account" help={accountsQ.isError ? `Accounts didn’t load: ${(accountsQ.error as Error).message}` : acct ? readyOf(d, accounts)?.why : undefined}>
          <div id="ag-account"><Picker name="agent-account" className="max-w-none" label="Account" options={acctOptions} value={d.account} onChange={(v) => set("account", v)} /></div>
        </Row>
        <Row label="Model" help={acct?.model ? `This account’s server is always asked for ${acct.model}, whatever is named here.` : models.length ? undefined : "The program has not said which models it offers yet; type one, or leave it to the program."}>
          {models.length
            ? <div id="ag-model"><Picker name="agent-model" className="max-w-none" label="Model" options={modelOptions} value={d.model} onChange={(v) => set("model", v)} /></div>
            : <Input id="ag-model-text" aria-label="Model" className="max-w-md" value={d.model} autoComplete="off" placeholder="The program’s default" onChange={(e) => set("model", e.target.value)} />}
        </Row>
        <Row label="Thinking">
          <div id="ag-effort"><Picker name="agent-effort" className="max-w-none" label="Thinking" options={effortOptions} value={d.effort} onChange={(v) => set("effort", v)} /></div>
        </Row>
      </Section>

      <Section id="ag-uses" title="What it can use" icon={Wrench} hint="Tools are MCP servers of this machine. A task started as this agent gets the ones on here, and no other; every call still asks first, as your rules say.">
        {toolsQ.isError ? <ErrorState name="agent-tools" title="Tools didn’t load" body={(toolsQ.error as Error).message} onRetry={() => void toolsQ.refetch()} />
          : !toolsQ.data ? <LoadingRows rows={2} label="Reading the tools" />
          : !tools.length && !d.tools.length ? (
            <div className="flex flex-wrap items-center gap-3 px-4 py-3 text-sm text-muted-foreground">
              <span className="flex-1">No tools on this machine yet. Add one on Tools, then switch it on here.</span>
              <Button type="button" variant="outline" className="h-9 rounded-full" onClick={() => go("tools")}><Wrench />Open Tools</Button>
            </div>
          ) : (
            <ul className="divide-y">
              {[...tools, ...d.tools.filter((id) => !tools.some((t) => t.id === id)).map((id) => ({ id, missing: true }))].map((t: any) => (
                <li key={t.id} data-tool={t.id} className="flex min-w-0 items-center gap-3 px-4 py-2.5">
                  <span className="grid size-8 flex-none place-items-center rounded-lg bg-muted text-muted-foreground">{t.kind === "http" ? <Globe className="size-4" /> : <Terminal className="size-4" />}</span>
                  <label htmlFor={`ag-tool-${t.id}`} className="min-w-0 flex-1 cursor-pointer">
                    <span className="block truncate font-mono text-sm font-semibold">{t.id}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {t.missing ? "Not in this machine’s settings: switch it off, or add it on Tools"
                        : t.kind === "http" ? `Remote: adds ${t.place} to its tasks’ network` : `A program, run inside the sandbox: ${t.command}`}
                    </span>
                  </label>
                  <Switch id={`ag-tool-${t.id}`} aria-label={`Give it ${t.id}`} checked={d.tools.includes(t.id)}
                    onCheckedChange={(on: boolean) => set("tools", on ? [...d.tools, t.id] : d.tools.filter((x) => x !== t.id))} />
                </li>
              ))}
            </ul>
          )}
        <ul className="flex flex-col gap-2 px-4 py-3">
          <Fact icon={Shield}>{st?.agent?.sandbox ? `Runs in a ${st.agent.sandbox}, on a copy of the project.` : "Runs in the sandbox, on a copy of the project."}</Fact>
          {acct?.base_url ? <Fact icon={Globe}>Reaches its account’s model server, <span className="font-mono text-xs">{acct.base_url}</span>, and no other place.</Fact> : <>
            {service.length ? <Fact icon={Globe}>Its program talks to <span className="font-mono text-xs">{service.join(", ")}</span>, when your network list lets it.</Fact> : null}
            <Fact icon={Globe}>{toolPlaces.length ? <>Its tasks reach what your network list in Settings allows, and <span className="font-mono text-xs">{toolPlaces.join(", ")}</span> for its remote tools.</> : "Its tasks reach what your network list in Settings allows, and nothing more."}</Fact>
          </>}
        </ul>
      </Section>

      <Section id="ag-own" title="How it works on its own" icon={RotateCw} hint="How a task started as it begins, and what it is told every time. Your rules still decide what it may do; nothing here widens them.">
        <Row label="Starts by">
          <div id="ag-mode"><Picker name="agent-mode" className="max-w-none" label="Starts by" options={MODES} value={d.mode === "ask" ? "" : d.mode} onChange={(v) => set("mode", v)} /></div>
        </Row>
        {messagesKnown ? (
          <Row label="Messages" help={"With the agents of other items, as Settings allows every agent. Every message is in the record."}>
            <div id="ag-messages"><Picker name="agent-messages" className="max-w-none" label="Messages" options={MESSAGES} value={d.messages ?? ""} onChange={(v) => set("messages", v)} /></div>
          </Row>
        ) : null}
        <Row label="Standing instructions" htmlFor="ag-instructions" help="Given to it with every task it starts, after its organization’s notes and before the project’s own.">
          <Textarea id="ag-instructions" rows={6} value={d.instructions} onChange={(e) => set("instructions", e.target.value)}
            placeholder="In your own words, e.g. Look for what a change breaks before what it adds." />
        </Row>
        <Row label="Limits" help="Budgets are yours, in this machine’s settings; Workroom checks them before each turn and never picks a cheaper model for you.">
          {budgetsQ.isError ? <p className="pt-2 text-sm text-muted-foreground">Budgets didn’t load: {(budgetsQ.error as Error).message}</p>
            : !budgetsQ.data ? <span role="status" aria-busy="true" className="mt-2 h-4 w-48 animate-pulse rounded bg-muted"><span className="sr-only">Reading the budgets…</span></span>
            : budgets.length ? (
              <ul className="flex flex-col gap-1 pt-2">
                {budgets.map((b) => <li key={b.id} data-budget={b.id} className="text-sm"><span className="wb-num font-semibold">{money(b)}</span> <span className="text-muted-foreground">for {b.scope === "item" ? "each work item" : b.scope.replace(/^account:/, "the account ").replace(/^org:/, "the organization ")}</span></li>)}
              </ul>
            ) : (
              <div className="flex flex-wrap items-center gap-2 pt-1 text-sm text-muted-foreground">
                <span>No budget counts its turns.</span>
                <Button type="button" variant="link" className="h-auto p-0" onClick={() => go("usage")}>Set one on Usage and budgets</Button>
              </div>
            )}
        </Row>
      </Section>

      <div className="wb-float sticky bottom-0 z-10 -mx-1 flex flex-wrap items-center gap-2 rounded-2xl bg-card/95 p-3 backdrop-blur-md">
        {start ? <RemoveButton org={org} id={start.id} name={start.name} confirm={confirm} onGone={onClose} /> : null}
        <span className="flex-1 text-xs text-muted-foreground">{dirty ? "Not saved yet." : start ? "Saved." : ""}</span>
        {dirty && start ? <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={() => setD(first)}>Undo changes</Button> : null}
        {!start ? <Button type="button" variant="ghost" className="h-9 rounded-full" onClick={onClose}>Cancel</Button> : null}
        <Button id="ag-save" type="submit" className="wb-glow wb-press h-9 rounded-full px-5">{busy ? "Saving…" : start ? "Save" : "Add agent"}</Button>
      </div>
      {confirmDialog}
    </form>
  );
}

function PanelHead({ name, sub, onClose, ready, broken, children }: { name: string; sub: string; onClose: () => void; ready?: Ready | null; broken?: boolean; children?: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-start gap-3">
      {broken ? <span className="grid size-14 flex-none place-items-center rounded-full bg-destructive/10 text-destructive"><AlertTriangle className="size-6" /></span>
        : <AgentAvatar name={name} className="size-14 text-base" />}
      <div className="min-w-0 flex-1">
        <h2 id="ag-panel-title" className="line-clamp-2 font-display text-2xl font-bold tracking-tight break-words text-balance" title={name}>{name}</h2>
        <p className="line-clamp-2 text-sm text-muted-foreground">{sub}</p>
        {ready ? <ReadyChip r={ready} className="mt-1.5" /> : null}
      </div>
      <div className="flex flex-none items-center gap-2 max-[640px]:w-full max-[640px]:empty:hidden">
        {children}
        <Button type="button" variant="ghost" size="icon" className="ag-close rounded-full max-[640px]:hidden" aria-label="Close" onClick={onClose}><X /></Button>
      </div>
    </div>
  );
}

function RemoveButton({ org, id, name, confirm, onGone }: { org: string; id: string; name: string; confirm: ReturnType<typeof useConfirm>[1]; onGone: () => void }) {
  const remove = async () => {
    const yes = await confirm({ name: "agent-remove", danger: true, yes: "Remove it", no: "Keep it", title: `Remove ${name}?`,
      body: "Its file is deleted; the record keeps what it said. Tasks already started as it keep its name and instructions as they were." });
    if (!yes) return;
    const base = org === "default" ? "/api/agents" : `/api/orgs/${org}/agents`;
    if (await act(() => api("POST", `${base}/${id}/remove`), `Removed ${name}.`)) { void again(org); onGone(); }
  };
  return <Button type="button" variant="ghost" className="ag-remove wb-press h-9 rounded-full text-destructive hover:text-destructive" onClick={() => void remove()}><Trash2 />Remove</Button>;
}

// ------------------------------------------------------------------ agent programs

function CopyLine({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <span className="flex min-w-0 items-center gap-1 rounded-lg bg-muted py-1 pl-2.5 pr-1">
      <code className="min-w-0 flex-1 truncate font-mono text-xs" title={text}>{text}</code>
      <Button type="button" variant="ghost" size="icon-sm" aria-label={`Copy ${text}`} className="rounded-md"
        onClick={() => void navigator.clipboard?.writeText(text).then(() => { setDone(true); setTimeout(() => setDone(false), 1500); })}>
        {done ? <Check className="text-primary" /> : <Copy />}
      </Button>
    </span>
  );
}

function programState(p: any): Ready {
  if (!p.found) return { tone: "bad", words: "Not installed", why: "Not found on this machine’s PATH." };
  const s = p.sign_in ?? {};
  if (s.known) return s.signed_in ? { tone: "ok", words: "Signed in", why: s.method ?? "" } : { tone: "warn", words: "Not signed in", why: "" };
  if (p.sign_in_file_there === true) return { tone: "quiet", words: "Sign-in file there", why: "The program cannot be asked; its sign-in file is there." };
  if (p.sign_in_file_there === false) return { tone: "warn", words: "Not signed in", why: "" };
  return { tone: "quiet", words: "Sign-in not known", why: "" };
}

function Programs() {
  const q = usePrograms();
  const programs: any[] = q.data?.agents ?? [];
  return (
    <section id="agent-programs" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="text-balance font-display text-xl font-bold tracking-tight">Agent programs on this machine</h2>
          <p className="max-w-prose text-sm text-muted-foreground">Each signs in to your own account, in a terminal, with its own command; Workroom never sees or keeps a sign-in.</p>
        </div>
        <Button id="ag-check" variant="outline" className="wb-press h-9 rounded-full" disabled={q.isFetching} onClick={() => void q.refetch()}>
          <RotateCw className={cn(q.isFetching && "motion-safe:animate-spin")} />{q.isFetching ? "Checking…" : "Check again"}
        </Button>
      </div>
      {q.isError ? <div className="rounded-2xl border bg-card"><ErrorState name="agent-programs" title="The programs didn’t answer" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
        : !q.data ? <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Asking each program for its version and sign-in" /></div>
        : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {programs.map((p) => {
              const s = programState(p);
              const signIn = p.found && s.tone === "warn" && p.sign_in_command;
              return (
                <div key={p.kind} data-program={p.kind} className="flex min-w-0 flex-col gap-2 rounded-2xl border bg-card p-4">
                  <div className="flex min-w-0 items-center gap-2">
                    <Terminal className="size-4 flex-none text-muted-foreground" aria-hidden />
                    <span className="min-w-0 flex-1 truncate font-semibold">{p.name}</span>
                    <ReadyChip r={s} />
                  </div>
                  <p className="truncate font-mono text-xs text-muted-foreground" title={p.version ?? p.version_error ?? ""}>{p.found ? (p.version ?? p.version_error ?? "") : "Not found on this machine’s PATH"}</p>
                  {!p.found ? (p.install ?? []).filter((x: string) => /^(curl|npm|or:)/.test(x)).slice(0, 1).map((x: string) => <CopyLine key={x} text={x.replace(/^or: /, "")} />) : null}
                  {!p.found && !(p.install ?? []).some((x: string) => /^(curl|npm|or:)/.test(x)) && p.docs ? <a className="text-xs text-primary underline-offset-4 hover:underline" href={p.docs} target="_blank" rel="noreferrer">How to install it</a> : null}
                  {signIn ? <><p className="text-xs text-muted-foreground">Sign in: run this in a terminal on this machine, then check again.</p><CopyLine text={p.sign_in_command} /></> : null}
                </div>
              );
            })}
          </div>
        )}
    </section>
  );
}

// ------------------------------------------------------------------ the page

export default function AgentsPage() {
  // The agent open in the panel is the address's (#agents/ORG/ID), so a link opens it and a reload keeps it. A new
  // one, not yet a file, has no address of its own.
  const { org, orgs, rest, placeHere } = useOrgPlace("agents");
  const orgRow = orgs.find((o) => o.id === org);
  const orgName = orgRow?.name ?? (org === "default" ? "Default" : org);
  const q = useAgents(org);
  const accounts: any[] | undefined = useAccounts().data?.accounts;
  const st = useAppState();
  const isMobile = useIsMobile();
  // What the panel shows: an agent by its id, a new one ("" ), or nothing (null).
  const [making, setMaking] = useState(false);
  const open = making ? "" : rest[0] ?? null;
  // Also called when an answer comes back (an agent saved, one removed): not once the person is elsewhere.
  const setOpen = (id: string | null) => { setMaking(id === ""); placeHere(org, id ? place("agents", [org, id]) : "agents"); };
  const [n, setN] = useState(0);
  const agents: Agent[] = q.data?.agents ?? [];
  // The messages choice shows only where Workroom's agents carry the key.
  const messagesKnown = agents.some((a) => a.ok && "messages" in a);
  const kinds: any[] = q.data?.kinds ?? [];
  const shown = open === null ? null : open === "" ? null : agents.find((a) => a.id === open) ?? null;
  const panelOpen = open !== null && (open === "" || !!shown);
  const show = (id: string | null) => { logAction("agent.open", { id }); setOpen(id); setN((x) => x + 1); };
  const project = projectOf(st, org);
  const canStart = project === undefined ? noProject(org, orgName) : null;
  // A new agent's draft is of the organization it was opened in: another one picked in the side column closes it.
  useEffect(() => setMaking(false), [org]);

  const panel = panelOpen ? (
    // Keyed by the organization too: two organizations can each have an agent of the same id, and the panel's draft
    // of one must never be saved into the other.
    <AgentPanel key={`${org}/${open}-${n}`} org={org} orgName={orgName} start={shown} kinds={kinds} messagesKnown={shown ? shown.ok && "messages" in shown : messagesKnown} onClose={() => setOpen(null)} onSaved={(id) => show(id)} />
  ) : null;

  return (
    <Page title="Agents"
      purpose={<>The agents of <span className="font-semibold text-foreground">{orgName}</span>. Each one is a program with its account, model, tools and standing instructions chosen once, and a name. Your rules still decide what any of them may do.</>}
      actions={<Button id="ag-new" className="wb-glow wb-press h-9 rounded-full px-4" onClick={() => show("")}><Plus />New agent</Button>}>
      <div className={cn("grid items-start gap-5", panelOpen && !isMobile && "lg:grid-cols-[minmax(17rem,22rem)_minmax(0,1fr)]")}>
        <div id="named-agents" className="flex min-w-0 flex-col gap-3">
          {q.isError ? <div className="rounded-2xl border bg-card"><ErrorState name="agents" title="The agents didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
            : !q.data ? <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading the agents" /></div>
            : !agents.length ? (
              <div className="rounded-2xl border bg-card">
                <EmptyState icon={<Bot className="size-5" />} title={`No agents in ${orgName} yet`}
                  body="Make one for each way you like work done: a careful reviewer, a quick fixer, a writer that plans first. Each is a file you can also edit by hand."
                  action={<Button className="wb-press h-9 rounded-full" onClick={() => show("")}><Plus />New agent</Button>} />
              </div>
            ) : (
              <div className={cn("grid gap-3", !(panelOpen && !isMobile) && "sm:grid-cols-2 xl:grid-cols-3")}>
                {agents.map((a, i) => (
                  <AgentCard key={a.id} a={a} kinds={kinds} accounts={accounts} selected={open === a.id} canStart={canStart} project={project} delay={Math.min(i, 8) * 30} onOpen={() => show(a.id)} />
                ))}
              </div>
            )}
        </div>
        {panel && !isMobile ? <div id="ag-panel" className="wb-enter min-w-0 rounded-2xl border bg-card p-5 wb-lift">{panel}</div> : null}
      </div>
      {isMobile ? (
        <Sheet open={panelOpen} onOpenChange={(o: boolean) => { if (!o) setOpen(null); }}>
          <SheetContent side="right" className="kit w-full overflow-y-auto p-4 pt-12 data-[side=right]:w-full data-[side=right]:sm:max-w-none">
            <SheetTitle className="sr-only">{shown?.name ?? "New agent"}</SheetTitle>
            <SheetDescription className="sr-only">Who it is, how it thinks, what it can use, and how it works on its own.</SheetDescription>
            <div id="ag-panel">{panel}</div>
          </SheetContent>
        </Sheet>
      ) : null}
      <Programs />
    </Page>
  );
}
