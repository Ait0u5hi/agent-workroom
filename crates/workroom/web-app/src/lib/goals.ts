// Goals: what tasks in several projects of one organization work toward (docs/goals.md). Each is a file in the
// organization's goals/ folder; a task names one when it is made, and keeps its name and notes as they were then.
// Every page that shows goals reads them here, under one key, so a goal saved on one page is read again on all.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { queryClient } from "./query";
import { useLiveReread } from "./soon";
import { stageOf } from "./words";

export type Goal = {
  id: string; ok: boolean; problem?: string; file?: string;
  name: string; about: string; status: string; notes: string;
  // Its tasks, as Workroom counts them: open ones (neither finished nor discarded) and finished ones.
  open: number; finished: number;
};
export type OrgGoals = { org: string; folder: string; goals: Goal[]; statuses: string[] };
export type AnyGoal = Goal & { org: string; org_name: string };

const enc = encodeURIComponent;
export const goalsPath = (org: string) => `/api/orgs/${enc(org)}/goals`;
type Eager = { enabled?: boolean; staleTime?: number };
export const useOrgGoals = (org: string, eager: Eager = {}) =>
  useQuery<OrgGoals>({ queryKey: ["goals", org], queryFn: () => api("GET", goalsPath(org)), ...eager });
// Every goal of every organization that can be used.
export const useAllGoals = (eager: Eager = {}) =>
  useQuery<{ goals: AnyGoal[] }>({ queryKey: ["goals", "*all"], queryFn: () => api("GET", "/api/goals"), staleTime: 10_000, ...eager });
export function againGoals() {
  void queryClient.invalidateQueries({ queryKey: ["goals"] });
}
// A goal added, changed or removed, or a task moved, is announced; the counts are read again, at most every 400 ms.
export const useGoalsLive = () => useLiveReread([["goals"]], (e) => e.kind === "state" || !!e.task_id, { ms: 400, mode: "throttle" });

// The words for a goal's status.
export const STATUS_WORDS: Record<string, [string, string]> = {
  active: ["Active", "Takes new tasks"],
  paused: ["Paused", "Takes no new tasks for now; its tasks go on"],
  done: ["Done", "Reached: takes no new tasks"],
};

// An organization's id as a task keeps it: "" is the built-in one.
const orgOfTask = (t: any) => t.org || "default";
// The tasks of a goal, from the state the page has: every one that is not discarded.
export const tasksOfGoal = (st: any, org: string, id: string): any[] =>
  (st?.tasks ?? []).filter((t: any) => t.goal === id && orgOfTask(t) === org && t.state !== "discarded");
// A goal's tasks in a line: how many wait on the person, run now, are open in all, and are finished.
export function rollUp(tasks: any[]) {
  let needs = 0, running = 0, open = 0, finished = 0;
  const projects = new Set<number>();
  for (const t of tasks) {
    projects.add(t.project_id);
    if (t.state === "merged") { finished++; continue; }
    open++;
    const s = stageOf(t);
    if (s === "running") running++;
    else if (["asks", "held", "failed", "yours", "finish"].includes(s)) needs++;
  }
  return { needs, running, open, finished, projects: projects.size };
}
