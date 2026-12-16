// Organizations: folders of agents, their standing notes and workflows of your own. Each is a card with what it holds
// and what is wrong with its files; one is open at a time (the side column's switcher), and each project is in one.
// Workroom decides nothing about the work an organization does: the words here say what it is for, never how to work.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, ArrowRight, Bot, Building2, FolderGit2, FolderPlus, Pencil, Plus, Trash2, Workflow } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker } from "@/components/workbench/picker";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { setOrg, useOrg, useOrgs, type Org } from "../lib/org";
import { queryClient } from "../lib/query";
import { go, place } from "../lib/route";
import { openProjectDialog } from "../views/AddProject";
import { Page } from "./Page";

type Problem = { file: string; problem: string };
type OrgRow = Omit<Org, "problems" | "agents" | "name"> & { name: string | null; problem?: string; problems: Problem[]; agents: { ok: boolean }[] };
type Draft = { id?: string; name: string; about: string; notes: string };

const again = () => {
  void queryClient.invalidateQueries({ queryKey: ["orgs"] });
  void queryClient.invalidateQueries({ queryKey: ["org-workflows"] });
  void queryClient.invalidateQueries({ queryKey: ["org-agents"] });
  void queryClient.invalidateQueries({ queryKey: ["named-agents"] });
};
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

// The workflows of an organization's own folder; the built-in ones every organization has are not counted.
function useWorkflowCount(org: OrgRow) {
  return useQuery<number>({
    queryKey: ["org-workflows", org.id], enabled: org.ok, staleTime: 10_000,
    queryFn: () => api("GET", `/api/orgs/${org.id}/workflows`).then((v) => (v.workflows ?? []).filter((w: { builtin?: boolean }) => !w.builtin).length),
  });
}

function Count({ icon: Ic, n, words }: { icon: typeof Bot; n: number | string; words: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-muted-foreground">
      <Ic className="size-3.5" aria-hidden /><span className="wb-num font-semibold text-foreground">{n}</span>{words}
    </span>
  );
}

function OrgCard({ o, current, onEdit, onRemove, delay }: { o: OrgRow; current: boolean; onEdit: () => void; onRemove: () => void; delay: number }) {
  const wf = useWorkflowCount(o);
  const name = o.name ?? o.id;
  const agents = o.agents.filter((a) => a.ok).length;
  const open = () => { logAction("org.open", { id: o.id }); setOrg(o.id); go(place("agents", [o.id])); };
  return (
    <article data-org={o.id} style={{ animationDelay: `${delay}ms` }}
      className={cn("wb-enter wb-lift flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5", current && "border-primary/40")}>
      <div className="flex min-w-0 items-start gap-3">
        <span className={cn("grid size-10 flex-none place-items-center rounded-xl", o.ok ? "bg-primary/10 text-primary" : "bg-destructive/10 text-destructive")}>
          {o.ok ? <Building2 className="size-5" /> : <AlertTriangle className="size-5" />}
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="org-name line-clamp-2 break-words text-balance font-display text-lg font-bold tracking-tight" title={name}>{name}</h3>
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs text-muted-foreground">
            <span className="truncate">{o.id}</span>
            {o.builtin ? <span className="rounded-full bg-muted px-2 py-0.5">Built-in</span> : null}
            {current ? <span className="rounded-full bg-primary/10 px-2 py-0.5 text-primary">Open now</span> : null}
          </div>
        </div>
      </div>
      <p className="org-about text-pretty text-sm text-muted-foreground">
        {o.about || (o.ok ? "No line yet on what it is for. Edit adds one." : "")}
      </p>
      {o.ok ? (
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
          <Count icon={Bot} n={agents} words={agents === 1 ? " agent" : " agents"} />
          <Count icon={FolderGit2} n={o.projects.length} words={o.projects.length === 1 ? " project" : " projects"} />
          <Count icon={Workflow} n={wf.data ?? (wf.isError ? "?" : "…")} words={wf.data === 1 ? " workflow of its own" : " workflows of its own"} />
        </div>
      ) : null}
      {o.problems.length ? (
        <div className="org-problems rounded-xl bg-destructive/10 p-3 text-sm" role="note">
          <div className="mb-1 font-semibold text-destructive">{o.ok ? `${plural(o.problems.length, "file")} not used` : "This organization is not used until its file is mended"}</div>
          <ul className="space-y-1">
            {o.problems.map((p) => (
              <li key={p.file + p.problem} className="min-w-0 break-words"><span className="font-mono text-xs">{p.file}</span>: {p.problem}</li>
            ))}
          </ul>
        </div>
      ) : null}
      <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
        {o.ok ? (
          <Button className={cn("org-open wb-press h-9 rounded-full px-4", !current && "wb-glow")} variant={current ? "outline" : "default"} onClick={open}>
            {current ? "Show its agents" : "Open"}<ArrowRight />
          </Button>
        ) : null}
        {o.ok ? <Button variant="ghost" className="org-edit wb-press h-9 rounded-full" onClick={onEdit}><Pencil />Edit</Button> : null}
        {o.builtin
          ? <span className="text-xs text-muted-foreground">Stays: it is the settings folder itself.</span>
          : <Button variant="ghost" className="org-remove wb-press h-9 rounded-full text-destructive hover:text-destructive" onClick={onRemove}><Trash2 />Remove</Button>}
      </div>
    </article>
  );
}

