import { useSyncExternalStore } from "react";

// /api/state: the projects, the tasks, the agent and its rules. app.js reads it and hands each new copy here, until
// the page's shell moves to React too.
export type AppState = any; // eslint-disable-line @typescript-eslint/no-explicit-any
let state: AppState = null;
const fns = new Set<() => void>();
export function setAppState(st: AppState) { state = st; for (const fn of fns) fn(); }
export const getAppState = () => state;
export function useAppState(): AppState {
  return useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => state);
}
