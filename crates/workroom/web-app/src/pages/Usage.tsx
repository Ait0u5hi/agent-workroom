import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { BarChart3, CircleAlert, CircleCheck, Gauge, Pencil, Plus, Trash2, Unlock, OctagonX } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DataTable, EmptyState, ErrorState, LoadingRows, Picker, StatGrid, useConfirm, type Column, type PickOption } from "@/components/workbench";
import { api } from "@/lib/api";
import { useOrgs } from "@/lib/org";
import { cn } from "@/lib/utils";
import { Page } from "./Page";
import { compact, dollars, Field, FormDialog, ListCard, Pill, ProblemNote, Refusal, RowMenu, Segmented, TextInput, send, whole } from "./accounts-shared";

// Usage and budgets: what the meter holds, added up (GET /api/usage), and the limits checked before each turn
// (GET /api/budgets). Figures are what the agent programs reported: a turn that reported nothing is counted beside the
// sums, never as 0, and the page says so.

type Row = {
  account?: string; org?: string; model?: string; item?: number; day?: string; title?: string;
  turns: number; running: number; cost_usd: number | null; turns_without_cost: number;
  input_tokens: number | null; output_tokens: number | null; cache_read_tokens: number | null; cache_write_tokens: number | null;
  turns_without_tokens: number;
};
type UsageAnswer = { by: string; since: number; tz?: string | null; usage: Row[]; note: string };
type Unmeasured = { account: string; turns: number; why: string };
type Status = {
  spent: number | null; percent: number | null; state: "ok" | "warn" | "stopped" | "allowed"; turns: number;
  period_end_shown?: string | null; period_start_shown?: string | null; allowed_turns_left: number; unmeasured: Unmeasured[];
};
type Budget = Partial<Status> & {
  id: string; scope: string; measure: "usd" | "tokens" | "turns"; limit: number; period: "day" | "week" | "month" | "total";
  tz: string | null; warn_at: number; in_words: string; cannot_measure?: string; problem?: string;
  items?: (Status & { item: number })[];
};
type Budgets = { budgets: Budget[]; problem: string | null; keys: string[] };

type Period = "today" | "7" | "30";
type By = "account" | "org" | "model" | "item" | "day";
const PERIODS: { value: Period; label: string }[] = [{ value: "today", label: "Today" }, { value: "7", label: "7 days" }, { value: "30", label: "30 days" }];
const BY: PickOption[] = [
  { value: "account", label: "By account" }, { value: "org", label: "By organization" },
  { value: "model", label: "By last model", description: "Each turn under the model of its last answer" },
  { value: "item", label: "By work item" }, { value: "day", label: "By day" },
];
const BY_HEAD: Record<By, string> = { account: "Account", org: "Organization", model: "Last model", item: "Work item", day: "Day" };
const KEYS = [["budgets"], ["usage"]];

// The browser's time zone: the server counts the days in it too, so "today" and each day's bar are the person's own
// calendar, not the machine's.
function zoneQuery(): string {
  let zone = "";
  try { zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? ""; } catch { /* the machine's own, then */ }
  return zone ? `&tz=${encodeURIComponent(zone)}` : "";
}
const dayText = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
/** The days of a period, oldest first, in the browser's calendar, which the server is asked to count in: the first
 *  one is `since`. */
function daysOf(p: Period): string[] {
  const n = p === "today" ? 1 : Number(p);
  const out: string[] = [];
  for (let i = n - 1; i >= 0; i--) { const d = new Date(); d.setDate(d.getDate() - i); out.push(dayText(d)); }
  return out;
}
const tokensOf = (r: Row) => (r.input_tokens === null ? null : (r.input_tokens ?? 0) + (r.output_tokens ?? 0) + (r.cache_read_tokens ?? 0) + (r.cache_write_tokens ?? 0));