function OrgDialog({ draft, onClose }: { draft: Draft | null; onClose: () => void }) {
  const [d, setD] = useState<Draft>(draft ?? { name: "", about: "", notes: "" });
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [seen, setSeen] = useState(draft);
  if (draft !== seen) { setSeen(draft); setD(draft ?? { name: "", about: "", notes: "" }); setMissing(false); }
  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("org-name")?.focus(); return; }
    setBusy(true);
    const body = { name: d.name.trim(), about: d.about.trim(), notes: d.notes };
    const r = await act(() => api("POST", d.id ? `/api/orgs/${d.id}` : "/api/orgs", body), d.id ? `Saved ${body.name}.` : `Made ${body.name}.`);
    setBusy(false);
    if (r) { again(); onClose(); }
  };
  return (
    <Dialog open={draft !== null} onOpenChange={(open: boolean) => { if (!open) onClose(); }}>
      <DialogContent className="kit sm:max-w-lg">
        <form id="org-form" className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void save(); }}>
          <DialogHeader>
            <DialogTitle className="font-display text-xl font-bold tracking-tight">{d.id ? `Edit ${draft?.name || d.id}` : "New organization"}</DialogTitle>
            <DialogDescription>
              A folder for a set of agents and the notes they all work by: a studio, a newsroom, a research desk. You decide
              how its work goes; it starts with no workflow of its own.
            </DialogDescription>
          </DialogHeader>
          <div className="grid gap-1.5">
            <Label htmlFor="org-name">Name</Label>
            <Input id="org-name" value={d.name} maxLength={60} autoComplete="off" placeholder="e.g. Newsroom" aria-invalid={missing || undefined}
              onChange={(e) => { setD({ ...d, name: e.target.value }); setMissing(false); }} />
            {missing ? <p className="text-xs text-destructive">Give it a name first.</p> : null}
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="org-about">What it is for</Label>
            <Input id="org-about" value={d.about} maxLength={300} autoComplete="off" placeholder="One line, e.g. Drafts and checks the weekly letter"
              onChange={(e) => setD({ ...d, about: e.target.value })} />
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="org-notes">Standing notes</Label>
            <Textarea id="org-notes" rows={5} value={d.notes} onChange={(e) => setD({ ...d, notes: e.target.value })}
              placeholder="Told to every agent at work in it, before its own instructions. Your rules still decide what any agent may do." />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" className="h-9 rounded-full" onClick={onClose}>Cancel</Button>
            <Button id="org-save" type="submit" className="wb-glow wb-press h-9 rounded-full px-4">{busy ? "Saving…" : d.id ? "Save" : "Make it"}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Which organization each project is in: one menu per project.
