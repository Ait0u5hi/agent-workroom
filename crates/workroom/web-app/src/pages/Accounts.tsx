import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { KeyRound, LogIn, Pencil, Plus, Server, ShieldCheck, ShieldOff, Trash2, CircleHelp, CircleCheck, CircleAlert, CircleDashed, Hourglass } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { AgentAvatar, EmptyState, ErrorState, LoadingRows, Picker, useConfirm, type PickOption } from "@/components/workbench";
import { api } from "@/lib/api";
import { choiceLabel, settingWords, useSettingWords } from "@/lib/settingWords";
import { useOrgs } from "@/lib/org";
import { cn } from "@/lib/utils";
import { Page } from "./Page";
import {
  Command, ConsentNote, Field, FormDialog, ListCard, Pill, ProblemNote, Refusal, RowMenu, Segmented, TextInput, restEnds, send, when, whole,
} from "./accounts-shared";

// Accounts: the logins, API keys and model servers agents run as (GET /api/accounts). A sign-in is the person's own, in
// their own terminal: the page shows the command and never asks for a password. A key goes to /key and is never shown
// back: only whether one is set, for which place, and its last four characters.

type Key = { set: boolean; usable: boolean; last4?: string; set_at?: number; host?: string; port?: number; header?: string; why?: string };
type Quota = { name?: string; used?: number; limit?: number; remaining?: number; used_percent?: number; remaining_fraction?: number; resets?: number | string };
type Usage = {
  known: boolean; why?: string; source?: string; signed_in?: boolean; method?: string | null; expires?: string | null;
  quotas?: Quota[]; server_answers?: boolean; status?: number; ok?: boolean; connects?: boolean;
};
export type Account = {
  id: string; label: string; kind: string; kind_name: string; default: boolean; program: string | null; found: boolean;
  version: string | null; version_error: string | null; login_dir: string | null; sign_in_file: string | null;
  signed_in: "yes" | "no" | "unknown" | "none"; base_url: string | null; model: string | null; api: string | null;
  key_header: string | null; context_tokens: number | null; key: Key | null; usage: Usage; sign_in_method: string | null;
  expires: string | null; sign_in_unknown_why: string | null; sign_in_command: string | null; offered: boolean;
  always_offered: boolean;
  /** What new work runs as when nobody chooses (agent.default, else the agent every project runs). */
  new_work_default?: boolean;
  /** Agents get no sign-in of it (agent.login_file is none), whatever its program says of this machine. */
  sign_in_hidden?: boolean;
  /** Until when it rests after reaching its usage limit (Unix seconds), and the limit's window; null when it does not. */
  resting_until?: number | null; resting_kind?: string | null;
};
type Accounts = { accounts: Account[]; consent_needed: boolean; problem: string | null; kinds: { kind: string; name: string; login_dir_variable: string | null }[] };
type Program = { kind: string; name: string; found: boolean; version: string | null };
type NamedAgent = { id: string; name: string; kind: string; account: string; org: string };

/** How an account reaches its model: a sign-in of the person's own, an API key, or a model server. */
type Way = "signin" | "key" | "server";
const wayOf = (a: Pick<Account, "api" | "key_header" | "key" | "base_url">): Way =>
  a.api || a.key_header || a.key ? "key" : a.base_url ? "server" : "signin";
const WAY: Record<Way, { words: string; icon: typeof LogIn; about: string }> = {
  signin: { words: "Sign-in", icon: LogIn, about: "A program you sign in to with your own plan, in your own terminal." },
  key: { words: "API key", icon: KeyRound, about: "A provider’s key, or a gateway of your own. The key is kept outside every sandbox." },
  server: { words: "Model server on this machine", icon: Server, about: "Your own server that speaks Anthropic’s Messages API, such as llama.cpp’s server." },
};
const KEYS = [["accounts"], ["agent-programs"], ["state"]];