export default function UsagePage() {
  const [period, setPeriod] = useState<Period>("7");
  const [by, setBy] = useState<By>("account");
  const days = useMemo(() => daysOf(period), [period]);
  const since = days[0];
  const zone = useMemo(zoneQuery, []);
  const daily = useQuery<UsageAnswer>({ queryKey: ["usage", "day", since, zone], refetchOnMount: "always", queryFn: () => api("GET", `/api/usage?by=day&since=${since}${zone}`) });
  const grouped = useQuery<UsageAnswer>({ queryKey: ["usage", by, since, zone], refetchOnMount: "always", queryFn: () => api("GET", `/api/usage?by=${by}&since=${since}${zone}`) });
  const rows = daily.data?.usage ?? [];
  const sum = (f: (r: Row) => number | null) => rows.reduce<number | null>((a, r) => { const v = f(r); return v === null ? a : (a ?? 0) + v; }, null);
  const cost = sum((r) => r.cost_usd), tokens = sum(tokensOf), turns = sum((r) => r.turns) ?? 0;
  const noCost = rows.reduce((a, r) => a + r.turns_without_cost, 0), noTokens = rows.reduce((a, r) => a + r.turns_without_tokens, 0);
  const series = (f: (r: Row) => number | null) => days.map((d) => f(rows.find((r) => r.day === d) ?? ({} as Row)) ?? 0);
  const loading = daily.isPending, error = daily.isError ? (daily.error as Error).message : undefined;
  const periodWords = period === "today" ? "today" : `in the last ${period} days`;

  return (
    <Page
      title="Usage and budgets"
      purpose="What your agents have spent, and the limits that stop them before they spend more."
      actions={<div className="md:ml-auto"><Segmented name="period" label="Period" value={period} onChange={setPeriod} options={PERIODS} /></div>}
    >
      <StatGrid stats={[
        { label: "Spend", loading, error, value: cost === null ? undefined : dollars(cost), trend: period === "today" ? undefined : series((r) => r.cost_usd),
          detail: turns === 0 ? `No turns ${periodWords}` : noCost ? `${whole(noCost)} ${noCost === 1 ? "turn" : "turns"} reported no cost` : "As the programs reported it" },
        { label: "Tokens", loading, error, value: tokens === null ? undefined : compact(tokens), trend: period === "today" ? undefined : series(tokensOf),
          detail: turns === 0 ? `No turns ${periodWords}` : noTokens ? `${whole(noTokens)} ${noTokens === 1 ? "turn" : "turns"} reported none` : "In, out and cache, added up" },
        { label: "Turns", loading, error, value: turns === 0 && !loading ? undefined : whole(turns), trend: period === "today" ? undefined : series((r) => r.turns),
          detail: turns === 0 ? "No agent has worked yet in this period" : `Of agents ${periodWords}` },
      ]} />

      {period !== "today" && (
        <DayBars days={days} rows={rows} loading={loading} error={error} onRetry={() => void daily.refetch()} />
      )}

      <Breakdown by={by} setBy={setBy} q={grouped} periodWords={periodWords} />
      <BudgetList />
    </Page>
  );
}

/** One column per day: spend when any turn reported a cost, else tokens. Each column says its figures on hover and
 *  to a screen reader; the breakdown "By day" is the same numbers as a table. */
