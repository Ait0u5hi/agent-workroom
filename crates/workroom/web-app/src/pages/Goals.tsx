// Goals: what tasks in several projects of one organization work toward, each with the notes every one of its agents
// is told (docs/goals.md). A card per goal says where its work stands across projects: what waits on the person, what
// runs, what is open and what is finished, with its open tasks to open. Workroom decides nothing about how a goal is
// reached: its words say what it is for, never how to work.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { AlertTriangle, CircleCheck, CirclePause, Flag, FolderGit2, Pencil, Plus, Target, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { EmptyState } from "@/components/workbench/empty-state";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker } from "@/components/workbench/picker";
import { useConfirm } from "@/components/workbench/confirm";
import { logAction } from "@/components/workbench/log";
import { Pill, type Tone } from "@/components/app/pill";
import { Field, FormDialog, NAME_FIRST, TextInput } from "@/components/app/form";
import { cn } from "@/lib/utils";
import { act, api } from "../lib/api";
import { useAppState } from "../lib/appState";
import { isChatProject, placeName } from "../lib/chats";
import { againGoals, goalsPath, rollUp, STATUS_WORDS, tasksOfGoal, useAllGoals, useGoalsLive, useOrgGoals, type Goal } from "../lib/goals";
import { useOrgPlace } from "../lib/org";
import { go } from "../lib/route";
import { stageOf } from "../lib/words";
import { newTask } from "../views/NewTask";
import { OtherOrgs } from "./OtherOrgs";
import { Page } from "./Page";

type Draft = { id?: string; name: string; about: string; status: string; notes: string };
const EMPTY: Draft = { name: "", about: "", status: "active", notes: "" };
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const TONE: Record<string, Tone> = { active: "primary", paused: "amber", done: "green" };
const ICON: Record<string, typeof Flag> = { active: Flag, paused: CirclePause, done: CircleCheck };
// Where an open task of a goal stands, in a word, as the Overview's board says it.
const STAGE_WORDS: Record<string, [string, Tone]> = {
  asks: ["asks you", "amber"], held: ["let it in?", "amber"], failed: ["turn failed", "red"], yours: ["your turn", "amber"],
  finish: ["finish it", "green"], running: ["running", "primary"], new: ["not started", "muted"],
};

// The projects of an organization: a new task of one of its goals is made in the first, and can be moved in the form.
const projectsOf = (st: any, org: string): { id: number; name: string }[] =>
  (st?.projects ?? []).filter((p: any) => !isChatProject(st, p.id) && (p.org || "default") === org);

function Figure({ n, words, tone, id }: { n: number; words: string; tone?: string; id: string }) {
  return (
    <span className={cn("inline-flex items-baseline gap-1 text-muted-foreground", tone)} data-figure={id}>
      <span className="wb-num font-semibold text-foreground">{n}</span>{words}
    </span>
  );
}

