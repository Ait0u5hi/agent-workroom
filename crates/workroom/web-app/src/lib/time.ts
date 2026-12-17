// Times as the page writes them. The program gives times in seconds since 1970; each function says what it writes.
import { useEffect, useState } from "react";

/** The time of day, as the browser writes it with seconds: "14:03:27". */
export const clockTime = (ts?: number | null) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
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

/** How far a time is from now, in short words: "in 3 h 20 min", "5 min ago", "just now". */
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
