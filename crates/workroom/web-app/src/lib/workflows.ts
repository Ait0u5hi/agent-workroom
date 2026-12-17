import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { queryClient } from "./query";
import { place } from "./route";
import { live } from "../live";
import type { Edge, Step } from "./workflowText";

// An organization's workflows as the program reads its files (GET /api/orgs/ORG/workflows and /ID): the file is
// the truth, these are views of it. Everything here is asked again when the program says a workflow changed.

export type Said = { line: number; step: string; text: string };
export type Listed = {
  id: string; builtin: boolean; file: string | null; sha: string; ok: boolean; default: boolean;
  name?: string; about?: string; start?: string; steps?: number; warnings?: Said[]; problem?: string; problems?: Said[];
};
export type WorkflowList = { org: string; folder: string; default: string; categories: string[]; workflows: Listed[] };
export type WorkflowView = Listed & {
  org: string; text: string; projects: number[];
  workflow: { id: string; name: string; about: string; start: string; steps: Step[]; schedules?: unknown[] } | null;
  edges: (Edge & { back: boolean })[];
  layout: { schema: 1; positions: Record<string, { x: number; y: number }>; problem: string | null };
};
export type Checked = { ok: boolean; problem?: string; problems?: Said[]; warnings?: Said[]; workflow?: { name: string; about: string; start: string; steps: Step[] } };
export type NamedAgent = { id: string; name: string; about: string; ok: boolean };

export const useWorkflows = (org: string) =>
  useQuery<WorkflowList>({ queryKey: ["workflows", org], queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/workflows`) });

export const useWorkflow = (org: string, id: string) =>
  useQuery<WorkflowView>({ queryKey: ["workflow", org, id], queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/workflows/${encodeURIComponent(id)}`) });

// Examples a workflow can start from: a workflow with the named agents and prompt files it names, written into the
// organization where it has none of them.
export type Example = { id: string; name: string; about: string; steps: number; prompts: string[]; agents: { id: string; name: string }[] };
export const useWorkflowExamples = () =>
  useQuery<{ examples: Example[] }>({ queryKey: ["workflow-examples"], queryFn: () => api("GET", "/api/workflow-examples"), staleTime: Infinity });

export const useOrgAgents = (org: string) =>
  useQuery<{ agents: NamedAgent[] }>({ queryKey: ["org-agents", org], queryFn: () => api("GET", `/api/orgs/${encodeURIComponent(org)}/agents`) });

// What a project's new tasks get: the workflow it names (none: its organization's default), and the one that is.
export type ProjectWorkflow = { id: number; name: string; workflow: string | null; now: string };
export const useProjectWorkflows = (org: string, projects: { id: number; name: string }[]) =>
  useQuery<ProjectWorkflow[]>({
    queryKey: ["project-workflows", org, projects.map((p) => p.id).join(",")],
    queryFn: () => Promise.all(projects.map(async (p) => {
      const s = await api("GET", `/api/projects/${p.id}/settings`);
      return { id: p.id, name: p.name, workflow: s.workflow ?? null, now: s.workflow_now ?? "" };
    })),
  });

export const againWorkflows = () => {
  for (const key of ["workflows", "workflow", "project-workflows", "board"]) void queryClient.invalidateQueries({ queryKey: [key] });
};

// A change the program announces (a file written, a task moved, a project's workflow named) reads these again: at
// most once in 400 ms however many events come, so a busy agent does not keep the board from being read.
export function useWorkflowsLive(keys: string[]) {
  const k = keys.join(",");
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = live.listen({
    event: (e) => {
      if ((e.kind !== "state" && !e.task_id) || timer) return;
      timer = setTimeout(() => { timer = undefined; for (const key of k.split(",")) void queryClient.invalidateQueries({ queryKey: [key] }); }, 400);
    },
    gap: async () => { for (const key of k.split(",")) await queryClient.invalidateQueries({ queryKey: [key] }); },
    });
    return () => { off(); clearTimeout(timer); };
  }, [k]);
}

// The program's words for what is wrong, one line each.
export const saidLine = (s: Said) => [s.line ? `line ${s.line}` : "", s.step ? `step ${s.step}` : ""].filter(Boolean).join(", ") + (s.line || s.step ? ": " : "") + s.text;

export const CATEGORY_WORDS: Record<string, string> = {
  backlog: "Not started", active: "Being worked on", waiting: "Waiting", done: "Done (final)", stopped: "Stopped (final)",
};
// The dot that says a step's category, in the theme's roles.
export const CATEGORY_DOT: Record<string, string> = {
  backlog: "bg-muted-foreground", active: "bg-primary", waiting: "bg-wb-s-amber", done: "bg-wb-s-green", stopped: "bg-wb-dim",
};

// The address of an organization's workflow, at a step and in its Text tab where given: #workflows/ORG/ID?step=S&view=text.
export type WorkflowTab = "graph" | "text";
export const workflowPlace = (org: string, id?: string | null, at: { step?: string | null; tab?: WorkflowTab | null } = {}) =>
  place("workflows", [org, id], { step: id ? at.step : null, view: id && at.tab === "text" ? "text" : null });