function GoalCard({ g, org, st, delay, onEdit, onRemove }: { g: Goal; org: string; st: any; delay: number; onEdit: () => void; onRemove: () => void }) {
  const tasks = tasksOfGoal(st, org, g.id);
  const r = rollUp(tasks);
  const open = tasks.filter((t) => t.state !== "merged").sort((a, b) => (b.state_ts ?? 0) - (a.state_ts ?? 0));
  const projects = projectsOf(st, org);
  const [label, about] = STATUS_WORDS[g.status] ?? [g.status, ""];
  const Ic = ICON[g.status] ?? Flag;
  if (!g.ok) {
    return (
      <article data-goal={g.id} className="flex min-w-0 flex-col gap-2 rounded-2xl border bg-card p-5">
        <div className="flex items-center gap-2 font-semibold text-destructive"><AlertTriangle className="size-4" />{g.id}</div>
        <p className="goal-problem text-sm" role="note"><span className="font-mono text-xs">{g.file}</span>: {g.problem}</p>
        <p className="text-xs text-muted-foreground">Not used until its file is mended: no task can be put in it.</p>
      </article>
    );
  }
  return (
    <article data-goal={g.id} data-status={g.status} style={{ animationDelay: `${delay}ms` }} className="wb-enter wb-lift flex min-w-0 flex-col gap-3 rounded-2xl border bg-card p-5">
      <div className="flex min-w-0 items-start gap-3">
        <span className="grid size-10 flex-none place-items-center rounded-xl bg-primary/10 text-primary"><Target className="size-5" /></span>
        <div className="min-w-0 flex-1">
          <h3 className="goal-name line-clamp-2 break-words text-balance font-display text-lg font-bold tracking-tight" title={g.name}>{g.name}</h3>
          <div className="flex flex-wrap items-center gap-2 font-mono text-xs text-muted-foreground">
            <span className="truncate">{g.id}</span>
            <Pill tone={TONE[g.status] ?? "muted"} icon={Ic} className="goal-status" title={about}>{label}</Pill>
          </div>
        </div>
      </div>
      <p className="goal-about text-pretty text-sm text-muted-foreground">{g.about || "No line yet on what it is for. Edit adds one."}</p>
      <div className="goal-figures flex flex-wrap gap-x-4 gap-y-1 text-sm">
        <Figure id="needs" n={r.needs} words=" need you" tone={r.needs ? "[&_span]:text-wb-s-amber" : undefined} />
        <Figure id="running" n={r.running} words=" running" />
        <Figure id="open" n={r.open} words=" open" />
        <Figure id="finished" n={r.finished} words=" finished" />
        <span className="inline-flex items-center gap-1.5 text-muted-foreground"><FolderGit2 className="size-3.5" aria-hidden /><span className="wb-num font-semibold text-foreground">{r.projects}</span>{r.projects === 1 ? " project" : " projects"}</span>
      </div>
      {open.length ? (
        <ul className="goal-tasks divide-y rounded-xl border">
          {open.slice(0, 6).map((t) => {
            const [w, tone] = STAGE_WORDS[stageOf(t)] ?? [stageOf(t), "muted" as Tone];
            return (
              <li key={t.id}>
                <button type="button" data-task={t.id} onClick={() => go(`task-${t.id}`)}
                  className="flex w-full min-w-0 items-center gap-3 px-3 py-2 text-left text-sm hover:bg-muted/60 focus-visible:outline-2 focus-visible:outline-ring">
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{t.title}</span>
                    <span className="block truncate text-xs text-muted-foreground">{placeName(st, t.project_id)}</span>
                  </span>
                  <Pill tone={tone}>{w}</Pill>
                </button>
              </li>
            );
          })}
          {open.length > 6 ? <li className="px-3 py-2 text-xs text-muted-foreground">{`and ${open.length - 6} more, on the Tasks page`}</li> : null}
        </ul>
      ) : null}
      <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
        {g.status === "active" ? (
          <Button className="goal-task wb-glow wb-press h-9 rounded-full px-4" disabled={!projects.length}
            title={projects.length ? "A task of this goal, in one of this organization's projects" : "Put a project in this organization first (Organizations page)"}
            onClick={() => { logAction("goal.task", { id: g.id }); newTask(projects[0]?.id, undefined, undefined, g.id); }}><Plus />New task in it</Button>
        ) : null}
        <Button variant="ghost" className="goal-edit wb-press h-9 rounded-full" onClick={onEdit}><Pencil />Edit</Button>
        <Button variant="ghost" className="goal-remove wb-press h-9 rounded-full text-destructive hover:text-destructive" onClick={onRemove}><Trash2 />Remove</Button>
      </div>
    </article>
  );
}

function GoalDialog({ org, orgName, draft, onClose }: { org: string; orgName: string; draft: Draft | null; onClose: () => void }) {
  const [d, setD] = useState<Draft>(draft ?? EMPTY);
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [seen, setSeen] = useState(draft);
  if (draft !== seen) { setSeen(draft); setD(draft ?? EMPTY); setMissing(false); }
  const save = async () => {
    if (busy) return;
    if (!d.name.trim()) { setMissing(true); document.getElementById("goal-name")?.focus(); return; }
    setBusy(true);
    const body = { name: d.name.trim(), about: d.about.trim(), status: d.status, notes: d.notes };
    const path = d.id ? `${goalsPath(org)}/${encodeURIComponent(d.id)}` : goalsPath(org);
    const r = await act(() => api("POST", path, body), d.id ? `Saved ${body.name}.` : `Made ${body.name}.`);
    setBusy(false);
    if (r) { againGoals(); onClose(); }
  };
  const statuses = Object.entries(STATUS_WORDS).map(([value, [label, description]]) => ({ value, label, description, icon: ICON[value] }));
  return (
    <FormDialog id="goal-form" submitId="goal-save" open={draft !== null} onOpenChange={(o) => { if (!o) onClose(); }} busy={busy} onSubmit={() => void save()}
      title={d.id ? `Edit ${draft?.name || d.id}` : `New goal in ${orgName}`} submit={d.id ? "Save" : "Make it"}
      description={<>Something several tasks work toward, in one project or many: a launch, a migration, a redesign. Each task of it is
        told its name and notes, and with messages set to reach a goal, its agents can write to each other across projects.</>}>
      <Field id="goal-name" label="Name" error={missing ? NAME_FIRST : null}>
        {(p) => <TextInput {...p} value={d.name} maxLength={80} autoComplete="off" placeholder="e.g. Launch the shop"
          onChange={(e) => { setD({ ...d, name: e.target.value }); setMissing(false); }} />}
      </Field>
      <Field id="goal-about" label="What it is for">
        {(p) => <TextInput {...p} value={d.about} maxLength={300} autoComplete="off" placeholder="One line, e.g. The shop is live with payments and the new pages"
          onChange={(e) => setD({ ...d, about: e.target.value })} />}
      </Field>
      <div id="goal-status">
        <Picker name="goal-status" label="Status" options={statuses} value={d.status} onChange={(v) => setD({ ...d, status: v })} />
      </div>
      <Field id="goal-notes" label="Notes for its agents">
        {(p) => <Textarea {...p} rows={5} value={d.notes} onChange={(e) => setD({ ...d, notes: e.target.value })}
          placeholder="Told to every agent of a task made in it, after the organization's notes. Your rules still decide what any agent may do." />}
      </Field>
    </FormDialog>
  );
}

