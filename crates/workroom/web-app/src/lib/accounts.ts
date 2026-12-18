// Accounts: the logins, API keys and model servers agents run as, as GET /api/accounts lists them, and how each stands.
import type { ComponentType } from "react";
import { CircleAlert, CircleCheck, CircleDashed, CircleHelp, Hourglass, ShieldCheck, Terminal } from "lucide-react";
import type { Tone } from "@/components/app/pill";
import type { PickOption } from "@/components/workbench/picker";
import { dateTime, restEnds } from "./time";
import { send } from "./api";

export type Key = { set: boolean; usable: boolean; last4?: string; set_at?: number; host?: string; port?: number; header?: string; why?: string };
export type Quota = { name?: string; used?: number; limit?: number; remaining?: number; used_percent?: number; remaining_fraction?: number; resets?: number | string };
type AccountUsage = {
  known: boolean; why?: string; source?: string; signed_in?: boolean; method?: string | null; expires?: string | null;
  quotas?: Quota[]; server_answers?: boolean; status?: number; ok?: boolean; connects?: boolean;
  /** The models a model server lists, and whether the account's model is one of them; absent when it lists none. */
  models?: string[]; model_listed?: boolean;
};

/** The words for a model server that does not list the account’s model. */
export function modelNotListed(model: string | null | undefined, offers: string[] | undefined): string {
  return offers?.length
    ? `The server does not list ${model ?? "its model"}; it offers ${offers.join(", ")}. A task that asks for it may be refused: check the name.`
    : `The server lists no model, so ${model ?? "its model"} may not be one it serves: check the name.`;
}
export type Account = {
  id: string; label: string; kind: string; kind_name: string; default: boolean; program: string | null; found: boolean;
  version: string | null; version_error: string | null; version_output?: string | null; login_dir: string | null; sign_in_file: string | null;
  signed_in: "yes" | "no" | "unknown" | "none"; base_url: string | null; model: string | null; api: string | null;
  key_header: string | null; context_tokens: number | null;
  /** An open ACP agent's account (a named profile): the words that start its program and its network list. */
  args?: string; egress?: string; key: Key | null; usage: AccountUsage; sign_in_method: string | null;
  expires: string | null; sign_in_unknown_why: string | null; sign_in_command: string | null; offered: boolean;
  always_offered: boolean;
  /** agent.kinds names it: the Offered switch shows and changes this. `offered` is also true where a project's own
   *  agent (its agent.kind) or its own agent.kinds runs it. */
  in_agent_kinds?: boolean;
  /** Whether the Offered switch can change it (no ACP agent's login has one). */
  offer_switch?: boolean;
  /** What new work runs as when nobody chooses (agent.default, else the default login). */
  new_work_default?: boolean;
  /** Agents get no sign-in of it (agent.login_file is none), whatever its program says of this machine. */
  sign_in_hidden?: boolean;
  /** What the page can run for it (POST /api/accounts/ID/run): its program's own sign-in and update, and for a kind's
   *  own login whose program is not on this machine, the maker's one-line installer, or else the maker's page. */
  can_sign_in?: boolean; can_update?: boolean; install_line?: string | null; install_docs?: string | null;
  /** Until when it rests after reaching its usage limit (Unix seconds), and the limit's window; null when it does not. */
  resting_until?: number | null; resting_kind?: string | null;
};
export type Accounts = { accounts: Account[]; consent_needed: boolean; problem: string | null; kinds: KindFacts[] };

/** What Workroom knows of an agent program's kind, as GET /api/accounts and GET /api/agent-programs give it: the ways
 *  an account of it reaches its model, whether a second login of it has a folder of its own (with that folder's
 *  variable and usual place), whether it runs only on a model server of the person's own, and its program's usual
 *  name (null for "any ACP agent", whose program must be given). */
export type KindFacts = {
  kind: string; name: string; ways: Way[]; movable_login: boolean; login_dir_variable: string | null; login_dir: string | null;
  needs_model_server: boolean; program: string | null;
};
/** The kinds an account can reach its model by this way, in Workroom's order. */
export const kindsFor = (kinds: KindFacts[], way: Way) => kinds.filter((k) => k.ways.includes(way));

// ------------------------------------------------------------------ how an account stands

/** How an account reaches its model: a sign-in of the person's own, an API key, or a model server. */
export type Way = "signin" | "key" | "server";
export const wayOf = (a: Pick<Account, "api" | "key_header" | "key" | "base_url">): Way =>
  a.api || a.key_header || a.key ? "key" : a.base_url ? "server" : "signin";