export default function AccountsPage() {
  const q = useQuery<Accounts>({ queryKey: ["accounts"], refetchOnMount: "always", queryFn: () => api("GET", "/api/accounts") });
  const programs = useQuery<{ agents: Program[] }>({ queryKey: ["agent-programs"], queryFn: () => api("GET", "/api/agent-programs") });
  const agents = useNamedAgents();
  const [dialog, confirm] = useConfirm();
  const [editing, setEditing] = useState<{ account: Account | null } | null>(null);
  const [keyFor, setKeyFor] = useState<Account | null>(null);

  const all = q.data?.accounts ?? [];
  const shown = all.filter((a) => !(a.default && !a.found));
  const missing = all.filter((a) => a.default && !a.found);
  const groups = (["signin", "key", "server"] as Way[]).map((w) => ({ way: w, rows: shown.filter((a) => wayOf(a) === w) })).filter((g) => g.rows.length);
  const users = (a: Account) => (agents.data ?? []).filter((n) => n.account === a.id || (a.default && !n.account && n.kind === a.kind));

  const remove = async (a: Account) => {
    const yes = await confirm({
      name: "account-remove", danger: true, yes: "Remove account", title: `Remove ${a.label}?`,
      body: "It is taken out of the settings file and out of agent.kinds. Its login folder and the sign-in in it are left as they are; a key kept for it is removed from this machine. A task made to run as it does not run until the account is back.",
    });
    if (yes) await send(`/api/accounts/${encodeURIComponent(a.id)}/remove`, {}, KEYS);
  };
  const removeKey = async (a: Account) => {
    const yes = await confirm({
      name: "account-key-remove", danger: true, yes: "Remove key", title: `Remove the key of ${a.label}?`,
      body: "Its tasks get no key from their next connection on. To end the key itself, revoke it where it was made.",
    });
    if (yes) await send(`/api/accounts/${encodeURIComponent(a.id)}/key/remove`, {}, KEYS);
  };

  return (
    <Page
      title="Accounts"
      purpose="The logins, API keys and model servers your agents run as, and how much of each is used."
      actions={<Button id="account-add" className="wb-glow wb-press h-10 rounded-full px-5 md:ml-auto" onClick={() => setEditing({ account: null })}><Plus className="size-4" /> Add account</Button>}
    >
      <ConsentNote needed={q.data?.consent_needed} />
      <ProblemNote problem={q.data?.problem} />
      <ListCard id="account-list" title="Your accounts" count={q.data ? shown.length : undefined}>
        {q.isError ? <ErrorState name="accounts" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows label="Asking each program for its sign-in" />
          : shown.length === 0 ? (
            <EmptyState icon={<KeyRound className="size-5" />} title="No account yet"
              body="Add a sign-in you already have, an API key, or a model server of your own. Agents run as one of them."
              action={<Button variant="outline" className="h-10 rounded-full" onClick={() => setEditing({ account: null })}><Plus className="size-4" /> Add account</Button>} />
          ) : (
            <div>
              <div className="hidden grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] gap-4 border-b px-5 pb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground md:grid">
                <span>Account</span><span>State</span><span>What it reports</span><span>Used by</span><span className="sr-only">Actions</span>
              </div>
              {groups.map((g) => (
                <div key={g.way} role="group" aria-label={WAY[g.way].words}>
                  <div className="flex items-center gap-2 bg-muted/40 px-5 py-1.5 font-mono text-[11px] uppercase tracking-wide text-muted-foreground">
                    {(() => { const I = WAY[g.way].icon; return <I className="size-3.5" />; })()}{WAY[g.way].words}
                  </div>
                  <ul className="divide-y">
                    {g.rows.map((a) => (
                      <AccountRow key={a.id} a={a} users={users(a)}
                        onEdit={() => setEditing({ account: a })} onRemove={() => void remove(a)}
                        onKey={() => setKeyFor(a)} onRemoveKey={() => void removeKey(a)} />
                    ))}
                  </ul>
                </div>
              ))}
            </div>
          )}
        {missing.length > 0 && (
          <p className="border-t px-5 py-3 text-xs text-muted-foreground">
            Not on this machine: {missing.map((a) => a.kind_name).join(", ")}. Install one and its own login shows here.
          </p>
        )}
      </ListCard>
      {editing && (
        <AccountDialog account={editing.account} programs={programs.data?.agents ?? []} current={all.find((a) => a.new_work_default)} onClose={() => setEditing(null)} />
      )}
      {keyFor && <KeyDialog account={keyFor} onClose={() => setKeyFor(null)} />}
      {dialog}
    </Page>
  );
}

/** Every named agent of every organization, with the account it runs as: who uses an account. */
function useNamedAgents() {
  const orgs = useOrgs().data?.orgs ?? [];
  const ids = orgs.map((o) => o.id);
  return useQuery<NamedAgent[]>({
    queryKey: ["accounts-agents", ids], enabled: ids.length > 0, refetchOnMount: "always",
    queryFn: async () => (await Promise.all(ids.map(async (org) => {
      const r = await api<{ agents: NamedAgent[] }>("GET", `/api/orgs/${encodeURIComponent(org)}/agents`).catch(() => ({ agents: [] as NamedAgent[] }));
      return r.agents.map((a) => ({ ...a, org }));
    }))).flat(),
  });
}

