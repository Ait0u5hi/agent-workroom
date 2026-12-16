import { useEffect, useRef, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { replace, useRoute, type View } from "./route";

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

// A page of one organization's things, by its address: #VIEW/ORG/THING?... The organization the address names is the
// one shown, and becomes this browser's choice, so a link to another organization's workflow opens it there. Another
// organization picked in the left column takes the address back to the page itself: its list, not a thing of the one
// before. `rest` is the parts after the organization; `query` what follows the `?`.
export function useOrgPlace(view: View): { org: string; orgs: Org[]; rest: string[]; query: Record<string, string> } {
  const route = useRoute();
  const { id, orgs } = useOrg();
  const here = route.view === view;
  const named = here ? route.path[0] : undefined;
  // Taken as this browser's choice once the organizations are read and it is one of them.
  useEffect(() => { if (named && named !== current && orgs.some((o) => o.id === named)) setOrg(named); }, [named, orgs]);
  const was = useRef(id);
  useEffect(() => {
    if (was.current === id) return;
    was.current = id;
    if (named && named !== id) replace(view);
  }, [id, named, view]);
  return { org: named ?? id, orgs, rest: here ? route.path.slice(1) : [], query: here ? route.query : {} };
}
