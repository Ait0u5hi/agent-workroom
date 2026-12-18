// What several pages read from Workroom, each under one key and one address, so a change made on one page is read again
// on every page that shows it. A page passes how eagerly it wants its copy (`refetchOnMount`, `staleTime`, `enabled`);
// the key and the address stay the same everywhere.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQueries, useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { queryClient } from "./query";
import type { Accounts, KindFacts } from "./accounts";

type Eager = { enabled?: boolean; refetchOnMount?: boolean | "always"; staleTime?: number };
const enc = encodeURIComponent;

// ------------------------------------------------------------------ a task

/** Something happened to task `id` (a live event of it), or, with no id, maybe to any task (the connection dropped):
 *  what the page keeps of it is marked out of date. Only the view that shows a task follows its events, so a task
 *  read earlier and not shown now would otherwise come back as it was when it was left (its agent still working, after
 *  its workflow stopped for the person). Nothing is read here: a view of it reads it again when it opens, and the view
 *  that is open reads it again itself. */
export function taskChanged(id?: number) {
  void queryClient.invalidateQueries({ queryKey: id ? ["task", id] : ["task"], refetchType: "none" });
}

// ------------------------------------------------------------------ checks

/** One check, as every list of checks gives it: the machine's (/api/doctor), a folder's before it is a project, the
 *  record's, and each of /api/health's. `fix` is there only when there is something to do. */
export type Check = { name: string; status: "pass" | "warn" | "fail"; words: string; fix?: string[] };
/** A list of checks: `ok` while none fails, and the worst `status`. */
export type Checks = { ok: boolean; status: Check["status"]; checks: Check[] };

// ------------------------------------------------------------------ named agents of an organization

/** A named agent as its organization's list gives it: a Markdown file with a short header in the `agents/` folder. */
export type NamedAgent = {
  id: string; ok: boolean; file?: string; problem?: string;
  name: string; about: string; kind: string; account: string; model: string; effort: string; mode: string; tools: string[]; instructions: string;
  // What it may do with messages between agents (docs/messages.md); "" is both. Absent where Workroom has no such key yet.
  messages?: string;
};
/** An organization's named agents, and the words each choice of one may take: `modes` (the first, `ask`, is what an
 *  agent does when its file names none), `messages` (the first, `both`, likewise) and `efforts`, the thinking levels
 *  any program takes (a program that says which it offers adds its own: `efforts` of /api/agent-programs). */
type OrgAgents = { agents: NamedAgent[]; kinds: { kind: string; name: string }[]; modes: string[]; messages: string[]; efforts: string[] };

/** Where an organization's agents are read and written. */
export const agentsPath = (org: string) => `/api/orgs/${enc(org)}/agents`;
const agentsQuery = (org: string) => ({ queryKey: ["org-agents", org], queryFn: () => api<OrgAgents>("GET", agentsPath(org)) });
export const useOrgAgents = (org: string, eager: Eager = {}) => useQuery<OrgAgents>({ ...agentsQuery(org), ...eager });

/** Every named agent of each of these organizations, with the organization it is of. One that did not load has none. */
export function useAgentsOf(orgs: string[], eager: Eager = {}): (NamedAgent & { org: string })[] {
  return useQueries({
    queries: orgs.map((org) => ({ ...agentsQuery(org), ...eager })),
    combine: (rs) => rs.flatMap((r, i) => (r.data?.agents ?? []).map((a) => ({ ...a, org: orgs[i] }))),
  });
}

/** An agent added, changed or removed: every list of agents is read again, New task's for each project too. */
export function againAgents(org?: string) {
  void queryClient.invalidateQueries({ queryKey: ["named-agents"] });
  return queryClient.invalidateQueries({ queryKey: org ? ["org-agents", org] : ["org-agents"] });
}

// ------------------------------------------------------------------ this machine's settings

export const useAccounts = (eager: Eager = {}) =>
  useQuery<Accounts>({ queryKey: ["accounts"], queryFn: () => api("GET", "/api/accounts"), ...eager });

/** "Check again": Workroom shows what each program said a short while ago and asks again in the background; this asks
 *  every program now (`?fresh=1`) and waits for the answers. Accounts and Agents read the same answers. */
export async function checkAgain() {
  const [accounts, programs] = await Promise.allSettled([
    api<Accounts>("GET", "/api/accounts?fresh=1"),
    api<{ agents: Program[]; kinds: KindFacts[] }>("GET", "/api/agent-programs?fresh=1"),
  ]);
  if (accounts.status === "fulfilled") queryClient.setQueryData(["accounts"], accounts.value);
  if (programs.status === "fulfilled") queryClient.setQueryData(["agent-programs"], programs.value);
}

/** An agent program of this machine, as GET /api/agent-programs reports it. */
export type Program = { kind: string; name: string; found: boolean; version: string | null; default?: boolean; [more: string]: any };
export const useAgentPrograms = (eager: Eager = {}) =>
  useQuery<{ agents: Program[]; kinds: KindFacts[] }>({ queryKey: ["agent-programs"], queryFn: () => api("GET", "/api/agent-programs"), ...eager });

export type Tool = {
  id: string; kind: "stdio" | "http"; command?: string; args?: string[]; env?: Record<string, string>; url?: string; place?: string;
  in_sandbox?: string; ok: boolean; problem?: string; agents: { org: string; id: string; name: string }[];
};
export type Tools = { tools: Tool[]; problems: { file: string; org: string; agent: string; problem: string }[]; problem: string | null; consent_needed: boolean };
export const useTools = (eager: Eager = {}) => useQuery<Tools>({ queryKey: ["mcp"], queryFn: () => api("GET", "/api/mcp"), ...eager });

type Unmeasured = { account: string; turns: number; why: string };
export type BudgetStatus = {
  spent: number | null; percent: number | null; state: "ok" | "warn" | "stopped" | "allowed"; turns: number;
  period_end_shown?: string | null; period_start_shown?: string | null; allowed_turns_left: number; unmeasured: Unmeasured[];
};
export type Budget = Partial<BudgetStatus> & {
  id: string; scope: string; measure: "usd" | "tokens" | "turns"; limit: number; period: "day" | "week" | "month" | "total";
  tz: string | null; warn_at: number; in_words: string; cannot_measure?: string; problem?: string;
  items?: (BudgetStatus & { item: number })[];
};
// `cannot`: for each account offered for tasks, why a measure cannot count its turns (null: it can), and whether a
// budget in that measure is refused outright (`usd_refused`: certain before any turn).
export type Cannot = { usd: string | null; tokens: string | null; usd_refused: boolean; tokens_refused: boolean };
export type Budgets = { budgets: Budget[]; problem: string | null; keys: string[]; cannot?: Record<string, Cannot> };
export const useBudgets = (eager: Eager = {}) => useQuery<Budgets>({ queryKey: ["budgets"], queryFn: () => api("GET", "/api/budgets"), ...eager });