function AccountRow({ a, users, onEdit, onRemove, onKey, onRemoveKey }: {
  a: Account; users: NamedAgent[]; onEdit: () => void; onRemove: () => void; onKey: () => void; onRemoveKey: () => void;
}) {
  const way = wayOf(a);
  const Icon = WAY[way].icon;
  const actions = [
    ...(!a.default ? [{ label: "Edit", icon: Pencil, run: onEdit, id: `account-edit-${a.id}` }] : []),
    ...(way === "key" ? [{ label: a.key?.set ? "Replace key" : "Set key", icon: ShieldCheck, run: onKey, id: `account-key-${a.id}` }] : []),
    ...(way === "key" && a.key?.set ? [{ label: "Remove key", icon: ShieldOff, run: onRemoveKey, danger: true, id: `account-key-remove-${a.id}` }] : []),
    ...(!a.default ? [{ label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `account-remove-${a.id}` }] : []),
  ];
  const needsSignIn = way === "signin" && a.found && a.signed_in !== "yes" && !a.sign_in_hidden && a.sign_in_command;
  return (
    <li data-account={a.id} className="relative grid gap-3 px-5 py-4 md:grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] md:items-center md:gap-4">
      <div className="flex min-w-0 items-start gap-3 pr-10 md:pr-0">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
        <div className="min-w-0">
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate font-semibold" title={a.label}>{a.label}</span>
            {a.default && <span className="shrink-0 rounded-full bg-muted px-2 py-0.5 text-[11px] text-muted-foreground">Its own login</span>}
          </div>
          <div className="mt-0.5 flex min-w-0 flex-wrap gap-x-2 text-xs text-muted-foreground">
            <span className="font-mono">{a.id}</span>
            {!a.default && <><span aria-hidden>·</span><span>{a.kind_name}</span></>}
            {a.version && <><span aria-hidden>·</span><span className="truncate" title={a.program ?? undefined}>{a.version}</span></>}
          </div>
          <Detail a={a} way={way} />
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 md:grid md:justify-items-start md:gap-1.5"><StateBadge a={a} way={way} /><Offered a={a} /></div>
      <Reported a={a} way={way} />
      <UsedBy users={users} />
      {actions.length > 0 ? (
        <div className="absolute right-3 top-3 md:static"><RowMenu label={`More for ${a.label}`} actions={actions} /></div>
      ) : <span className="hidden md:block" />}
      {needsSignIn && (
        <div className="md:col-span-5">
          <p className="mb-1.5 text-xs text-muted-foreground">Sign it in from a terminal on the machine Workroom runs on. Workroom never sees your password.</p>
          <Command text={a.sign_in_command!} className="max-w-2xl" />
        </div>
      )}
    </li>
  );
}

/** Whether a new task can choose it: a switch that puts it in agent.kinds or takes it out. The agent every project runs is
 *  offered always. A task already made keeps its account either way. */
