// Accounts: the logins, API keys and model servers agents run as, as GET /api/accounts lists them.

export type Key = { set: boolean; usable: boolean; last4?: string; set_at?: number; host?: string; port?: number; header?: string; why?: string };
export type Quota = { name?: string; used?: number; limit?: number; remaining?: number; used_percent?: number; remaining_fraction?: number; resets?: number | string };
export type AccountUsage = {
  known: boolean; why?: string; source?: string; signed_in?: boolean; method?: string | null; expires?: string | null;
  quotas?: Quota[]; server_answers?: boolean; status?: number; ok?: boolean; connects?: boolean;
};
export type Account = {
  id: string; label: string; kind: string; kind_name: string; default: boolean; program: string | null; found: boolean;
  version: string | null; version_error: string | null; login_dir: string | null; sign_in_file: string | null;
  signed_in: "yes" | "no" | "unknown" | "none"; base_url: string | null; model: string | null; api: string | null;
  key_header: string | null; context_tokens: number | null; key: Key | null; usage: AccountUsage; sign_in_method: string | null;
  expires: string | null; sign_in_unknown_why: string | null; sign_in_command: string | null; offered: boolean;
  always_offered: boolean;
  /** What new work runs as when nobody chooses (agent.default, else the agent every project runs). */
  new_work_default?: boolean;
  /** Agents get no sign-in of it (agent.login_file is none), whatever its program says of this machine. */
  sign_in_hidden?: boolean;
  /** Until when it rests after reaching its usage limit (Unix seconds), and the limit's window; null when it does not. */
  resting_until?: number | null; resting_kind?: string | null;
};
export type Accounts = { accounts: Account[]; consent_needed: boolean; problem: string | null; kinds: { kind: string; name: string; login_dir_variable: string | null }[] };
