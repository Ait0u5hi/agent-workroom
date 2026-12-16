import { useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";

// Organizations: folders of agents and workflows that projects belong to (GET /api/orgs). The page shows one at a time
// on its organization pages; which one is this browser's choice, kept here, and the built-in one until another is
// picked.
export type Org = {
  id: string; name: string; about: string; builtin: boolean; folder: string; ok: boolean; problems: string[];
  agents: string[]; projects: number[]; notes: string;
};
export type Orgs = { folder: string; orgs: Org[] };

export function useOrgs() {
  return useQuery<Orgs>({ queryKey: ["orgs"], queryFn: () => api("GET", "/api/orgs"), staleTime: 10_000 });
}

const KEY = "workroom.org";
let current = (() => { try { return localStorage.getItem(KEY) ?? "default"; } catch { return "default"; } })();
const fns = new Set<() => void>();
export function setOrg(id: string) {
  current = id;
  try { localStorage.setItem(KEY, id); } catch { /* private mode */ }
  for (const fn of fns) fn();
}
export const getOrg = () => current;
// The organization this browser looks at: the chosen one while it still exists, else the built-in one.
export function useOrg(): { id: string; org: Org | undefined; orgs: Org[] } {
  const id = useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => current);
  const orgs = useOrgs().data?.orgs ?? [];
  const org = orgs.find((o) => o.id === id) ?? orgs.find((o) => o.builtin) ?? orgs[0];
  return { id: org?.id ?? id, org, orgs };
}