function Offered({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  if (a.always_offered) return <div className="grid gap-1"><span className="text-xs text-muted-foreground" data-offered="always">Every project runs it</span><NewWork a={a} /></div>;
  const id = `account-offer-${a.id}`;
  const flip = async (on: boolean) => {
    setBusy(true);
    await send(`/api/accounts/${encodeURIComponent(a.id)}/offer`, { offer: on }, KEYS);
    setBusy(false);
  };
  return (
    <div className="grid gap-1">
    <label htmlFor={id} className="flex items-center gap-2 text-xs text-muted-foreground" data-offered={a.offered ? "yes" : "no"}
      title="Whether New task offers it. Offering one asks you again in “Before you start” before an agent starts.">
      <Switch id={id} checked={a.offered} disabled={busy} onCheckedChange={(v: boolean) => void flip(v)} />
      Offered for new tasks
    </label>
    <NewWork a={a} />
    </div>
  );
}

/** What new work runs as when nobody chooses: a task, a quick chat, a webhook's or a schedule's item, a new agent.
 *  One account is it; an offered one can be made it. The agent every project runs is it when no other is chosen. */
function NewWork({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  if (a.new_work_default) return <span className="text-xs font-medium text-primary" data-new-work="yes" title="A task, quick chat or item that names no agent runs as it">New work runs as it</span>;
  if (!a.offered && !a.always_offered) return null;
  const use = async () => {
    setBusy(true);
    // The agent every project runs is the default with nothing set: the setting is taken out rather than naming it.
    await send("/api/settings", a.always_offered ? { key: "agent.default", unset: true } : { key: "agent.default", value: a.id }, KEYS);
    setBusy(false);
  };
  return <button type="button" id={`account-default-${a.id}`} className="w-fit text-xs text-primary underline-offset-2 hover:underline disabled:opacity-50" disabled={busy}
    data-new-work="no" title="A task, quick chat or item that names no agent runs as it from now on" onClick={() => void use()}>Use for new work</button>;
}

/** Where the account reaches, in one mono line: its login folder, its server and model, or its provider. */
function Detail({ a, way }: { a: Account; way: Way }) {
  const bits: string[] = [];
  if (way === "signin" && a.login_dir) bits.push(a.login_dir);
  if (way === "server" && a.base_url) bits.push(a.base_url);
  if (way === "key") bits.push(a.api === "anthropic" ? "Claude API" : (a.base_url ?? ""));
  if (a.model) bits.push(a.model);
  if (a.context_tokens) bits.push(`${whole(a.context_tokens)}-token context`);
  if (!bits.length) return null;
  return <div className="mt-1 truncate font-mono text-xs text-muted-foreground" title={bits.join(" · ")}>{bits.join(" · ")}</div>;
}

function StateBadge({ a, way }: { a: Account; way: Way }) {
  if (!a.found) return <Pill icon={CircleDashed} title={a.version_error ?? undefined}>Program not found</Pill>;
  if (a.resting_until) return <Pill tone="amber" icon={Hourglass} title={`It reached its usage limit${a.resting_kind ? ` (${a.resting_kind})` : ""}. No turn starts on it until then, and a turn the limit cut starts again by itself.`}>Resting until {restEnds(a.resting_until)}</Pill>;
  if (way === "signin") {
    if (a.sign_in_hidden) return <Pill tone="amber" icon={CircleAlert} title={a.sign_in_unknown_why ?? undefined}>No sign-in for agents</Pill>;
    if (a.signed_in === "yes") return <Pill tone="green" icon={CircleCheck} title={a.sign_in_method ?? undefined}>Signed in</Pill>;
    if (a.signed_in === "no") return <Pill tone="amber" icon={CircleAlert}>Not signed in</Pill>;
    return <Pill icon={CircleHelp} title={a.sign_in_unknown_why ?? "The program has no command that says whether it is signed in."}>Can’t tell</Pill>;
  }
  if (way === "key") {
    const k = a.key;
    if (k?.usable) return <Pill tone="green" icon={ShieldCheck} title={k.set_at ? `Set ${when(k.set_at)}` : undefined}>Key set{k.last4 ? ` ··${k.last4}` : ""}</Pill>;
    if (k?.set) return <Pill tone="red" icon={CircleAlert} title={k.why}>Key not usable</Pill>;
    return <Pill tone="amber" icon={CircleAlert}>No key yet</Pill>;
  }
  const u = a.usage;
  if (u.server_answers) return <Pill tone={u.ok ? "green" : "amber"} icon={u.ok ? CircleCheck : CircleAlert} title={u.source}>{u.ok ? "Server answers" : `Server said ${u.status}`}</Pill>;
  if (u.connects !== undefined) return <Pill tone={u.connects ? "green" : "red"} icon={u.connects ? CircleCheck : CircleAlert} title={u.why}>{u.connects ? "Port open" : "No connection"}</Pill>;
  return <Pill tone="red" icon={CircleAlert} title={u.why}>Not answering</Pill>;
}

/** What the account says of its own use: a plan's quotas, a sign-in's expiry, or why nothing is known. */
function Reported({ a, way }: { a: Account; way: Way }) {
  const u = a.usage;
  let body: React.ReactNode;
  if (u.quotas?.length) {
    body = (
      <ul className="space-y-1.5">
        {u.quotas.slice(0, 3).map((qt, i) => <QuotaLine key={i} q={qt} />)}
      </ul>
    );
  } else if (way === "key" && a.key?.set && !a.key.usable && a.key.why) {
    body = <span className="text-destructive">{a.key.why}</span>;
  } else if (way === "key") {
    body = <span title={u.why}>Not asked: what is left of a key is on the provider’s own page. What its turns used is under Usage.</span>;
  } else if (way === "server") {
    body = u.server_answers ? <>Asked <span className="font-mono">/v1/models</span>: it answered {u.status}.</> : <span className="line-clamp-2" title={u.why}>{u.why}</span>;
  } else if (u.known && way === "signin") {
    body = <>{a.sign_in_method ? <>Signed in with {a.sign_in_method}. </> : null}{a.expires ? <>Until {new Date(a.expires).toLocaleDateString()}. </> : null}It does not say how much of its plan is used.</>;
  } else {
    body = <span className="line-clamp-2" title={u.why}>{u.why ?? "Nothing reported."}</span>;
  }
  return <div className="min-w-0 text-xs text-muted-foreground"><span className="font-medium text-foreground md:hidden">Reports: </span>{body}</div>;
}

function QuotaLine({ q }: { q: Quota }) {
  const pct = q.used_percent ?? (q.used !== undefined && q.limit ? (q.used / q.limit) * 100
    : q.remaining_fraction !== undefined ? (1 - q.remaining_fraction) * 100 : undefined);
  const words = q.used !== undefined && q.limit !== undefined ? `${whole(q.used)} of ${whole(q.limit)}`
    : pct !== undefined ? `${Math.round(pct)}% used` : q.remaining !== undefined ? `${whole(q.remaining)} left` : "";
  return (
    <li>
      <div className="flex justify-between gap-2"><span className="truncate">{q.name ?? "Quota"}</span><span className="wb-num shrink-0 text-foreground">{words}</span></div>
      {pct !== undefined && (
        <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-muted" aria-hidden>
          <div className={cn("h-full rounded-full", pct >= 100 ? "bg-wb-s-red" : pct >= 80 ? "bg-wb-s-amber" : "bg-primary")} style={{ width: `${Math.min(100, pct)}%` }} />
        </div>
      )}
      {q.resets !== undefined && <div className="mt-0.5">Starts again {typeof q.resets === "number" ? when(q.resets) : q.resets}</div>}
    </li>
  );
}

function UsedBy({ users }: { users: NamedAgent[] }) {
  if (!users.length) return <div className="text-xs text-muted-foreground"><span className="font-medium text-foreground md:hidden">Used by: </span>No named agent</div>;
  const names = users.map((u) => (u.org === "default" ? u.name : `${u.name} (${u.org})`));
  return (
    <div className="flex min-w-0 items-center gap-2" title={names.join(", ")}>
      <span className="sr-only">Used by {names.join(", ")}</span>
      <span className="flex -space-x-1.5" aria-hidden>{users.slice(0, 3).map((u) => <AgentAvatar key={`${u.org}/${u.id}`} name={u.name} className="ring-2 ring-card" />)}</span>
      {users.length > 3 ? <span className="wb-num text-xs text-muted-foreground" aria-hidden>+{users.length - 3}</span>
        : users.length === 1 ? <span className="truncate text-xs text-muted-foreground" aria-hidden>{names[0]}</span> : null}
    </div>
  );
}

// ------------------------------------------------------------------------------------------------- the form

type Form = {
  way: Way; id: string; label: string; kind: string; login_dir: string; program: string;
  keyMode: "provider" | "gateway"; base_url: string; key_header: string; model: string; context_tokens: string; key: string;
};
const blank: Form = { way: "signin", id: "", label: "", kind: "claude", login_dir: "", program: "", keyMode: "provider", base_url: "", key_header: "", model: "", context_tokens: "", key: "" };

function formOf(a: Account): Form {
  const way = wayOf(a);
  return {
    ...blank, way, id: a.id, label: a.label, kind: a.kind, login_dir: a.login_dir ?? "",
    keyMode: a.api ? "provider" : "gateway",
    base_url: a.api ? "" : (a.base_url ?? ""), key_header: a.api ? "" : (a.key_header ?? ""),
    model: a.model ?? "", context_tokens: a.context_tokens ? String(a.context_tokens) : "",
  };
}

/** The settings an account's form says, every key named (empty when it does not apply), as POST /api/accounts takes them. */
function bodyOf(f: Form): Record<string, string | number> {
  const kind = f.way === "key" ? "claude" : f.kind;
  const folder = f.way === "signin" && (kind === "claude" || kind === "copilot");
  return {
    kind, label: f.label.trim(),
    login_dir: folder ? f.login_dir.trim() : "",
    program: f.way === "signin" ? f.program.trim() : "",
    api: f.way === "key" && f.keyMode === "provider" ? "anthropic" : "",
    base_url: f.way === "server" || (f.way === "key" && f.keyMode === "gateway") ? f.base_url.trim() : "",
    key_header: f.way === "key" && f.keyMode === "gateway" ? f.key_header.trim() : "",
    model: f.way === "signin" ? "" : f.model.trim(),
    context_tokens: f.way === "server" && f.context_tokens.trim() ? Number(f.context_tokens.trim()) : "",
  };
}

/** What is missing before the server is asked, in words; the server still checks the rest and says what it refuses. */
function missingIn(f: Form): Partial<Record<keyof Form, string>> {
  const out: Partial<Record<keyof Form, string>> = {};
  if (!f.label.trim() && !f.id.trim()) out.label = "Give it a name.";
  if (f.way === "signin" && f.kind === "acp" && !f.program.trim()) out.program = "Say which program: an ACP agent has no usual name.";
  if (f.way === "server" || (f.way === "key" && f.keyMode === "gateway")) {
    if (!f.base_url.trim()) out.base_url = "Give the server’s address, such as http://127.0.0.1:8010.";
  }
  if (f.way === "server" && !f.model.trim()) out.model = "Give the model’s name as the server knows it.";
  if (f.way === "key" && f.keyMode === "gateway" && !f.key_header.trim()) out.key_header = "Say which header takes the key, such as authorization.";
  if (f.way === "server" && f.context_tokens.trim() && !/^\d+$/.test(f.context_tokens.trim())) out.context_tokens = "A whole number, such as 131072.";
  return out;
}

// An ACP agent of any other program, in the server's words for it, as Settings offers it.
const acpKind = (): PickOption => {
  const [label, help] = choiceLabel(settingWords("agent.kind"), "acp");
  return { value: "acp", label, description: help || undefined };
};
const signinKinds = (programs: Program[]): PickOption[] => [
  ...["claude", "copilot", "antigravity"].map((k) => {
    const p = programs.find((x) => x.kind === k);
    return { value: k, label: p?.name ?? k, description: p ? (p.found ? `Found${p.version ? `: ${p.version}` : ""}` : "Not found on this machine") : undefined };
  }),
  acpKind(),
];

function AccountDialog({ account, programs, current, onClose }: { account: Account | null; programs: Program[]; current?: Account; onClose: () => void }) {
  useSettingWords();
  const editing = account !== null;
  const start = useMemo(() => (account ? formOf(account) : blank), [account]);
  const [f, setF] = useState<Form>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [done, setDone] = useState<{ id: string; command: string | null; said: string; keyNote: string | null; offered: boolean } | null>(null);
  // A new account is offered for new tasks unless the person says not: what most tools do once a login is added.
  const [offer, setOffer] = useState(true);
  // New work runs as it when what it runs as now cannot run: no account yet, or one that is not signed in for agents.
  // A person with a working sign-in keeps it unless they say otherwise.
  const currentReady = !!current && (current.signed_in === "yes" || current.signed_in === "none");
  const [useIt, setUseIt] = useState(!currentReady);
  const set = <K extends keyof Form>(k: K, v: Form[K]) => setF((s) => ({ ...s, [k]: v }));
  const missing = tried ? missingIn(f) : {};

  const save = async () => {
    setTried(true); setRefused(null);
    if (Object.keys(missingIn(f)).length) return;
    setBusy(true);
    const body = bodyOf(f);
    let r: { said?: string; account?: { id: string; sign_in_command: string | null } } | null, error: string | null;
    if (editing) {
      const before = bodyOf(start);
      const changed = Object.fromEntries(Object.entries(body).filter(([k, v]) => v !== before[k]));
      if (!Object.keys(changed).length) { setBusy(false); onClose(); return; }
      ({ r, error } = await send(`/api/accounts/${encodeURIComponent(account.id)}`, changed, KEYS));
    } else {
      const fresh = Object.fromEntries(Object.entries(body).filter(([, v]) => v !== ""));
      if (f.id.trim()) fresh.id = f.id.trim();
      ({ r, error } = await send("/api/accounts", { ...fresh, offer, default: offer && useIt }, KEYS, null));
    }
    if (!r) { setBusy(false); setRefused(error); return; }
    let keyNote: string | null = null;
    const id = r.account?.id ?? account?.id ?? "";
    if (!editing && f.way === "key" && f.key.trim()) {
      const k = await send<{ said?: string }>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: f.key.trim() }, KEYS, null);
      keyNote = k.r ? "Its key is kept outside every sandbox." : `The account is saved, but its key was not kept: ${k.error}`;
    }
    setBusy(false);
    if (editing) { onClose(); return; }
    setDone({ id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote, offered: offer });
  };

  if (done) {
    return (
      <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} title="Account added" submit="Done" onSubmit={onClose}
        description={<>Saved as <span className="font-mono">{done.id}</span>. {done.offered
          ? <>New task offers it now; “Before you start” asks you again before an agent starts.</>
          : <>New task does not offer it until you switch on “Offered for new tasks” in its row.</>}</>}>
        {done.command && (
          <div className="grid gap-2">
            <p className="text-sm font-semibold">Now sign it in</p>
            <p className="text-sm text-muted-foreground">Run this in a terminal on the machine Workroom runs on. The program asks for your sign-in itself; Workroom never sees it.</p>
            <Command text={done.command} />
          </div>
        )}
        {done.keyNote && <p className="text-sm text-muted-foreground">{done.keyNote}</p>}
        {!done.command && f.way === "key" && !f.key.trim() && <p className="text-sm text-muted-foreground">It has no key yet: choose Set key in its row’s menu.</p>}
      </FormDialog>
    );
  }

  const field = (k: keyof Form, props: { label: string; hint?: React.ReactNode; optional?: boolean; placeholder?: string; mono?: boolean; type?: string; inputMode?: "numeric"; autoComplete?: string }) => (
    <Field label={props.label} hint={props.hint} optional={props.optional} error={missing[k]}>
      {(p) => <TextInput {...p} name={k} type={props.type ?? "text"} inputMode={props.inputMode} mono={props.mono} placeholder={props.placeholder}
        autoComplete={props.autoComplete ?? "off"} spellCheck={false} value={String(f[k])} onChange={(e) => set(k, e.target.value as never)} />}
    </Field>
  );

  return (
    <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit ${account.label}` : "Add account"} submit={editing ? "Save" : "Add account"}
      description={editing ? "A value you leave as it is stays as it is." : "An account is a login you already have, a key, or a server of your own. Choose what it is first."}>
      {!editing ? (
        <div role="radiogroup" aria-label="What it is" className="grid gap-2 sm:grid-cols-3">
          {(Object.keys(WAY) as Way[]).map((w) => {
            const I = WAY[w].icon;
            return (
              <button key={w} type="button" role="radio" aria-checked={f.way === w} data-slot="choice" data-way={w}
                onClick={() => setF((s) => ({ ...s, way: w, kind: w === "signin" ? (["claude", "copilot", "antigravity", "acp"].includes(s.kind) ? s.kind : "claude") : w === "server" ? (s.kind === "hermes" ? "hermes" : "claude") : "claude" }))}
                className={cn("wb-press flex items-start gap-3 rounded-xl border p-3 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-col sm:gap-1.5",
                  f.way === w ? "border-primary bg-primary/5" : "bg-transparent hover:bg-muted")}>
                <I className={cn("mt-0.5 size-4 shrink-0 sm:mt-0", f.way === w ? "text-primary" : "text-muted-foreground")} />
                <span className="grid gap-1">
                  <span className="text-sm font-semibold">{WAY[w].words}</span>
                  <span className="text-xs text-muted-foreground">{WAY[w].about}</span>
                </span>
              </button>
            );
          })}
        </div>
      ) : (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">{(() => { const I = WAY[f.way].icon; return <I className="size-4" />; })()}{WAY[f.way].words} · <span className="font-mono">{account.id}</span></p>
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        {field("label", { label: "Name", hint: "What you call it, shown where a task chooses its agent.", placeholder: f.way === "server" ? "Qwen on this machine" : f.way === "key" ? "Claude API" : "Work plan" })}
        {!editing && field("id", { label: "Id", optional: true, mono: true, hint: "Lower-case letters, digits and dashes. Left empty, it is made from the name.", placeholder: "work" })}
      </div>

      {f.way === "signin" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Picker name="account-kind" label="Program" options={signinKinds(programs)} value={f.kind} onChange={(v) => set("kind", v)} className="h-10 max-w-none" />
          </div>
          {(f.kind === "claude" || f.kind === "copilot") && field("login_dir", {
            label: "Login folder", optional: true, mono: true, placeholder: f.kind === "copilot" ? "~/.copilot-work" : "~/.claude-work",
            hint: "A folder of its own for this login, in your home folder. Left empty, it is the program’s usual login.",
          })}
          {f.kind === "antigravity" && <p className="text-xs text-muted-foreground">Antigravity CLI keeps one login on this machine, so it has no login folder.</p>}
          {field("program", { label: "Program path", optional: f.kind !== "acp", mono: true, placeholder: f.kind === "acp" ? "/usr/local/bin/my-agent" : "", hint: "Only when it is not the program’s usual one on PATH." })}
          <p className="rounded-lg bg-muted px-3 py-2 text-xs text-muted-foreground">You sign it in yourself, in a terminal: once it is added, the page shows the command. No password is asked for here or kept.</p>
        </>
      )}

      {f.way === "key" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Where the key is sent</span>
            <Segmented name="key-mode" label="Where the key is sent" value={f.keyMode} onChange={(v) => set("keyMode", v)}
              options={[{ value: "provider", label: "The Claude API" }, { value: "gateway", label: "A gateway of my own" }]} />
          </div>
          {f.keyMode === "gateway" && (
            <div className="grid gap-4 sm:grid-cols-2">
              {field("base_url", { label: "Address", mono: true, placeholder: "https://llm.example.org:8443", hint: "HTTPS, a host and a port, no path." })}
              {field("key_header", { label: "Header that takes the key", mono: true, placeholder: "authorization", hint: "authorization sends it as Bearer KEY." })}
            </div>
          )}
          {field("model", { label: "Model", optional: true, mono: true, hint: "Left empty, Claude Code asks for its own models." })}
          {!editing && field("key", { label: "Key", optional: true, type: "password", mono: true, autoComplete: "new-password",
            hint: "Kept in Workroom’s data folder, outside every sandbox, and never shown again. You can set it later too." })}
        </>
      )}

      {f.way === "server" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Segmented name="server-kind" label="Program" value={f.kind} onChange={(v) => set("kind", v)}
              options={[{ value: "claude", label: "Claude Code" }, { value: "hermes", label: "Hermes Agent" }]} />
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            {field("base_url", { label: "Server address", mono: true, placeholder: "http://127.0.0.1:8010", hint: "http:// or https://, a host and a port, no path." })}
            {field("model", { label: "Model", mono: true, placeholder: "qwen3-coder", hint: "Its name as the server knows it." })}
          </div>
          {field("context_tokens", { label: "Context size in tokens", optional: true, mono: true, inputMode: "numeric", placeholder: "131072",
            hint: "What the server was started with (llama.cpp: --ctx-size). From 1024 to 10000000." })}
        </>
      )}
      {!editing && (
        <label htmlFor="account-offer" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-offer" className="mt-0.5" checked={offer} onCheckedChange={(v: boolean) => setOffer(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Offer it for new tasks</span>
            <span className="text-xs text-muted-foreground">New task lists it as an agent to run as. “Before you start” asks you again before an agent starts.</span></span>
        </label>
      )}
      {!editing && offer && (
        <label htmlFor="account-default" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-default" className="mt-0.5" checked={useIt} onCheckedChange={(v: boolean) => setUseIt(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Use it for new work</span>
            <span className="text-xs text-muted-foreground">{`A task, quick chat or item that names no agent runs as it${current ? `, in place of ${current.label}${currentReady ? "" : `, which ${current.sign_in_hidden ? "agents get no sign-in of" : "is not signed in"}`}` : ""}. You can change it on this page.`}</span></span>
        </label>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}

function KeyDialog({ account, onClose }: { account: Account; onClose: () => void }) {
  const [key, setKey] = useState("");
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const k = account.key;
  const save = async () => {
    setTried(true); setRefused(null);
    if (!key.trim()) return;
    setBusy(true);
    const { r, error } = await send(`/api/accounts/${encodeURIComponent(account.id)}/key`, { key: key.trim() }, KEYS);
    setBusy(false);
    if (r) { setKey(""); onClose(); } else setRefused(error);
  };
  return (
    <FormDialog id="key-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()}
      title={`${k?.set ? "Replace" : "Set"} the key of ${account.label}`} submit="Keep key"
      description={<>It is sent only to <span className="font-mono">{k?.host ? `${k.host}:${k.port}` : account.base_url}</span>, by Workroom, outside the sandbox. The agent never holds it, and no page shows it again.</>}>
      {k?.set && (
        <p className="text-sm text-muted-foreground">Now: a key{k.last4 ? <> ending in <span className="font-mono">{k.last4}</span></> : null}{k.set_at ? `, set ${when(k.set_at)}` : ""}{k.usable ? "." : `, not usable: ${k.why}`}</p>
      )}
      <Field label="Key" error={tried && !key.trim() ? "Paste the key." : null} hint="One word of 8 to 512 characters. Give the account a key with a spending limit, made for this use.">
        {(p) => <TextInput {...p} name="key" type="password" mono autoComplete="new-password" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}
