// "Showing Default. 3 more in other organizations": the line a page of one organization's things shows when other
// organizations have some too, so a person who finds this one empty sees where the rest are, with a switch to each.
// The Schedules page says the same of its lists (Triggers.tsx).
import { useQueries } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import { chooseOrg, type Org } from "@/lib/org";

export function OtherOrgs({ id, org, orgs, count }: { id: string; org: string; orgs: Org[]; count: (o: Org) => number | undefined }) {
  const here = orgs.find((o) => o.id === org);
  const others = orgs.filter((o) => o.id !== org && (count(o) ?? 0) > 0);
  const n = others.reduce((sum, o) => sum + (count(o) ?? 0), 0);
  if (!n) return null;
  return (
    <p id={id} className="flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground" data-scope="org">
      <span>Showing {here?.name ?? org}. <span className="wb-num">{n}</span> more in other organizations.</span>
      {others.map((o) => (
        <Button key={o.id} variant="link" className="h-10 px-1" data-switch-org={o.id} onClick={() => chooseOrg(o.id)}>
          {`Switch to ${o.name} (${count(o)})`}
        </Button>
      ))}
    </p>
  );
}

// How many workflows of their own the other organizations have (the built-in ones every organization has are not
// counted), by organization; undefined while one is being read.
export function useOtherWorkflows(org: string, orgs: Org[]): (o: Org) => number | undefined {
  const others = orgs.filter((o) => o.id !== org);
  const lists = useQueries({
    queries: others.map((o) => ({
      queryKey: ["workflows", o.id],
      queryFn: () => api<{ workflows: { builtin: boolean }[] }>("GET", `/api/orgs/${encodeURIComponent(o.id)}/workflows`),
      staleTime: 30_000,
    })),
  });
  return (o) => {
    const i = others.findIndex((x) => x.id === o.id);
    return i < 0 ? undefined : lists[i]?.data?.workflows.filter((w) => !w.builtin).length;
  };
}