function DayBars({ days, rows, loading, error, onRetry }: { days: string[]; rows: Row[]; loading: boolean; error?: string; onRetry: () => void }) {
  const [hover, setHover] = useState<number | null>(null);
  const byDay = days.map((d) => rows.find((r) => r.day === d));
  const useCost = rows.some((r) => r.cost_usd !== null);
  const val = (r?: Row) => (r ? (useCost ? r.cost_usd ?? 0 : tokensOf(r) ?? 0) : 0);
  const max = Math.max(...byDay.map(val), 0);
  const turns = byDay.reduce((a, r) => a + (r?.turns ?? 0), 0);
  const fmt = (r?: Row) => (useCost ? dollars(r?.cost_usd ?? 0) : `${whole(r ? tokensOf(r) ?? 0 : 0)} tokens`);
  const label = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const h = hover !== null ? byDay[hover] : undefined;
  return (
    <ListCard title={useCost ? "Spend by day" : "Tokens by day"}>
      {error ? <ErrorState name="usage-days" body={error} onRetry={onRetry} />
        : loading ? <LoadingRows rows={2} label="Loading the days" />
        : turns === 0 ? <EmptyState icon={<BarChart3 className="size-5" />} title="No usage yet" body="Each day’s spend shows here once an agent has run a turn. Start a task, and what its program reports is counted." />
        : max === 0 ? <EmptyState icon={<CircleAlert className="size-5" />} title="Turns ran, with nothing to draw"
            body={`${whole(turns)} ${turns === 1 ? "turn ran" : "turns ran"} in these days. ${useCost ? `The cost their programs reported adds up to ${dollars(0)}` : "Their programs reported no cost and no tokens"}, so there is no bar to draw; the turns are counted under Turns.`} />
        : (
          <div className="px-5 pb-4">
            <p className="wb-num flex h-5 justify-between gap-3 text-xs text-muted-foreground" aria-live="polite">
              <span>
              {hover !== null ? <><span className="font-medium text-foreground">{label(days[hover])}</span> · {fmt(h)} · {whole(h?.turns ?? 0)} turns</> : "Point at a day for its figures."}</span>
              <span className="font-mono">Highest {useCost ? dollars(max) : `${whole(max)} tokens`}</span>
            </p>
            <div className="mt-2 flex h-36 items-end gap-0.5 border-b border-border" onMouseLeave={() => setHover(null)}>
              {byDay.map((r, i) => (
                <button key={days[i]} type="button" aria-label={`${label(days[i])}: ${fmt(r)}, ${r?.turns ?? 0} turns`}
                  onMouseEnter={() => setHover(i)} onFocus={() => setHover(i)} onBlur={() => setHover(null)}
                  className="group flex h-full min-w-0 flex-1 items-end justify-center rounded-t focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                  <span className={cn("block w-full max-w-10 rounded-t-[4px] transition-colors", hover === i ? "bg-primary" : "bg-primary/70")}
                    style={{ height: val(r) > 0 ? `max(${(val(r) / max) * 100}%, 3px)` : 0 }} />
                </button>
              ))}
            </div>
            <div className="mt-1.5 flex justify-between font-mono text-[11px] text-muted-foreground">
              <span>{label(days[0])}</span><span>{label(days[days.length - 1])}</span>
            </div>
          </div>
        )}
    </ListCard>
  );
}

type Shown = Row & { id: string; name: string; cost: number | null; tokens: number | null; missing: string };
function Breakdown({ by, setBy, q, periodWords }: { by: By; setBy: (b: By) => void; q: ReturnType<typeof useQuery<UsageAnswer>>; periodWords: string }) {
  const rows: Shown[] = (q.data?.usage ?? []).map((r) => {
    const key = r[by];
    const name = by === "item" ? `#${key} ${r.title ?? ""}`.trim() : by === "day" ? String(key) : String(key || (by === "model" ? "Not reported" : "None"));
    const missing = [r.turns_without_cost ? `cost: ${r.turns_without_cost}` : "", r.turns_without_tokens ? `tokens: ${r.turns_without_tokens}` : "", r.running ? `${r.running} running` : ""].filter(Boolean).join(", ");
    return { ...r, id: String(key ?? name), name, cost: r.cost_usd, tokens: tokensOf(r), missing: missing || "—" };
  });
  const columns: Column<Shown>[] = [
    { key: "name", label: BY_HEAD[by], sort: true, mono: by === "day" || by === "model",
      render: (r) => <span className="block max-w-[16rem] truncate" title={r.name}>{r.name}</span> },
    { key: "turns", label: "Turns", sort: true, align: "right", render: (r) => whole(r.turns) },
    { key: "cost", label: "Spend", sort: true, align: "right", render: (r) => (r.cost === null ? <span className="text-muted-foreground">not reported</span> : dollars(r.cost)) },
    { key: "tokens", label: "Tokens", sort: true, align: "right", render: (r) => (r.tokens === null ? <span className="text-muted-foreground">—</span> : whole(r.tokens)) },
    { key: "output_tokens", label: "Out", align: "right", wide: true, render: (r) => whole(r.output_tokens) },
    { key: "cache_read_tokens", label: "Cache read", align: "right", wide: true, render: (r) => whole(r.cache_read_tokens) },
    { key: "missing", label: "Not reported", wide: true, render: (r) => <span className="text-xs text-muted-foreground">{r.missing}</span> },
  ];
  return (
    <div id="usage-breakdown" className="grid gap-3">
      <div className="flex flex-wrap items-center gap-3 px-1">
        <h2 className="mr-auto text-balance font-display text-xl font-bold tracking-tight">Breakdown</h2>
        <Picker name="usage-by" label="Group" variant="chip" options={BY} value={by} onChange={(v) => setBy(v as By)} />
      </div>
      <DataTable name="usage" rows={rows} columns={columns} filterOn={["name"]}
        loading={q.isPending} error={q.isError ? (q.error as Error).message : undefined} onRetry={() => void q.refetch()} />
      {!q.isPending && !q.isError && rows.length === 0 && (
        <p className="px-1 text-sm text-muted-foreground">No agent has run a turn {periodWords}, so there is nothing to add up yet.</p>
      )}
      <p className="px-1 text-xs text-muted-foreground">
        {q.data?.note}
        {by === "model" && " Each turn is counted whole under the model of its last answer: a turn whose answers used more than one model (a fallback, a subagent’s) is not split between them."}
      </p>
    </div>
  );
}

