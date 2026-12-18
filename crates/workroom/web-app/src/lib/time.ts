// Times as the page writes them. The program gives times in seconds since 1970; each function says what it writes.
import { useEffect, useState } from "react";

/** The time of day, as the browser writes it with seconds: "14:03:27". */
export const clockTime = (ts?: number | null) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
/** The hour and minute, as the browser writes them: "14:03". Nothing for no time. */
export const hm = (ts?: number | null) => (ts ? new Date(ts * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "");
/** How long ago, in the fewest letters, for a list's corner: "42s", "5m", "3h", "2d". A time still to come is "0s";
 *  nothing for no time, where a missing time once read as some 20,000 days. `rel` says the same in words. */
export const ago = (ts?: number | null, now = Date.now() / 1000) => {
  if (!ts) return "";
  const s = Math.max(0, Math.floor(now) - ts);
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : s < 86400 ? `${Math.floor(s / 3600)}h` : `${Math.floor(s / 86400)}d`;
};
/** A short local date and time: "Dec 17, 2026, 14:03". */
export const dateTime = (ts: number) => new Date(ts * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
/** When something waits until: the time, and the date too when it is not today. */
export function restEnds(ts: number) {
  const d = new Date(ts * 1000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" })} ${time}`;
}

/** A time a program gave, in seconds or as an ISO 8601 date ("2026-12-20T07:23:36Z"), as `dateTime` writes it; words
 *  that are no time are kept as they came. */
export function resetWords(at: number | string): string {
  if (typeof at === "number") return dateTime(at);
  const ms = /^\d{4}-\d{2}-\d{2}T/.test(at) ? Date.parse(at) : NaN;
  return Number.isNaN(ms) ? at : dateTime(ms / 1000);
}

/** How far a time is from now, in short words: "in 3 h 20 min", "5 min ago", "just now". `ago` is the fewest letters. */
export function rel(ts: number, now = Date.now() / 1000): string {
  const d = ts - now, a = Math.abs(d);
  if (a < 60) return d >= 0 ? "in under a minute" : "just now";
  let words: string;
  if (a < 3600) words = `${Math.floor(a / 60)} min`;
  else if (a < 6 * 3600) { const h = Math.floor(a / 3600), m = Math.floor((a % 3600) / 60); words = m ? `${h} h ${m} min` : `${h} h`; }
  else if (a < 48 * 3600) words = `${Math.round(a / 3600)} h`;
  else words = `${Math.round(a / 86400)} days`;
  return d >= 0 ? `in ${words}` : `${words} ago`;
}

/** The clock in milliseconds, read again every `everyMs` while `on`, for what counts up or down on screen. */
export function useNow(everyMs: number, on = true) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(t);
  }, [everyMs, on]);
  return now;
}

/** How long the task's agent has worked, by one clock (`now`, in seconds) for every place that says it: `current`, the
 *  turn running now, from its start (from when the task began working while the page has no row of that turn yet);
 *  `total`, every turn's time, that one included. Whole seconds, so both say the same while one turn has run. */
type Turn = { state: string; started_ts: number; ended_ts?: number | null };
export function timeSpent(v: { task: { state: string; state_ts?: number | null }; turns?: Turn[] }, now: number): { current: number; total: number } {
  const task = v.task;
  const turns = v.turns ?? [];
  const working = task.state === "working";
  const run = [...turns].reverse().find((t) => t.state === "running");
  const current = working ? Math.max(0, Math.floor(now - (run?.started_ts ?? task.state_ts ?? now))) : 0;
  const before = turns.filter((t) => !(working && t === run))
    .reduce((n, t) => n + Math.max(0, (t.ended_ts || (t.state === "running" ? now : t.started_ts)) - t.started_ts), 0);
  return { current, total: Math.floor(before) + current };
}
/** A time worked, as the working line and the details both write it: "32s", "4m 05s". */
export const spentWords = (s: number) => (s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`);
