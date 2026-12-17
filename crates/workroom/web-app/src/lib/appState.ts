import { useSyncExternalStore } from "react";
import { api } from "./api";
import { getConsent, loadConsent } from "./consent";

// /api/state: the projects, the tasks, the agent and its rules. Read when the page opens, again soon after each live
// event that changes it, and again after each action the person takes.
export type AppState = any; // eslint-disable-line @typescript-eslint/no-explicit-any
let state: AppState = null;
const fns = new Set<() => void>();
export function setAppState(st: AppState) { state = st; for (const fn of fns) fn(); }
export const getAppState = () => state;
export function useAppState(): AppState {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => state);
}
export async function loadState(): Promise<AppState> {
  const st = await api("GET", "/api/state");
  setAppState(st);
  // "Before you start" asks again after a change made anywhere (an account added, a setting, the terminal), or was read
  // in another tab: the banner follows at once, without a reload. The dialog itself opens when an agent is to start.
  const c = getConsent();
  if (c && typeof st?.consent_needed === "boolean" && st.consent_needed === !!c.accepted) loadConsent(false).catch(() => {});
  return st;
}
// Several events in a row ask for the state once.
let timer: ReturnType<typeof setTimeout> | undefined;
export function reloadSoon() {
  clearTimeout(timer);
  timer = setTimeout(() => loadState().catch(() => {}), 120);
}