/** Signed in, or needs no sign-in: what new work can run as without the person doing more. */
export const signedIn = (a: Pick<Account, "signed_in">) => a.signed_in === "yes" || a.signed_in === "none";

export type Readiness = { tone: Tone; icon: ComponentType<{ className?: string }>; words: string; why: string };

/** Whether an account can run a turn now, in the same words wherever it is shown: Accounts' rows, an agent's card and
 *  panel, the choice of what an example's agents run as. */
export function readiness(a: Account): Readiness {
  if (!a.found) return { tone: "muted", icon: CircleDashed, words: "Not installed", why: a.version_error ?? `${a.kind_name} is not installed on this machine.` };
  if (a.resting_until) return { tone: "amber", icon: Hourglass, words: `Resting until ${restEnds(a.resting_until)}`,
    why: `It reached its usage limit${a.resting_kind ? ` (${a.resting_kind})` : ""}. No turn starts on it until then, and a turn the limit cut starts again by itself.` };
  const way = wayOf(a);
  if (way === "signin") {
    if (a.sign_in_hidden) return { tone: "amber", icon: CircleAlert, words: "No sign-in for agents", why: a.sign_in_unknown_why ?? "" };
    if (a.signed_in === "yes") return { tone: "green", icon: CircleCheck, words: "Signed in", why: a.sign_in_method ?? `${a.label} is signed in.` };
    if (a.signed_in === "no") return { tone: "amber", icon: CircleAlert, words: "Not signed in", why: a.sign_in_command ? `Sign it in: ${a.sign_in_command}` : "" };
    return { tone: "muted", icon: CircleHelp, words: "Sign-in not known", why: a.sign_in_unknown_why ?? "The program cannot say; a turn says if its sign-in does not work." };
  }
  if (way === "key") {
    const k = a.key;
    if (k?.usable) return { tone: "green", icon: ShieldCheck, words: `Key set${k.last4 ? ` ··${k.last4}` : ""}`, why: k.set_at ? `Set ${dateTime(k.set_at)}` : "" };
    if (k?.set) return { tone: "red", icon: CircleAlert, words: "Key not usable", why: k.why ?? "" };
    return { tone: "amber", icon: CircleAlert, words: "No key yet", why: "Its account has no API key set yet: set one on Accounts." };
  }
  const u = a.usage;
  if (u.server_answers && u.ok && u.model_listed === false) return { tone: "amber", icon: CircleAlert, words: "Model not listed", why: modelNotListed(a.model, u.models) };
  if (u.server_answers) return { tone: u.ok ? "green" : "amber", icon: u.ok ? CircleCheck : CircleAlert, words: u.ok ? "Server answers" : `Server said ${u.status}`, why: u.source ?? "" };
  if (u.connects !== undefined) return { tone: u.connects ? "green" : "red", icon: u.connects ? CircleCheck : CircleAlert, words: u.connects ? "Port open" : "No connection", why: u.why ?? "" };
  return { tone: "red", icon: CircleAlert, words: "Not answering", why: u.why ?? "" };
}

/** An agent program as a choice in a picker: its name, and whether this machine has it. */
export function programOption(kind: string, name: string, p: { found: boolean; version: string | null } | undefined): PickOption {
  return { value: kind, label: name, icon: Terminal,
    description: !p ? (kind === "acp" ? "Needs a program named in the settings" : undefined) : p.found ? (p.version ?? "Installed") : "Not installed on this machine" };
}

// ------------------------------------------------------------------ what new work runs as

/** Makes new work run as it when nobody chooses (agent.default), from Accounts' "Use for new work" and setup's account
 *  step alike. Only an offered account can be the default, so one that is not is offered first. The default login (of
 *  the default login's program, agent.kind) is the default with nothing set: the setting is taken out rather than
 *  naming it. */
export async function runNewWorkAs(a: Pick<Account, "id" | "offered" | "always_offered">): Promise<boolean> {
  const keys = [["accounts"], ["agent-programs"], ["settings"]];
  if (!a.offered && !a.always_offered) {
    const o = await send(`/api/accounts/${encodeURIComponent(a.id)}/offer`, { offer: true }, keys, null);
    if (!o.r) return false;
  }
  const { r } = await send("/api/settings", a.always_offered ? { key: "agent.default", unset: true } : { key: "agent.default", value: a.id }, keys);
  return !!r;
}