function ProjectsIn({ orgs }: { orgs: OrgRow[] }) {
  const st = useAppState();
  const projects: { id: number; name: string; path: string; kind: string; org?: string }[] = (st?.projects ?? []).filter((p: { kind?: string }) => p.kind !== "chats");
  const options = orgs.filter((o) => o.ok).map((o) => ({ value: o.id, label: o.name ?? o.id, description: o.about || undefined, icon: Building2 }));
  const orgOf = (id: number) => orgs.find((o) => o.projects.includes(id))?.id ?? "default";
  const move = async (id: number, org: string) => {
    if (org === orgOf(id)) return;
    const name = orgs.find((o) => o.id === org)?.name ?? org;
    if (await act(() => api("POST", `/api/projects/${id}/org`, { org }), `Its next tasks are made in ${name}.`)) again();
  };
  return (
    <section id="org-projects" className="flex flex-col gap-3">
      <div>
        <h2 className="text-balance font-display text-xl font-bold tracking-tight">Projects</h2>
        <p className="max-w-prose text-sm text-muted-foreground">
          Each project is in one organization. Its new tasks are made there and can be started as that organization's agents;
          tasks made before keep the one they were made in.
        </p>
      </div>
      <div className="wb-lift rounded-2xl border bg-card">
        {!st ? <LoadingRows rows={2} label="Reading your projects" />
          : !projects.length ? (
            <EmptyState icon={<FolderGit2 className="size-5" />} title="No projects yet" body="A project is a folder agents work in. Add one, then put it in an organization here."
              action={<Button variant="outline" className="wb-press h-9 rounded-full" onClick={() => openProjectDialog()}><FolderPlus />Add a project</Button>} />
          ) : (
            <ul className="divide-y">
              {projects.map((p) => (
                <li key={p.id} data-project={p.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-5 py-3">
                  <span className="grid size-8 flex-none place-items-center rounded-lg bg-muted text-muted-foreground"><FolderGit2 className="size-4" /></span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-semibold">{p.name}</span>
                    <span className="block truncate font-mono text-xs text-muted-foreground" title={p.path}>{p.path}</span>
                  </span>
                  <span className="project-org w-full min-[641px]:w-64">
                    <Picker name="project-org" label={`Organization of ${p.name}`} options={options} value={orgOf(p.id)} onChange={(v) => void move(p.id, v)} />
                  </span>
                </li>
              ))}
            </ul>
          )}
      </div>
    </section>
  );
}

export default function OrgsPage() {
  const q = useOrgs();
  const { id: currentId } = useOrg();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirmDialog, confirm] = useConfirm();
  const orgs = (q.data?.orgs ?? []) as unknown as OrgRow[];
  const remove = async (o: OrgRow) => {
    const name = o.name ?? o.id;
    const agents = o.agents.length;
    const yes = await confirm({
      name: "org-remove", danger: true, yes: "Remove it", no: "Keep it",
      title: `Remove ${name}?`,
      body: o.projects.length
        ? `It still has ${plural(o.projects.length, "project")}. Put each in another organization first (Projects, below); until then it is not removed.`
        : `Its org.md${agents ? ` and its ${plural(agents, "agent")}' files` : ""} are deleted; the record keeps what each said. Other files you keep in its folder, such as workflows, are left as they are.`,
    });
    if (!yes) return;
    const r = await act(() => api<{ said?: string }>("POST", `/api/orgs/${o.id}/remove`), `Removed ${name}.`);
    if (r) {
      if (o.id === currentId) setOrg("default");
      again();
    }
  };
  return (
    <Page title="Organizations"
      purpose="An organization is a folder of agents and the notes they all work by: a studio, a newsroom, a research desk. Put each project in one. How the work goes is yours to decide; an organization only keeps its agents and notes together."
      actions={<Button id="org-new" className="wb-glow wb-press h-9 rounded-full px-4" onClick={() => { logAction("org.new"); setDraft({ name: "", about: "", notes: "" }); }}><Plus />New organization</Button>}>
      {q.isError ? (
        <div className="rounded-2xl border bg-card"><ErrorState name="orgs" title="Your organizations didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
      ) : !q.data ? (
        <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading your organizations" /></div>
      ) : !orgs.length ? (
        <div className="rounded-2xl border bg-card">
          <EmptyState icon={<Building2 className="size-5" />} title="No organizations yet"
            body="Make one for each set of agents that works by its own notes. Every project is in the built-in one until you move it."
            action={<Button className="wb-press h-9 rounded-full" onClick={() => setDraft({ name: "", about: "", notes: "" })}><Plus />New organization</Button>} />
        </div>
      ) : (
        <div id="org-list" className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {orgs.map((o, i) => (
            <OrgCard key={o.id} o={o} current={o.id === currentId} delay={Math.min(i, 6) * 40}
              onEdit={() => setDraft({ id: o.id, name: o.name ?? "", about: o.about ?? "", notes: o.notes ?? "" })}
              onRemove={() => void remove(o)} />
          ))}
        </div>
      )}
      {q.data ? <ProjectsIn orgs={orgs} /> : null}
      {q.data?.folder ? <p className="font-mono text-xs text-muted-foreground">Each organization other than the built-in one is a folder in <span className="break-all">{q.data.folder}</span>. You can edit its files by hand; a change made there is not in the record.</p> : null}
      <OrgDialog draft={draft} onClose={() => setDraft(null)} />
      {confirmDialog}
    </Page>
  );
}