export default function GoalsPage() {
  const { org, orgs } = useOrgPlace("goals");
  const orgName = orgs.find((o) => o.id === org)?.name ?? (org === "default" ? "Default" : org);
  const q = useOrgGoals(org);
  const all = useAllGoals().data?.goals;
  useGoalsLive();
  const st = useAppState();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirmDialog, confirm] = useConfirm();
  const goals = q.data?.goals ?? [];
  const order: Record<string, number> = { active: 0, paused: 1, done: 2 };
  const sorted = [...goals].sort((a, b) => Number(!a.ok) - Number(!b.ok) || (order[a.status] ?? 3) - (order[b.status] ?? 3) || a.name.localeCompare(b.name));
  const remove = async (g: Goal) => {
    const name = g.name || g.id;
    const n = tasksOfGoal(st, org, g.id).length;
    const yes = await confirm({
      name: "goal-remove", danger: true, yes: "Remove it", no: "Keep it", title: `Remove ${name}?`,
      body: `Its file is deleted; the record keeps what it said.${n ? ` Its ${plural(n, "task")} keep the goal's name and notes as they were, and go on as they are.` : ""} To keep it but stop new tasks, set it to Done instead.`,
    });
    if (!yes) return;
    if (await act(() => api("POST", `${goalsPath(org)}/${encodeURIComponent(g.id)}/remove`), `Removed ${name}.`)) againGoals();
  };
  const add = () => { logAction("goal.new"); setDraft({ ...EMPTY }); };
  return (
    <Page title="Goals"
      purpose={<>What tasks in <span className="font-semibold text-foreground">{orgName}</span> work toward, across its projects. Each goal says where its work stands: what waits on you, what runs, what is finished. Its notes are told to every agent of a task in it.</>}
      actions={<Button id="goal-new" className="wb-glow wb-press h-9 rounded-full px-4" onClick={add}><Plus />New goal</Button>}>
      <OtherOrgs id="goal-elsewhere" org={org} orgs={orgs} count={(o) => all?.filter((g) => g.org === o.id).length} />
      {q.isError ? (
        <div className="rounded-2xl border bg-card"><ErrorState name="goals" title="The goals didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} /></div>
      ) : !q.data ? (
        <div className="rounded-2xl border bg-card"><LoadingRows rows={3} label="Reading the goals" /></div>
      ) : !goals.length ? (
        <div className="rounded-2xl border bg-card">
          <EmptyState icon={<Target className="size-5" />} title={`No goals in ${orgName} yet`}
            body="Make one for each thing several tasks work toward, in one project or many. A task is put in a goal when it is made, from New task."
            action={<Button className="wb-press h-9 rounded-full" onClick={add}><Plus />New goal</Button>} />
        </div>
      ) : (
        <div id="goal-list" className="grid gap-4 grid-cols-[repeat(auto-fill,minmax(min(100%,20rem),1fr))]">
          {sorted.map((g, i) => (
            <GoalCard key={g.id} g={g} org={org} st={st} delay={Math.min(i, 6) * 40}
              onEdit={() => setDraft({ id: g.id, name: g.name, about: g.about, status: g.status, notes: g.notes })}
              onRemove={() => void remove(g)} />
          ))}
        </div>
      )}
      {q.data?.folder ? <p className="font-mono text-xs text-muted-foreground">Each goal is a file in <span className="break-all">{q.data.folder}</span>. You can edit it by hand; a change made there is not in the record.</p> : null}
      <GoalDialog org={org} orgName={orgName} draft={draft} onClose={() => setDraft(null)} />
      {confirmDialog}
    </Page>
  );
}