// ------------------------------------------------------------------------------------------------- budgets

/** A figure without its unit, for "X of Y units". */
const bare = (m: Budget["measure"], n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : whole(Math.round(n));
const amount = (m: Budget["measure"], n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : m === "tokens" ? `${whole(Math.round(n))} tokens` : `${whole(Math.round(n))} turns`;
function scopeWords(scope: string, orgName: (id: string) => string): string {
  if (scope === "item") return "Each work item";
  const [kind, rest] = [scope.slice(0, scope.indexOf(":")), scope.slice(scope.indexOf(":") + 1)];
  if (kind === "account") return `Account ${rest}`;
  if (kind === "org") return `Organization ${orgName(rest)}`;
  if (kind === "workflow") return `Workflow ${rest}`;
  return scope;
}
const PERIOD_WORDS: Record<Budget["period"], string> = { day: "a day", week: "a week", month: "a month", total: "in all" };

function BudgetList() {
  const q = useQuery<Budgets>({ queryKey: ["budgets"], refetchOnMount: "always", queryFn: () => api("GET", "/api/budgets") });
  const orgs = useOrgs().data?.orgs ?? [];
  const orgName = (id: string) => orgs.find((o) => o.id === id)?.name ?? id;
  const [editing, setEditing] = useState<{ budget: Budget | null } | null>(null);
  const [allowing, setAllowing] = useState<Budget | null>(null);
  const [dialog, confirm] = useConfirm();
  const list = q.data?.budgets ?? [];
  const remove = async (b: Budget) => {
    const yes = await confirm({ name: "budget-remove", danger: true, yes: "Remove budget", title: `Remove the budget ${b.id}?`,
      body: "Nothing is checked against it from the next turn on. What the meter counted stays." });
    if (yes) await send(`/api/budgets/${encodeURIComponent(b.id)}/remove`, {}, KEYS);
  };
  return (
    <>
      <ProblemNote problem={q.data?.problem} />
      <ListCard id="budget-list" title="Budgets" count={q.data ? list.length : undefined}
        actions={<Button id="budget-add" className="wb-glow wb-press h-10 rounded-full px-5" onClick={() => setEditing({ budget: null })}><Plus className="size-4" /> Add budget</Button>}>
        <p className="-mt-1 px-5 pb-3 text-sm text-muted-foreground">Each is checked before a turn starts. A turn that has started runs to its end, so a budget can be passed by the turn that crosses it.</p>
        {q.isError ? <ErrorState name="budgets" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : q.isPending ? <LoadingRows rows={3} label="Loading budgets" />
          : list.length === 0 ? (
            <EmptyState icon={<Gauge className="size-5" />} title="No budget yet"
              body="Set a limit in dollars, tokens or turns for an account, an organization, a workflow or each work item. Workroom checks it before each turn."
              action={<Button variant="outline" className="h-10 rounded-full" onClick={() => setEditing({ budget: null })}><Plus className="size-4" /> Add budget</Button>} />
          ) : (
            <ul className="divide-y border-t">
              {list.map((b) => (
                <BudgetRow key={b.id} b={b} scope={scopeWords(b.scope, orgName)}
                  onEdit={() => setEditing({ budget: b })} onAllow={() => setAllowing(b)} onRemove={() => void remove(b)} />
              ))}
            </ul>
          )}
      </ListCard>
      {editing && <BudgetDialog budget={editing.budget} onClose={() => setEditing(null)} />}
      {allowing && <AllowDialog budget={allowing} onClose={() => setAllowing(null)} />}
      {dialog}
    </>
  );
}

function StatePill({ s }: { s: Partial<Status> }) {
  if (s.state === "stopped") return <Pill tone="red" icon={OctagonX}>Stopped</Pill>;
  if (s.state === "allowed") return <Pill tone="amber" icon={Unlock}>{whole(s.allowed_turns_left)} more {s.allowed_turns_left === 1 ? "turn" : "turns"} allowed</Pill>;
  if (s.state === "warn") return <Pill tone="amber" icon={CircleAlert}>Near its limit</Pill>;
  if (s.spent === null) return <Pill icon={CircleAlert}>Nothing to count</Pill>;
  return <Pill tone="green" icon={CircleCheck}>Within limit</Pill>;
}

/** Used against the limit, with the point where it warns marked on the track. */
function Meter({ s, warnAt, label }: { s: Partial<Status>; warnAt: number; label: string }) {
  const pct = s.percent ?? 0;
  const fill = s.state === "stopped" || s.state === "allowed" ? "bg-wb-s-red" : s.state === "warn" ? "bg-wb-s-amber" : "bg-primary";
  return (
    <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(100, pct)} aria-valuetext={`${pct}% used, warns at ${warnAt}%`}
      className="relative h-2 rounded-full bg-muted">
      <div className={cn("h-full rounded-full", fill)} style={{ width: `${Math.min(100, Math.max(pct, pct > 0 ? 1 : 0))}%` }} />
      {warnAt < 100 && <span aria-hidden className="absolute -top-1 h-4 w-0.5 rounded-full bg-foreground/40" style={{ left: `${warnAt}%` }} title={`Warns at ${warnAt}%`} />}
    </div>
  );
}

function BudgetRow({ b, scope, onEdit, onAllow, onRemove }: { b: Budget; scope: string; onEdit: () => void; onAllow: () => void; onRemove: () => void }) {
  const stopped = b.state === "stopped" || b.state === "allowed" || (b.items ?? []).some((i) => i.state === "stopped" || i.state === "allowed");
  const ends = b.period === "total" ? "No period: all of the meter" : b.period_end_shown ? `Starts again ${b.period_end_shown}` : (b.items?.[0]?.period_end_shown ? `Starts again ${b.items[0].period_end_shown}` : "");
  return (
    <li data-budget={b.id} className="relative grid gap-3 px-5 py-4 md:grid-cols-[minmax(0,15rem)_minmax(0,1fr)_auto] md:items-center md:gap-6">
      <div className="min-w-0 pr-10 md:pr-0">
        <div className="truncate font-semibold" title={scope}>{scope}</div>
        <div className="mt-0.5 flex flex-wrap gap-x-2 text-xs text-muted-foreground">
          <span className="font-mono">{b.id}</span><span aria-hidden>·</span>
          <span className="wb-num">{amount(b.measure, b.limit)} {PERIOD_WORDS[b.period]}</span>
          {b.tz && <><span aria-hidden>·</span><span className="font-mono">{b.tz}</span></>}
        </div>
      </div>
      <div className="min-w-0 space-y-2">
        {b.items ? <ItemMeters b={b} /> : (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="wb-num text-sm">
                {b.spent === null || b.spent === undefined ? <span className="text-muted-foreground">Nothing it can count was reported</span>
                  : <><b className="font-display text-base font-bold tracking-tight">{bare(b.measure, b.spent)}</b> <span className="text-muted-foreground">of {amount(b.measure, b.limit)}{b.percent !== null && b.percent !== undefined ? ` · ${b.percent}%` : ""}</span></>}
              </span>
              <StatePill s={b} />
            </div>
            <Meter s={b} warnAt={b.warn_at} label={`${b.id} used`} />
          </>
        )}
        <div className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
          <span>Warns at {b.warn_at}%</span>
          {ends && <span>{ends}</span>}
        </div>
        {b.problem && <p className="text-xs text-destructive">{b.problem}</p>}
        {b.cannot_measure && <p className="text-xs text-wb-s-amber">It cannot count this account’s turns: {b.cannot_measure}. A budget in turns always can.</p>}
        {(b.unmeasured ?? []).map((u) => (
          <p key={`${u.account}${u.why}`} className="text-xs text-muted-foreground">{whole(u.turns)} {u.turns === 1 ? "turn" : "turns"} of {u.account} not counted: {u.why}</p>
        ))}
      </div>
      <div className="flex items-center gap-2">
        {stopped && <Button variant="outline" className="wb-press h-10 rounded-full" onClick={onAllow} id={`budget-allow-${b.id}`}><Unlock className="size-4" /> Allow more turns</Button>}
        <div className="absolute right-3 top-3 md:static">
          <RowMenu label={`More for the budget ${b.id}`} actions={[
            { label: "Edit", icon: Pencil, run: onEdit, id: `budget-edit-${b.id}` },
            // A budget of each item lets turns past it for one item: with no item counted yet, there is none to choose.
            ...(!stopped && !(b.items && !b.items.length) ? [{ label: "Allow more turns", icon: Unlock, run: onAllow, id: `budget-allow-menu-${b.id}` }] : []),
            { label: "Remove", icon: Trash2, run: onRemove, danger: true, id: `budget-remove-${b.id}` },
          ]} />
        </div>
      </div>
    </li>
  );
}

function ItemMeters({ b }: { b: Budget }) {
  const items = b.items ?? [];
  if (!items.length) return <p className="text-sm text-muted-foreground">No item has used any of it yet. Each item is counted by itself.</p>;
  return (
    <ul className="space-y-2.5">
      {items.slice(0, 4).map((it) => (
        <li key={it.item} className="space-y-1">
          <div className="flex items-center justify-between gap-2 text-sm">
            <span className="wb-num">Item #{it.item} · <span className="text-muted-foreground">{bare(b.measure, it.spent)} of {amount(b.measure, b.limit)}</span></span>
            <StatePill s={it} />
          </div>
          <Meter s={it} warnAt={b.warn_at} label={`Item ${it.item} of ${b.id}`} />
        </li>
      ))}
      {items.length > 4 && <li className="text-xs text-muted-foreground">and {items.length - 4} more items</li>}
    </ul>
  );
}

// ------------------------------------------------------------------------------------------------- the forms

type ScopeKind = "account" | "org" | "workflow" | "item";
type BForm = { id: string; scopeKind: ScopeKind; account: string; org: string; workflow: string; measure: Budget["measure"]; limit: string; period: Budget["period"]; tz: string; warn_at: string };

function formOf(b: Budget | null): BForm {
  const f: BForm = { id: "", scopeKind: "account", account: "", org: "default", workflow: "", measure: "usd", limit: "", period: "month", tz: "", warn_at: "80" };
  if (!b) return f;
  const [kind, rest] = b.scope === "item" ? ["item", ""] : [b.scope.slice(0, b.scope.indexOf(":")), b.scope.slice(b.scope.indexOf(":") + 1)];
  const sk = kind as ScopeKind;
  return {
    ...f, id: b.id, scopeKind: sk, measure: b.measure, period: b.period, limit: String(b.limit), tz: b.tz ?? "", warn_at: String(b.warn_at),
    account: sk === "account" ? rest : "", org: sk === "org" ? rest : sk === "workflow" ? rest.split("/")[0] : "default",
    workflow: sk === "workflow" ? rest.split("/").slice(1).join("/") : "",
  };
}
const scopeOf = (f: BForm) => (f.scopeKind === "item" ? "item" : f.scopeKind === "account" ? `account:${f.account}` : f.scopeKind === "org" ? `org:${f.org}` : `workflow:${f.org}/${f.workflow}`);
const bodyOf = (f: BForm) => ({ scope: scopeOf(f), measure: f.measure, limit: f.limit.trim(), period: f.period, tz: f.tz.trim(), warn_at: f.warn_at.trim() });

function BudgetDialog({ budget, onClose }: { budget: Budget | null; onClose: () => void }) {
  const editing = budget !== null;
  const start = useMemo(() => formOf(budget), [budget]);
  const [f, setF] = useState<BForm>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const set = <K extends keyof BForm>(k: K, v: BForm[K]) => setF((s) => ({ ...s, [k]: v }));
  const accounts = useQuery<{ accounts: { id: string; label: string; kind_name: string }[] }>({ queryKey: ["accounts"], queryFn: () => api("GET", "/api/accounts") });
  const orgs = useOrgs().data?.orgs ?? [];
  const workflows = useQuery<{ workflows: { id: string; name: string }[] }>({
    queryKey: ["budget-workflows", f.org], enabled: f.scopeKind === "workflow" && !!f.org,
    queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(f.org)}/workflows`),
  });
  const missing: Partial<Record<keyof BForm, string>> = {};
  if (tried) {
    if (!editing && !f.id.trim()) missing.id = "Give it a short id, such as claude-month.";
    if (f.scopeKind === "account" && !f.account) missing.account = "Choose the account it counts.";
    if (f.scopeKind === "workflow" && !f.workflow) missing.workflow = "Choose the workflow it counts.";
    if (!f.limit.trim()) missing.limit = "Say how much: a number above 0.";
  }
  const save = async () => {
    setTried(true); setRefused(null);
    const f2 = f;
    if (!f2.limit.trim() || (!editing && !f2.id.trim()) || (f2.scopeKind === "account" && !f2.account) || (f2.scopeKind === "workflow" && !f2.workflow)) return;
    setBusy(true);
    const body: Record<string, string> = bodyOf(f2);
    let res;
    if (editing) {
      const before = bodyOf(start) as Record<string, string>;
      const changed = Object.fromEntries(Object.entries(body).filter(([k, v]) => v !== before[k]));
      if (!Object.keys(changed).length) { setBusy(false); onClose(); return; }
      res = await send(`/api/budgets/${encodeURIComponent(budget.id)}`, changed, KEYS);
    } else {
      res = await send("/api/budgets", { id: f2.id.trim(), ...Object.fromEntries(Object.entries(body).filter(([, v]) => v !== "")) }, KEYS);
    }
    setBusy(false);
    if (res.r) onClose(); else setRefused(res.error);
  };
  const unit = f.measure === "usd" ? "US dollars" : f.measure === "tokens" ? "tokens" : "turns";
  return (
    <FormDialog id="budget-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit the budget ${budget.id}` : "Add budget"} submit={editing ? "Save" : "Add budget"}
      description="A limit on what agents use. It is checked before each turn it counts, from the next one; a running turn is never ended for it.">
      {!editing && (
        <Field label="Id" error={missing.id} hint="Lower-case letters, digits and dashes.">
          {(p) => <TextInput {...p} name="id" mono autoComplete="off" spellCheck={false} placeholder="claude-month" value={f.id} onChange={(e) => set("id", e.target.value)} />}
        </Field>
      )}
      <div className="grid gap-2">
        <span className="text-sm font-semibold">What it counts</span>
        <Segmented name="scope" label="What it counts" value={f.scopeKind} onChange={(v) => set("scopeKind", v)}
          options={[{ value: "account", label: "An account" }, { value: "org", label: "An organization" }, { value: "workflow", label: "A workflow" }, { value: "item", label: "Each item" }]} />
        {f.scopeKind === "account" && (
          <Choice label="Account" error={missing.account}>
            <Picker name="budget-account" label="Account" placeholder="Choose an account" value={f.account} onChange={(v) => set("account", v)} className="h-10 max-w-none"
              options={(accounts.data?.accounts ?? []).map((a) => ({ value: a.id, label: a.label, description: `${a.id} · ${a.kind_name}` }))} />
          </Choice>
        )}
        {(f.scopeKind === "org" || f.scopeKind === "workflow") && (
          <Choice label="Organization">
            <Picker name="budget-org" label="Organization" value={f.org} onChange={(v) => setF((s) => ({ ...s, org: v, workflow: "" }))} className="h-10 max-w-none"
              options={orgs.map((o) => ({ value: o.id, label: o.name, description: o.id }))} />
          </Choice>
        )}
        {f.scopeKind === "workflow" && (
          <Choice label="Workflow" error={missing.workflow}>
            <Picker name="budget-workflow" label="Workflow" placeholder={workflows.isPending ? "Loading…" : "Choose a workflow"} value={f.workflow} onChange={(v) => set("workflow", v)} className="h-10 max-w-none"
              options={(workflows.data?.workflows ?? []).map((w) => ({ value: w.id, label: w.name, description: w.id }))} />
          </Choice>
        )}
        {f.scopeKind === "item" && <p className="text-xs text-muted-foreground">The limit holds for every work item, and each is counted by itself.</p>}
      </div>
      <div className="grid gap-2">
        <span className="text-sm font-semibold">Measured in</span>
        <Segmented name="measure" label="Measured in" value={f.measure} onChange={(v) => set("measure", v)}
          options={[{ value: "usd", label: "Dollars" }, { value: "tokens", label: "Tokens" }, { value: "turns", label: "Turns" }]} />
        <p className="text-xs text-muted-foreground">{f.measure === "usd" ? "The cost the program reported; Claude Code’s is its own estimate. A program that reports none is not counted." : f.measure === "tokens" ? "In, out and cache, as the program reported them." : "Turns of an agent, whatever they used: always countable."}</p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Limit" error={missing.limit} hint={`In ${unit}${f.measure === "usd" ? "" : ", a whole number"}.`}>
          {(p) => <TextInput {...p} name="limit" mono inputMode="decimal" placeholder={f.measure === "usd" ? "50" : f.measure === "tokens" ? "2000000" : "100"} value={f.limit} onChange={(e) => set("limit", e.target.value)} />}
        </Field>
        <Field label="Warn at" optional hint="A percent of the limit; 80 when left empty.">
          {(p) => <TextInput {...p} name="warn_at" mono inputMode="numeric" placeholder="80" value={f.warn_at} onChange={(e) => set("warn_at", e.target.value)} />}
        </Field>
      </div>
      <div className="grid gap-2">
        <span className="text-sm font-semibold">Period</span>
        <Segmented name="period" label="Period" value={f.period} onChange={(v) => set("period", v)}
          options={[{ value: "day", label: "Day" }, { value: "week", label: "Week" }, { value: "month", label: "Month" }, { value: "total", label: "All time" }]} />
      </div>
      {f.period !== "total" && (
        <Field label="Time zone" optional hint="Where its days start at midnight, such as Europe/Berlin or UTC. Left empty, this machine’s own.">
          {(p) => <TextInput {...p} name="tz" mono autoComplete="off" spellCheck={false} placeholder="UTC" value={f.tz} onChange={(e) => set("tz", e.target.value)} />}
        </Field>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}

function Choice({ label, error, children }: { label: string; error?: string; children: React.ReactNode }) {
  return (
    <div className="grid gap-1.5">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      {children}
      {error && <p role="alert" className="text-xs font-medium text-destructive">{error}</p>}
    </div>
  );
}

function AllowDialog({ budget, onClose }: { budget: Budget; onClose: () => void }) {
  const stuck = (budget.items ?? []).filter((i) => i.state === "stopped" || i.state === "allowed");
  const [turns, setTurns] = useState("3");
  const [item, setItem] = useState(stuck[0] ? String(stuck[0].item) : "");
  const [busy, setBusy] = useState(false);
  const [tried, setTried] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const n = Number(turns);
  const bad = !/^\d+$/.test(turns.trim()) || n < 1 || n > 1000;
  // A budget of each item lets turns past it for one item, which the person chooses: no item is not item 0.
  const noItem = !!budget.items && !item;
  const save = async () => {
    setRefused(null); setTried(true);
    if (bad || noItem) return;
    setBusy(true);
    const { r, error } = await send(`/api/budgets/${encodeURIComponent(budget.id)}/allow`, budget.items ? { turns: n, item: Number(item) } : { turns: n }, KEYS);
    setBusy(false);
    if (r) onClose(); else setRefused(error);
  };
  return (
    <FormDialog id="allow-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} submit="Allow"
      title="Allow more turns" description={<>Let a few more turns that <span className="font-mono">{budget.id}</span> counts start past its limit, in the period it is in now. It is written to the record. To change the limit itself, edit the budget.</>}>
      {budget.items && (
        <Choice label="For which item" error={tried && noItem ? (budget.items.length ? "Choose the item to let past it." : "No item has used any of it in this period, so there is none to let past it.") : undefined}>
          <Picker name="allow-item" label="Item" placeholder="Choose an item" value={item} onChange={setItem} className="h-10 max-w-none"
            options={budget.items.map((i) => ({ value: String(i.item), label: `Item #${i.item}`, description: `${amount(budget.measure, i.spent)} used` }))} />
        </Choice>
      )}
      <Field label="Turns" error={bad ? "A whole number from 1 to 1000." : null} hint="Then send your message again, or move the item again.">
        {(p) => <TextInput {...p} name="turns" mono inputMode="numeric" value={turns} onChange={(e) => setTurns(e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}
