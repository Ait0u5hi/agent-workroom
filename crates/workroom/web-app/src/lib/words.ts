// Small helpers for the page's words: times, money, plurals, task states, the check.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { getAppState } from "./appState";

export const capital = (x: unknown) => String(x ?? "").replace(/^./, (c) => c.toUpperCase());
export const lower1 = (s: unknown) => String(s ?? "").replace(/^./, (c) => c.toLowerCase());
export const quoted = (s: unknown) => `“${String(s ?? "").length > 60 ? `${String(s).slice(0, 60)}…` : (s ?? "")}”`;
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
export const when = (ts?: number | null) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
export const hm = (ts?: number | null) => (ts ? new Date(ts * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "");
export const short = (sha?: string | null) => (sha ?? "").slice(0, 10);
export const seconds = (ms?: number | null) => `${Math.round((ms ?? 0) / 100) / 10} s`;
export const money = (x?: number | null) => (x ? `$${Number(x).toFixed(4)}` : "");
export const ordinal = (n: number) => ["first", "second", "third", "fourth", "fifth"][n - 1] ?? `${n}th`;
export const kTokens = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(n % 1e6 ? 1 : 0)}M` : n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));
export const ago = (ts?: number | null) => {
  const s = Math.max(0, Math.floor(Date.now() / 1000) - (ts || 0));
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : s < 86400 ? `${Math.floor(s / 3600)}h` : `${Math.floor(s / 86400)}d`;
};

// A path inside a session's work copy is shown from the work copy's top: the long folder name in front of it is the
// sandbox's and says nothing to a reader.
export function local(text: unknown): string {
  const home = getAppState()?.home;
  if (typeof text !== "string") return (text as string) ?? "";
  if (!home) return text;
  return text.replaceAll(new RegExp(`${home.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}/sessions/s\\d+/work/?`, "g"), "");
}
export const agentName = (role?: string) => (role === "reviewer" ? "Reviewer" : capital(getAppState()?.agent?.id ?? "agent"));

// Where a task stands. A task whose agent asks something waits on the person, whatever its state says; a turn that
// failed leaves the task waiting too, with nothing new to review or finish.
// A quick chat that answered is not waiting on the person as a task's work is.
export const CHAT_IDLE: [string, string] = ["answered", ""];
export const STATE_WORDS: Record<string, [string, string]> = { new: ["not started", ""], working: ["agent working", "info"], reviewing: ["under review", "info"], idle: ["ready for you", "warn"], reviewed: ["reviewed", "ok"], merged: ["finished", "ok"], discarded: ["discarded", ""] };
export const turnFailed = (t: any) => ["idle", "reviewed"].includes(t.state) && t.last_turn?.state === "failed";
export function stageOf(t: any) {
  if (t.pending > 0) return "asks";
  if (t.state === "new") return "new";
  if (["working", "reviewing"].includes(t.state)) return "running";
  if (turnFailed(t)) return "failed";
  // A quick chat that answered waits on nothing: it is read when the person comes back to it.
  if (t.chat && ["idle", "reviewed"].includes(t.state)) return "chat";
  if (t.state === "idle" || t.state === "reviewed") return t.review && t.review_current ? "reviewed" : "yours";
  if (t.state === "merged") return "finished";
  return "other";
}
export function failWords(turn: any) {
  const why = String(turn?.outcome ?? "").split("; ")[0];
  return why ? `The agent's last turn failed: ${why}.` : "The agent's last turn failed.";
}

export const CHECK_WORDS: Record<string, [string, string]> = { running: ["check running", "info"], passed: ["check passed", "ok"], failed: ["check failed", "bad"], error: ["check could not run", "warn"] };
// What the check on the commit a task started from says about the task's own result, in a few words.
export function baseWords(c: any, b: any) {
  if (!c || c.state === "passed" || c.state === "running" || !b || b.state === "running" || b.command !== c.command) return "";
  return b.state === "passed" ? `It passed on ${short(b.head).slice(0, 7)}, where the task started.`
    : `It did not pass on ${short(b.head).slice(0, 7)} either, where the task started: the failure may not be this task's.`;
}
