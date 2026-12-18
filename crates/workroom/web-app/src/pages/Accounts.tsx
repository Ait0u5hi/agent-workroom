import { useState } from "react";
import { Download, ExternalLink, KeyRound, LogIn, Pencil, Plus, RefreshCw, RotateCw, ShieldCheck, ShieldOff, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { AgentAvatar, EmptyState, ErrorState, LoadingRows, useConfirm } from "@/components/workbench";
import { useOrgs } from "@/lib/org";
import { checkAgain, useAccounts, useAgentPrograms, useAgentsOf, type NamedAgent as Named } from "@/lib/queries";
import { modelNotListed, readiness, runNewWorkAs, wayOf, type Account, type Quota, type Way } from "@/lib/accounts";
import { cn } from "@/lib/utils";
import { Page } from "./Page";
import { ListCard, ProblemNote, RowMenu } from "./accounts-shared";
import { AccountDialog, KEYS, KeyDialog, WAY } from "./account-dialog";
import { ConsentNote } from "@/components/app/consent";
import { resetWords } from "@/lib/time";
import { whole } from "@/lib/figures";
import { Pill } from "@/components/app/pill";
import { CopyText } from "@/components/app/copy";
import { send } from "@/lib/api";
import { ProgramRun, startRun, type RunView, type What } from "./program-run";

// Accounts: the logins, API keys and model servers agents run as (GET /api/accounts). A sign-in is the person's own: the
// program's own sign-in runs, in a terminal of Workroom's or of the person's (the page shows the command), and the page
// never asks for a password. A key goes to /key and is never shown
// back: only whether one is set, for which place, and its last four characters.

type NamedAgent = Pick<Named, "id" | "name" | "kind" | "account"> & { org: string };

export default function AccountsPage() {
  const q = useAccounts({ refetchOnMount: "always" });
  const programs = useAgentPrograms();
  const agents = useNamedAgents();
  const [dialog, confirm] = useConfirm();
  const [editing, setEditing] = useState<{ account: Account | null } | null>(null);
  const [keyFor, setKeyFor] = useState<Account | null>(null);
  const [checking, setChecking] = useState(false);
  const again = async () => { setChecking(true); await checkAgain(); setChecking(false); };
  // A program's own sign-in, update or install, running in Workroom's terminal and shown in a dialog.
  const [run, setRun] = useState<{ run: RunView; name: string } | null>(null);
  const runFor = async (a: Account, what: What) => {
    const r = await startRun(a.id, what);
    if (r) setRun({ run: r, name: what === "sign_in" ? a.label : a.kind_name });
  };

  const all = q.data?.accounts ?? [];
  const shown = all.filter((a) => !(a.default && !a.found));
  const missing = all.filter((a) => a.default && !a.found);
  const groups = (["signin", "key", "server"] as Way[]).map((w) => ({ way: w, rows: shown.filter((a) => wayOf(a) === w) })).filter((g) => g.rows.length);
  const users = (a: Account) => agents.filter((n) => n.account === a.id || (a.default && !n.account && n.kind === a.kind));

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
      <ListCard id="account-list" title="Your accounts" count={q.data ? shown.length : undefined}
        actions={q.data ? (
          <Button id="account-check" variant="outline" className="wb-press h-9 rounded-full" disabled={checking}
            title="Ask every program and server again now: what is shown is what each said up to a minute ago"
            onClick={() => void again()}>
            <RotateCw className={cn(checking && "motion-safe:animate-spin")} />{checking ? "Checking…" : "Check again"}
          </Button>
        ) : undefined}>
        {q.isError ? <ErrorState name="accounts" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows label="Asking each program for its sign-in" />
          : shown.length === 0 ? (
            <EmptyState icon={<KeyRound className="size-5" />} title="No account yet"
              body="Add a sign-in you already have, an API key, or a model server of your own. Agents run as one of them."
              action={<Button variant="outline" className="h-10 rounded-full" onClick={() => setEditing({ account: null })}><Plus className="size-4" /> Add account</Button>} />
          ) : (
            <div>
              {/* A table where the page beside the side column is at least 62rem wide (four fixed columns, their gaps
                  and room for the name), and one row under another where it is narrower: by the page's width, not the
                  window's, which also counts the side column. */}
              <div className="hidden grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] gap-4 border-b px-5 pb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground @min-[62rem]/main:grid">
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
                        onKey={() => setKeyFor(a)} onRemoveKey={() => void removeKey(a)} onRun={(what) => void runFor(a, what)} />
                    ))}
                  </ul>
                </div>
              ))}
            </div>
          )}
        {missing.length > 0 && (
          <div id="account-missing" className="grid gap-2 border-t px-5 py-3 text-xs text-muted-foreground">
            <p>Not on this machine. Install one and its own login shows here.</p>
            <ul className="flex flex-wrap gap-2">
              {missing.map((a) => (
                <li key={a.id} data-missing={a.kind} className="flex items-center gap-2 rounded-full border py-1 pl-3 pr-1">
                  <span className="font-medium text-foreground">{a.kind_name}</span>
                  {a.install_line ? (
                    <Button type="button" variant="ghost" id={`account-install-${a.kind}`} className="h-7 rounded-full px-2.5 text-xs" title={a.install_line}
                      onClick={() => void runFor(a, "install")}><Download className="size-3.5" />Install</Button>
                  ) : a.install_docs ? (
                    <a href={a.install_docs} target="_blank" rel="noopener noreferrer" className="inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-primary hover:bg-muted">
                      <ExternalLink className="size-3.5" />How to install</a>
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        )}
      </ListCard>
      {editing && (
        <AccountDialog account={editing.account} programs={programs.data?.agents ?? []} current={all.find((a) => a.new_work_default)} onClose={() => setEditing(null)} />
      )}
      {keyFor && <KeyDialog account={keyFor} onClose={() => setKeyFor(null)} />}
      {run && <ProgramRun run={run.run} name={run.name} onClose={() => setRun(null)} />}
      {dialog}
    </Page>
  );
}

/** Every named agent of every organization, with the account it runs as: who uses an account. */
function useNamedAgents() {
  return useAgentsOf((useOrgs().data?.orgs ?? []).map((o) => o.id), { refetchOnMount: "always" });
}

function AccountRow({ a, users, onEdit, onRemove, onKey, onRemoveKey, onRun }: {
  a: Account; users: NamedAgent[]; onEdit: () => void; onRemove: () => void; onKey: () => void; onRemoveKey: () => void; onRun: (what: What) => void;
}) {
  const way = wayOf(a);
  const Icon = WAY[way].icon;
  const actions = [
    ...(way === "signin" && a.can_sign_in ? [{ label: a.signed_in === "yes" ? "Sign in again" : "Sign in", icon: LogIn, run: () => onRun("sign_in"), id: `account-signin-menu-${a.id}` }] : []),
    // A program is updated once for every account of it: from its own login's row.
    ...(a.default && a.can_update ? [{ label: `Update ${a.kind_name}`, icon: RefreshCw, run: () => onRun("update"), id: `account-update-${a.id}` }] : []),
    ...(!a.default ? [{ label: "Edit", icon: Pencil, run: onEdit, id: `account-edit-${a.id}` }] : []),
    ...(way === "key" ? [{ label: a.key?.set ? "Replace key" : "Set key", icon: ShieldCheck, run: onKey, id: `account-key-${a.id}` }] : []),
    ...(way === "key" && a.key?.set ? [{ label: "Remove key", icon: ShieldOff, run: onRemoveKey, danger: true, id: `account-key-remove-${a.id}` }] : []),
    ...(!a.default ? [{ label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `account-remove-${a.id}` }] : []),
  ];
  const needsSignIn = way === "signin" && a.found && a.signed_in !== "yes" && !a.sign_in_hidden && a.sign_in_command;
  return (
    <li data-account={a.id} className="relative grid grid-cols-1 gap-3 px-5 py-4 @min-[62rem]/main:grid-cols-[minmax(0,1fr)_11rem_minmax(0,15rem)_7.5rem_2.5rem] @min-[62rem]/main:items-center @min-[62rem]/main:gap-4">
      <div className="flex min-w-0 items-start gap-3 pr-10 @min-[62rem]/main:pr-0">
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
      <div className="flex flex-wrap items-center gap-2 @min-[62rem]/main:grid @min-[62rem]/main:justify-items-start @min-[62rem]/main:gap-1.5"><StateBadge a={a} /><Offered a={a} /></div>
      <Reported a={a} way={way} />
      <UsedBy users={users} />
      {actions.length > 0 ? (
        <div className="absolute right-3 top-3 @min-[62rem]/main:static"><RowMenu label={`More for ${a.label}`} actions={actions} /></div>
      ) : <span className="hidden @min-[62rem]/main:block" />}
      {needsSignIn && (
        <div className="flex flex-wrap items-center gap-2 @min-[62rem]/main:col-span-5">
          {a.can_sign_in && (
            <Button type="button" id={`account-signin-${a.id}`} className="wb-press h-9 rounded-full px-4" onClick={() => onRun("sign_in")}>
              <LogIn className="size-4" />Sign in here
            </Button>
          )}
          <span className="text-xs text-muted-foreground">{a.can_sign_in ? "or in a terminal on this machine:" : "Sign it in from a terminal on the machine Workroom runs on:"}</span>
          <CopyText text={a.sign_in_command!} className="min-w-0 max-w-xl flex-1" />
          <p className="w-full text-xs text-muted-foreground">The program’s own sign-in runs; Workroom never sees your password.</p>
        </div>
      )}
    </li>
  );
}

/** Whether a new task can choose it: a switch that puts it in agent.kinds or takes it out. The default login (the login of
 *  the default login's program, agent.kind) is offered always; new work runs as it only when agent.default names no
 *  other account, else only a task or a project that chooses it does. One a project's own settings run is offered there
 *  whatever the switch says, and is labelled so; an ACP agent's login has no switch. An offered account that cannot run
 *  a turn yet says why beside "Offered", so offering is never read as ready. A task already made keeps its account
 *  either way. */
function Offered({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  const r = readiness(a);
  const notReady = r.tone !== "green" ? <span data-offered-note>{`, though ${r.words.toLowerCase()}`}</span> : null;
  if (a.always_offered) {
    return (
      <div className="grid gap-1">
        <span className="text-xs text-muted-foreground" data-offered="always"
          title="The login of the default login's program (Settings: Default login's program). A task can always choose it.">
          {a.new_work_default ? "Default login, offered always" : "Default login: runs only where a task or project chooses it"}
        </span>
        <NewWork a={a} />
      </div>
    );
  }
  // A project's own agent (its agent.kind) or its own agent.kinds runs it: agent.kinds does not name it.
  const byProject = a.offered && a.in_agent_kinds === false;
  const projectWords = <span className="text-xs text-muted-foreground" data-offered="project">A project’s own settings run it: offered there</span>;
  if (a.offer_switch === false) {
    return <div className="grid gap-1">{a.in_agent_kinds ? <span className="text-xs text-muted-foreground" data-offered="kinds">Offered for new tasks (agent.kinds names it)</span>
      : a.offered && projectWords}<NewWork a={a} /></div>;
  }
  const id = `account-offer-${a.id}`;
  const on = a.in_agent_kinds ?? a.offered;
  const flip = async (on: boolean) => {
    setBusy(true);
    await send(`/api/accounts/${encodeURIComponent(a.id)}/offer`, { offer: on }, KEYS);
    setBusy(false);
  };
  return (
    <div className="grid gap-1">
    <label htmlFor={id} className="flex items-center gap-2 text-xs text-muted-foreground" data-offered={on ? "yes" : "no"}
      title="Whether New task offers it in every project. Offering one asks you again in “Before you start” before an agent starts.">
      <Switch id={id} checked={on} disabled={busy} onCheckedChange={(v: boolean) => void flip(v)} />
      <span>Offered for new tasks{on ? notReady : null}</span>
    </label>
    {byProject && projectWords}
    <NewWork a={a} />
    </div>
  );
}

/** What new work runs as when nobody chooses: a task, a quick chat, a webhook's or a schedule's item, a new agent.
 *  One account is it; an offered one can be made it. The default login is it when agent.default names no other. */
function NewWork({ a }: { a: Account }) {
  const [busy, setBusy] = useState(false);
  if (a.new_work_default) return <span className="text-xs font-medium text-primary" data-new-work="yes" title="A task, quick chat or item that names no agent runs as it">New work runs as it</span>;
  if (!a.offered && !a.always_offered) return null;
  const use = async () => { setBusy(true); await runNewWorkAs(a); setBusy(false); };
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

function StateBadge({ a }: { a: Account }) {
  const r = readiness(a);
  return <Pill tone={r.tone} icon={r.icon} title={r.why || undefined}>{r.words}</Pill>;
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
    body = u.server_answers && u.ok && u.model_listed === false ? <span className="acc-model-missing text-wb-s-amber">{modelNotListed(a.model, u.models)}</span>
      : u.server_answers ? <>Asked <span className="font-mono">/v1/models</span>: it answered {u.status}.</> : <span className="line-clamp-2" title={u.why}>{u.why}</span>;
  } else if (u.known && way === "signin") {
    body = <>{a.sign_in_method ? <>Signed in with {a.sign_in_method}. </> : null}{a.expires ? <>Until {new Date(a.expires).toLocaleDateString()}. </> : null}It does not say how much of its plan is used.</>;
  } else {
    body = <span className="line-clamp-2" title={u.why}>{u.why ?? "Nothing reported."}</span>;
  }
  return <div className="min-w-0 text-xs text-muted-foreground"><span className="font-medium text-foreground @min-[62rem]/main:hidden">Reports: </span>{body}</div>;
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
      {q.resets !== undefined && <div className="mt-0.5">Starts again {resetWords(q.resets)}</div>}
    </li>
  );
}

function UsedBy({ users }: { users: NamedAgent[] }) {
  if (!users.length) return <div className="text-xs text-muted-foreground"><span className="font-medium text-foreground @min-[62rem]/main:hidden">Used by: </span>No named agent</div>;
  const names = users.map((u) => (u.org === "default" ? u.name : `${u.name} (${u.org})`));
  return (
    <div className="flex min-w-0 items-center gap-2" title={names.join(", ")}>
      <span className="sr-only">Used by {names.join(", ")}</span>
      <span className="text-xs font-medium text-foreground @min-[62rem]/main:hidden" aria-hidden>Used by:</span>
      <span className="flex -space-x-1.5" aria-hidden>{users.slice(0, 3).map((u) => <AgentAvatar key={`${u.org}/${u.id}`} name={u.name} className="ring-2 ring-card" />)}</span>
      {users.length > 3 ? <span className="wb-num text-xs text-muted-foreground" aria-hidden>+{users.length - 3}</span>
        : users.length === 1 ? <span className="truncate text-xs text-muted-foreground" aria-hidden>{names[0]}</span> : null}
    </div>
  );
}
