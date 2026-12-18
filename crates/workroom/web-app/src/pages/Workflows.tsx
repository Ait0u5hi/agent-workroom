import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Copy, FolderGit2, MoreHorizontal, Plus, Save, Settings2, Trash2, Undo2, Workflow as WorkflowIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { useConfirm } from "@/components/workbench/confirm";
import { ErrorState, LoadingRows } from "@/components/workbench/load-state";
import { Picker, type PickOption } from "@/components/workbench/picker";
import { useIsMobile } from "@/hooks/use-mobile";
import { cn } from "@/lib/utils";
import { api, send } from "../lib/api";
import { Field, FormDialog, NAME_FIRST, Refusal, TextInput } from "@/components/app/form";
import { useAppState } from "../lib/appState";
import { isChatProject } from "../lib/chats";
import { useOrgPlace, type Org } from "../lib/org";
import { OtherOrgs, useOtherWorkflows } from "./OtherOrgs";
import { queryClient } from "../lib/query";
import { againAgents, useAccounts, useOrgAgents } from "../lib/queries";
import { readiness, signedIn, type Account } from "../lib/accounts";
import { lower1 } from "../lib/words";
import { getRoute, replace, useRoute } from "../lib/route";
import { toast } from "../shell/toast";
import {
  againWorkflows, WORKFLOW_KEYS, useWorkflowExamples, saidLine, useProjectWorkflows, useWorkflow, useWorkflows, useWorkflowsLive,
  workflowPlace, type Checked, type Listed, type ProjectWorkflow, type WorkflowTab, type WorkflowView,
} from "../lib/workflows";
import {
  apply, blankText, checkPrefill, copyText, DEFAULT_ID, edgesOf, edit, FlowForm, FOLLOWS, freeWord, idleSteps, newId, renamable, STARTS, workflowId,
  type Model, type Op, type Step,
} from "../lib/workflowText";
import { Page } from "./Page";
import { GAP_X, GAP_Y, Graph, placeMissing, type Positions } from "./workflows/Graph";
import { StepPanel, WorkflowPanel } from "./workflows/StepPanel";

const enc = encodeURIComponent;
type Project = { id: number; name: string };

function useOrgProjects(org: string): Project[] {
  const st = useAppState();
  return useMemo(() => (st?.projects ?? [])
    .filter((p: { id: number; org?: string }) => (p.org || "default") === org && !isChatProject(st, p.id))
    .map((p: Project) => ({ id: p.id, name: p.name })), [st, org]);
}

// Which workflow is open, at which step and in which tab, is said by the address (#workflows/ORG/ID?step=S&view=text),
// so a link opens it there and a reload keeps it. Each pick here is written over the address before it.
export default function WorkflowsPage() {
  const { org, orgs, rest, placeHere } = useOrgPlace("workflows");
  const o = orgs.find((x) => x.id === org);
  const open = rest[0] ?? null;
  const [making, setMaking] = useState<{ from: string } | null>(null);
  useWorkflowsLive(["workflows", "workflow", "project-workflows", "prompts", "prompt"]);
  // Also called when an answer comes back (a workflow made, one removed): not once the person is elsewhere.
  const openOne = (id: string | null) => placeHere(org, id ? workflowPlace(org, id) : "workflows");
  return (
    <>
      {open
        ? <Editor key={`${org}/${open}`} org={org} id={open} onBack={() => openOne(null)} onCopy={(from) => setMaking({ from })} />
        : <List org={org} orgName={o?.name ?? org} orgs={orgs} onOpen={openOne} onNew={(from) => setMaking({ from })} />}
      <NewWorkflow org={org} from={making?.from ?? null} open={making !== null} onClose={() => setMaking(null)} onMade={(id) => { setMaking(null); openOne(id); }} />
    </>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The list.

function List({ org, orgName, orgs, onOpen, onNew }: { org: string; orgName: string; orgs: Org[]; onOpen: (id: string) => void; onNew: (from: string) => void }) {
  const q = useWorkflows(org);
  const elsewhere = useOtherWorkflows(org, orgs);
  const projects = useOrgProjects(org);
  const uses = useProjectWorkflows(org, projects);
  const [dialog, confirm] = useConfirm();
  const [using, setUsing] = useState<Listed | null>(null);
  const list = q.data?.workflows ?? [];
  const usedBy = (id: string) => (uses.data ?? []).filter((p) => p.now === id);
  const remove = async (w: Listed) => {
    const yes = await confirm({
      name: "workflow-remove", danger: true, yes: "Remove", title: `Remove ${w.name ?? w.id}?`,
      body: "Its file and where you put its boxes are removed; the record keeps the text. Tasks made on it keep the version they were made with.",
    });
    if (!yes) return;
    await send(`/api/orgs/${enc(org)}/workflows/${enc(w.id)}/remove`, {}, WORKFLOW_KEYS, `Removed ${w.name ?? w.id}.`);
  };
  return (
    <Page
      title="Workflows"
      purpose="The steps work goes through in this organization, written by you. Drag the boxes to arrange them."
      actions={<Button id="wf-new" className="wb-press wb-glow h-10 rounded-full px-4 md:ml-auto" onClick={() => onNew("")}><Plus />New workflow</Button>}
    >
      {dialog}
      <OtherOrgs id="wf-elsewhere" org={org} orgs={orgs} count={elsewhere} />
      <section className="overflow-hidden rounded-2xl border bg-card wb-lift" aria-label={`Workflows of ${orgName}`}>
        {q.isLoading ? <LoadingRows rows={3} label="Reading the workflows" />
          : q.isError ? <ErrorState name="workflows" title="The workflows didn’t load" body={(q.error as Error).message} onRetry={() => void q.refetch()} />
          : (
            <ul className="divide-y" id="wf-list">
              {list.map((w) => (
                <li key={w.id} data-workflow={w.id} className="group flex items-center gap-3 px-4 py-3.5 hover:bg-muted/40 md:px-5">
                  <span aria-hidden className={cn("grid size-9 shrink-0 place-items-center rounded-xl", w.ok ? "bg-primary/10 text-primary" : "bg-destructive/10 text-destructive")}>
                    <WorkflowIcon className="size-4" />
                  </span>
                  <button type="button" className="min-w-0 flex-1 rounded-md text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => onOpen(w.id)}>
                    <span className="flex flex-wrap items-baseline gap-x-2">
                      <span className="truncate font-medium">{w.name ?? w.id}</span>
                      <span className="font-mono text-xs text-muted-foreground">{w.id}</span>
                    </span>
                    <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                      {w.ok ? <span className="wb-num">{w.steps} step{w.steps === 1 ? "" : "s"}</span> : <span className="text-destructive">{w.problem}</span>}
                      {w.builtin && <span className="rounded-full bg-muted px-2 py-0.5 font-medium">Built in</span>}
                      {w.default && <span className="rounded-full bg-primary/10 px-2 py-0.5 font-medium text-primary">New tasks get this</span>}
                      {usedBy(w.id).length > 0 && (
                        <span className="inline-flex min-w-0 items-center gap-1"><FolderGit2 className="size-3.5 shrink-0" />
                          <span className="truncate">{usedBy(w.id).map((p) => p.name).join(", ")}</span></span>
                      )}
                      {w.ok && (w.warnings?.length ?? 0) > 0 && <span className="text-wb-s-amber">{w.warnings!.length} note{w.warnings!.length === 1 ? "" : "s"}</span>}
                    </span>
                  </button>
                  <DropdownMenu>
                    <DropdownMenuTrigger render={<Button variant="ghost" size="icon" className="size-10 shrink-0" aria-label={`More for ${w.name ?? w.id}`} />}>
                      <MoreHorizontal />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-56">
                      <DropdownMenuItem onClick={() => onOpen(w.id)}><WorkflowIcon />Open</DropdownMenuItem>
                      <DropdownMenuItem disabled={!w.ok} onClick={() => onNew(w.id)}><Copy />Copy</DropdownMenuItem>
                      <DropdownMenuItem disabled={!w.ok || !projects.length} onClick={() => setUsing(w)}><FolderGit2 />Use for a project…</DropdownMenuItem>
                      {!w.builtin && <DropdownMenuSeparator />}
                      {!w.builtin && <DropdownMenuItem variant="destructive" onClick={() => void remove(w)}><Trash2 />Remove</DropdownMenuItem>}
                    </DropdownMenuContent>
                  </DropdownMenu>
                </li>
              ))}
            </ul>
          )}
        {q.data && list.length <= 1 && (
          <p className="border-t px-5 py-4 text-sm text-muted-foreground">
            Only the built-in workflow so far. Make one of your own with <span className="font-medium text-foreground">New workflow</span>: a blank one-step start, a copy, or an example such as Build and review (one agent builds, a second reviews, then you decide).
          </p>
        )}
      </section>
      <UseFor workflow={using} projects={uses.data ?? []} onClose={() => setUsing(null)} />
    </Page>
  );
}

function UseFor({ workflow, projects, onClose }: { workflow: Listed | null; projects: ProjectWorkflow[]; onClose: () => void }) {
  const [pick, setPick] = useState("");
  useEffect(() => setPick(projects[0] ? String(projects[0].id) : ""), [workflow, projects]);
  const p = projects.find((x) => String(x.id) === pick);
  // Named for this project, or none: the organization's default again.
  const use = async (id: string) => {
    if (!p) return;
    const { r } = await send(`/api/projects/${p.id}/settings`, id ? { key: "workflow", value: id } : { key: "workflow", unset: true }, WORKFLOW_KEYS);
    if (r) onClose();
  };
  return (
    <FormDialog id="wf-use" submitId="wf-use-go" open={workflow !== null} onOpenChange={(o) => !o && onClose()} onSubmit={() => { if (workflow) void use(workflow.id); }}
      title={`Use ${workflow?.name ?? workflow?.id} for a project`} submit="Use it"
      description="New tasks of the project get it. Tasks made before keep the one they were made with."
      extra={p?.workflow ? <Button type="button" variant="ghost" className="mr-auto h-10 rounded-full px-4" onClick={() => void use("")}>Back to the default</Button> : null}>
      <Picker name="wf-use-project" label="Project" value={pick} onChange={setPick}
        options={projects.map((x) => ({ value: String(x.id), label: x.name, description: x.workflow ? `now: ${x.now}` : `now: ${x.now} (the organization's default)` }))} />
    </FormDialog>
  );
}


function NewWorkflow({ org, from, open, onClose, onMade }: { org: string; from: string | null; open: boolean; onClose: () => void; onMade: (id: string) => void }) {
  const q = useWorkflows(org);
  const [name, setName] = useState("");
  const [source, setSource] = useState("");
  const [why, setWhy] = useState("");
  const [busy, setBusy] = useState(false);
  // The command that tests the work, for an example that takes one: what this organization's projects already check
  // with, until the person writes another (null: not touched).
  const [check, setCheck] = useState<string | null>(null);
  const st = useAppState();
  const examples = useWorkflowExamples().data?.examples ?? [];
  const agentsQ = useOrgAgents(org);
  // Read the agents afresh each time: what the example would add depends on them, and one may be made elsewhere.
  useEffect(() => { if (open) { setName(""); setSource(from ?? ""); setWhy(""); setRunsAs(""); setCheck(null); void agentsQ.refetch(); } }, [open, from]); // eslint-disable-line react-hooks/exhaustive-deps
  const ids = (q.data?.workflows ?? []).map((w) => w.id);
  const options: PickOption[] = [
    { value: "", label: "Blank", description: "one step, nothing else" },
    ...examples.map((x) => ({ value: `example:${x.id}`, label: `Example: ${x.name}`, description: `${x.steps} steps · ${x.about}` })),
    ...(q.data?.workflows ?? []).filter((w) => w.ok).map((w) => ({ value: w.id, label: `Copy of ${w.name ?? w.id}`, description: `${w.steps} steps` })),
  ];
  const example = source.startsWith("example:") ? examples.find((x) => `example:${x.id}` === source) : undefined;
  // A copy keeps the schedules of the one it is copied from as comments (copyText): the dialog says so.
  const copying = !!source && !example;
  const sourceQ = useQuery<WorkflowView>({ queryKey: ["workflow", org, source], enabled: open && copying,
    queryFn: () => api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`) });
  const schedules = copying ? sourceQ.data?.workflow?.schedules?.length ?? 0 : 0;
  const projectCheck = checkPrefill(((st?.projects ?? []) as { org?: string; check_command?: string }[])
    .find((p) => (p.org || "default") === org && (p.check_command ?? "").trim())?.check_command);
  const checkText = check ?? projectCheck;
  // What choosing the example adds besides the workflow: the agents and prompt files the organization has not got.
  const have = new Set((agentsQ.data?.agents ?? []).map((a) => a.id));
  const newAgents = example ? example.agents.filter((a) => !have.has(a.id)) : [];
  const keptAgents = example ? example.agents.filter((a) => have.has(a.id)) : [];
  // Which login the agents it adds run as: one a task can choose now. An example decides no provider for you; the
  // first ready one is picked, the agent every project runs first.
  const accountsQ = useAccounts({ enabled: !!example && newAgents.length > 0 });
  const loginsOf = (accounts: Account[]) => accounts.filter((a) => a.offered && a.found);
  // What new work runs as when nobody chooses (agent.default) is the person's own pick, ready or not.
  const bestOf = (ls: Account[]) => ls.find((a) => a.new_work_default) ?? ls.find((a) => a.always_offered && signedIn(a)) ?? ls.find(signedIn) ?? ls[0];
  const logins = loginsOf(accountsQ.data?.accounts ?? []);
  const [runsAs, setRunsAs] = useState("");
  const chosen = logins.find((a) => a.id === runsAs) ?? bestOf(logins);
  const loginOptions: PickOption[] = logins.map((a) => ({ value: a.id, label: a.label,
    description: `${a.kind_name}, ${lower1(readiness(a).words)}` }));
  // An example names the workflow it makes, unless a name of the person's own is written already: one click makes it.
  const exampleNames = new Set(examples.map((x) => x.name));
  const pick = (to: string) => {
    setSource(to);
    const x = examples.find((e) => `example:${e.id}` === to);
    if (!name.trim() || exampleNames.has(name.trim())) { setName(x ? x.name : exampleNames.has(name.trim()) ? "" : name); setWhy(""); }
  };
  const make = async () => { setBusy(true); try { await makeIt(); } finally { setBusy(false); } };
  const makeIt = async () => {
    const n = name.trim().replace(/\s+/g, " ");
    if (!n) { setWhy(NAME_FIRST); return; }
    const id = workflowId(n, ids);
    let text = blankText(id, n);
    try {
      if (example) {
        // The agents it adds run as the login chosen here: until the accounts are read there is none to choose, and
        // they would be written as Claude Code's own login. Made only once the accounts are known.
        let account = chosen;
        if (newAgents.length && !accountsQ.data) {
          const r = await accountsQ.refetch();
          if (!r.data) { setWhy(`Your accounts could not be read, so there is no login for the agents it adds to run as${r.error ? `: ${(r.error as Error).message}` : ""}. Try again.`); return; }
          const ls = loginsOf(r.data.accounts ?? []);
          account = ls.find((a) => a.id === runsAs) ?? bestOf(ls);
        }
        const r = await api("POST", `/api/orgs/${enc(org)}/workflow-examples/${enc(example.id)}`, { id, name: n, ...(account && newAgents.length ? { account: account.id } : {}),
          ...(example.takes_check && checkText.trim() ? { check: checkText.trim() } : {}) });
        const made = [...(r.agents ?? []).filter((a: { made: boolean }) => a.made).map((a: { id: string }) => `agent ${a.id}`),
          ...(r.prompts ?? []).filter((p: { made: boolean }) => p.made).map((p: { path: string }) => p.path)];
        toast(made.length ? `Made ${n}, with ${made.join(", ")}.` : `Made ${n}.`);
        againWorkflows();
        void againAgents();
        onMade(id);
        return;
      }
      if (source) text = copyText((await api("GET", `/api/orgs/${enc(org)}/workflows/${enc(source)}`)).text, id, n);
      await api("POST", `/api/orgs/${enc(org)}/workflows`, { text });
    } catch (e) { setWhy((e as Error).message); return; }
    toast(`Made ${n}.`);
    againWorkflows();
    onMade(id);
  };
  return (
    <FormDialog id="wf-new-form" submitId="wf-new-make" open={open} onOpenChange={(o) => !o && onClose()} busy={busy} busyText="Making…" onSubmit={() => void make()}
      title="New workflow" submit="Make it"
      description="A file of its own in this organization’s workflows folder. Nothing is added to it but what you start from.">
      <Field id="wf-new-name" label="Name">
        {(p) => <>
          <TextInput {...p} value={name} autoFocus onChange={(e) => { setName(e.target.value); setWhy(""); }} placeholder="Draft and check" />
          {name.trim() && <p className="font-mono text-xs text-muted-foreground">{workflowId(name.trim(), ids)}.yaml</p>}
          {name.trim() && newId(name.trim(), []) === DEFAULT_ID && (
            <p id="wf-new-default" className="text-xs text-muted-foreground">Not default.yaml: that file is what every new task of this organization gets, in each project that names no workflow. To make a workflow the default, name its file default.yaml in the workflows folder.</p>
          )}
        </>}
      </Field>
      <div className="grid gap-1.5">
        <span className="text-sm font-semibold">Start from</span>
        <Picker name="wf-new-from" label="Start from" value={source} onChange={pick} options={options} />
        {example && (
          <p id="wf-new-example" className="text-xs text-muted-foreground">
            {newAgents.length ? `Adds the agents ${newAgents.map((a) => a.name).join(" and ")}` : "Uses your agents"}
            {newAgents.length && keptAgents.length ? `, and uses your ${keptAgents.map((a) => a.name).join(" and ")}` : ""}
            {`. Adds its prompt files where this organization has none of that name (${example.prompts.join(", ")}). All are files you can change afterwards.`}
          </p>
        )}
      </div>
      {example?.takes_check && (
        <Field id="wf-new-check" label="Command that tests the work" optional
          hint={checkText.trim()
            ? "A step of its own runs it after each build. If it passes, the reviewer is shown its output; if it fails, the work goes back to the builder with what it printed."
            : "Optional, and you can add it later. Without one, nothing runs the tests, and the reviewer, which only reads, is shown no test results."}>
          {(p) => <TextInput {...p} name="check" mono value={checkText} placeholder="make test" onChange={(e) => { setCheck(e.target.value); setWhy(""); }} />}
        </Field>
      )}
      {schedules > 0 && (
        <p id="wf-new-schedules" className="text-xs text-muted-foreground">
          {`Its ${schedules === 1 ? "schedule is" : `${schedules} schedules are`} copied as comments, off: each would fire from both files. Take the # off in the copy to fire ${schedules === 1 ? "it" : "them"} from there instead.`}
        </p>
      )}
      {example && newAgents.length > 0 && (
        <div className="grid gap-1.5">
          <span className="text-sm font-semibold">Its agents run as</span>
          {accountsQ.isPending ? <p id="wf-new-accounts-wait" role="status" className="text-xs text-muted-foreground">Asking your accounts… Make it waits for them.</p>
            : accountsQ.isError ? (
              <p id="wf-new-accounts-error" role="alert" className="text-xs text-destructive">
                {`Your accounts could not be read: ${(accountsQ.error as Error).message}. `}
                <button type="button" className="underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => void accountsQ.refetch()}>Try again</button>
              </p>
            )
            : logins.length ? <Picker name="wf-new-account" label="Its agents run as" value={chosen?.id ?? ""} onChange={setRunsAs} options={loginOptions} />
            : <p className="text-xs text-muted-foreground">No account is offered for tasks yet: its agents use Claude Code’s own login until you change them.</p>}
          {chosen && !signedIn(chosen) && <p className="text-xs text-muted-foreground">{chosen.label} is not signed in yet. Sign it in on the Accounts page before its first task.</p>}
        </div>
      )}
      <Refusal text={why} />
    </FormDialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// One workflow: the graph, the step being changed, and the text.

function Editor({ org, id, onBack, onCopy }: { org: string; id: string; onBack: () => void; onCopy: (from: string) => void }) {
  const q = useWorkflow(org, id);
  const agentsQ = useOrgAgents(org);
  const mobile = useIsMobile();
  const [dialog, confirm] = useConfirm();
  const [draft, setDraftText] = useState<string | null>(null);
  // The version of the file the draft was made from: Save is refused (409) when the file is not that one any more,
  // also after the page read someone else's save live.
  const [from, setFrom] = useState<string | null>(null);
  const [checked, setChecked] = useState<Checked | null>(null);
  const [positions, setPositions] = useState<Positions>({});
  // The step picked and the tab are the address's (`?step=`, `?view=text`): each change is written there.
  const at = useRoute().query;
  const sel = at.step ?? null;
  const tab: WorkflowTab = at.view === "text" ? "text" : "graph";
  const keep = (p: { step?: string | null; tab?: WorkflowTab }) => {
    const now = getRoute().query;
    replace(workflowPlace(org, id, { step: "step" in p ? p.step : now.step, tab: p.tab ?? (now.view === "text" ? "text" : "graph") }));
  };
  const setSel = (step: string | null) => keep({ step });
  const setTab = (t: WorkflowTab) => keep({ tab: t });
  const [details, setDetails] = useState(false);
  const [saving, setSaving] = useState(false);
  const v = q.data;
  const setDraft = (t: string | null) => { setDraftText(t); setFrom(t === null ? null : (f) => f ?? v?.sha ?? null); };
  const text = draft ?? v?.text ?? "";
  const dirty = draft !== null && draft !== v?.text;
  // The steps as last read: the program's reading of the file, each change made here applied at once, and the
  // program's reading of the changed text when it comes back.
  const [own, setOwn] = useState<Model | null>(null);
  const base = useMemo<Model | null>(() => (v?.workflow ? { name: v.workflow.name, about: v.workflow.about, start: v.workflow.start, steps: v.workflow.steps } : null), [v]);
  const model = (dirty ? own : null) ?? base;
  const readOnly = !!v?.builtin;

  // Where the person put the boxes, read once; afterwards the page's own copy is what is drawn and saved.
  const placedOnce = useRef(false);
  useEffect(() => {
    if (v && !placedOnce.current) { placedOnce.current = true; setPositions(v.layout?.positions ?? {}); }
  }, [v]);

  // A text that was changed here is checked by the program as it is typed: what it says is wrong shows before Save.
  // A reading that comes back after the text changed again is of a text that is gone: it is dropped, or it would put
  // back the steps as they were before the later change (and a step added next could take an id already used).
  useEffect(() => {
    if (!dirty) { setChecked(null); return; }
    let current = true;
    const t = setTimeout(() => {
      api<Checked>("POST", `/api/orgs/${enc(org)}/workflows`, { text, check: true }).then((c) => {
        if (!current) return;
        setChecked(c);
        if (c.ok && c.workflow) setOwn({ name: c.workflow.name, about: c.workflow.about, start: c.workflow.start, steps: c.workflow.steps });
      }, (e: Error) => { if (current) setChecked({ ok: false, problems: [{ line: 0, step: "", text: e.message }] }); });
    }, 350);
    return () => { current = false; clearTimeout(t); };
  }, [text, dirty, org]);
  // A step picked that is not in the steps any more (removed here or in the text, or a link to one that is gone) is
  // not left in the address.
  useEffect(() => {
    if (model && sel && !model.steps.some((s) => s.id === sel)) setSel(null);
  }, [model, sel]); // eslint-disable-line react-hooks/exhaustive-deps
  const problems = dirty ? checked?.problems ?? [] : v?.problems ?? [];
  const warnings = dirty ? checked?.warnings ?? [] : v?.warnings ?? [];

  // Box positions are saved a moment after a drag ends; they change nothing but the drawing.
  const layoutTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const saveLayout = (p: Positions) => api("POST", `/api/orgs/${enc(org)}/workflows/${enc(id)}/layout`, { positions: p });
  const moved = (p: Positions) => {
    setPositions(p);
    clearTimeout(layoutTimer.current);
    layoutTimer.current = setTimeout(() => {
      saveLayout(p).catch((e: Error) => toast(`Where the boxes are was not saved: ${e.message}`, true));
    }, 400);
  };

  // One change, or several made as one (a new step's name and the id it gives, an agent and the actions that start
  // it): all of them or none.
  const change = (o: Op | Op[]) => {
    if (readOnly || !model) return false;
    const ops = Array.isArray(o) ? o : [o];
    try { setDraft(ops.reduce((t, x) => edit(t, x), text)); setOwn(ops.reduce((m, x) => apply(m, x), model)); return true; }
    catch (e) { toast(e instanceof FlowForm ? `Not changed here: ${e.message}.` : (e as Error).message, true); return false; }
  };
  const save = async () => {
    if (!v) return;
    // A step with an agent or a prompt that nothing starts does nothing when an item comes in. It is the person's
    // workflow, so it is saved if they say so; they are told first, by the step.
    const idle = idleSteps(model?.steps ?? []);
    if (idle.length && !(await confirm({
      name: "workflow-idle-agents", yes: "Save anyway", no: "Go back",
      title: idle.length === 1 ? `${idle[0].name || idle[0].id} never starts its agent` : `${idle.length} steps never start their agent`,
      body: <span id="wf-idle-save">{`${idle.map((s) => s.name || s.id).join(", ")}: nothing starts ${idle.length === 1 ? "its" : "their"} agent when an item comes in, so the item waits there until you write to it. To start it, pick the step and turn on “Start … when an item comes in”.`}</span>,
    }))) return;
    setSaving(true);
    const { r } = await send(`/api/orgs/${enc(org)}/workflows/${enc(id)}`, { text, base_sha: from ?? v.sha }, WORKFLOW_KEYS);
    if (r) {
      await saveLayout(positions).catch(() => {});
      await queryClient.refetchQueries({ queryKey: ["workflow", org, id] });
      setDraft(null); setOwn(null);
    }
    setSaving(false);
  };
  const back = async () => {
    if (dirty && !(await confirm({ name: "workflow-leave", title: "Leave without saving?", body: "What you changed here is not in the file yet.", yes: "Leave", danger: true }))) return;
    onBack();
  };
  const removeWorkflow = async () => {
    if (!(await confirm({ name: "workflow-remove", danger: true, yes: "Remove", title: `Remove ${v?.name ?? id}?`,
      body: "Its file and where you put its boxes are removed; the record keeps the text. Tasks made on it keep the version they were made with." }))) return;
    const { r } = await send(`/api/orgs/${enc(org)}/workflows/${enc(id)}/remove`, {}, WORKFLOW_KEYS, "Removed.");
    if (r) onBack();
  };

  if (q.isLoading) return <Page title="Workflow" purpose="Reading the file…"><div className="rounded-2xl border bg-card"><LoadingRows rows={4} label="Reading the workflow" /></div></Page>;
  if (q.isError || !v) {
    return (
      <Page title="Workflow" purpose="One workflow of this organization.">
        <div className="rounded-2xl border bg-card"><ErrorState name="workflow" title="This workflow didn’t load" body={(q.error as Error)?.message} onRetry={() => void q.refetch()}
          action={<Button variant="ghost" onClick={onBack}><ArrowLeft />All workflows</Button>} /></div>
      </Page>
    );
  }

  const steps: Step[] = model?.steps ?? [];
  const edges = edgesOf(steps);
  const start = model?.start ?? "";
  const agents: PickOption[] = (agentsQ.data?.agents ?? []).map((a) => ({ value: a.id, label: a.name || a.id, description: a.about || a.id }));
  const agentNames = Object.fromEntries(agents.map((a) => [a.value, a.label]));
  const step = steps.find((s) => s.id === sel) ?? null;
  const addOne = () => {
    const sid = newId("New step", steps.map((s) => s.id));
    // Under the step that is picked, or beside the others; never on top of a box.
    const placed = placeMissing(steps, edges, start, positions);
    const all = Object.values(placed);
    const at = sel && placed[sel] ? { x: placed[sel].x, y: placed[sel].y + GAP_Y } : { x: all.length ? Math.max(...all.map((p) => p.x)) + GAP_X : 0, y: 0 };
    while (all.some((p) => Math.abs(p.x - at.x) < GAP_X * 0.8 && Math.abs(p.y - at.y) < GAP_Y * 0.6)) at.x += GAP_X;
    setPositions({ ...placed, [sid]: at });
    change({ op: "add", step: sid, name: "New step", category: "active" });
    setSel(sid);
    setTab("graph");
  };
  const connect = (from: string, to: string) => {
    const s = steps.find((x) => x.id === from);
    const word = freeWord(Object.keys(s?.outcomes ?? {}));
    change({ op: "outcome", step: from, word, to });
    setSel(from);
  };
  const dropStep = async (s: typeof steps[number]) => {
    const into = edges.filter((e) => e.to === s.id && e.from !== s.id).length;
    if (!(await confirm({ name: "step-remove", danger: true, yes: "Remove", title: `Remove the step ${s.name || s.id}?`,
      body: into ? `${into} arrow${into === 1 ? "" : "s"} into it ${into === 1 ? "goes" : "go"} too. Nothing is saved until you press Save.` : "Nothing is saved until you press Save." }))) return;
    change({ op: "remove", step: s.id });
    setSel(null);
  };

  // A name given to a step the file was not saved with gives it its id too (Add step's new-step becomes planning).
  const saved = (v.workflow?.steps ?? []).map((s) => s.id);
  const named = (s: Step, n: string) => {
    if (!renamable(s, s.name, saved)) { change({ op: "key", step: s.id, key: "name", value: n }); return; }
    const to = newId(n, steps.filter((x) => x.id !== s.id).map((x) => x.id));
    if (to === s.id) { change({ op: "key", step: s.id, key: "name", value: n }); return; }
    if (!change([{ op: "key", step: s.id, key: "name", value: n }, { op: "rename-step", step: s.id, to }])) return;
    if (positions[s.id]) { const { [s.id]: at, ...rest } = positions; setPositions({ ...rest, [to]: at }); }
    setSel(to);
  };
  // An agent or a prompt given to a step that has no actions yet: the agent starts when an item comes in and its
  // outcome is followed, which is what a box with an agent and arrows out of it is drawn to do. The switches in the
  // panel show it, and turn either off.
  const keyed = (s: Step, k: string, val: string | boolean | undefined) => {
    const set: Op = { op: "key", step: s.id, key: k, value: val };
    const first = (k === "agent" || k === "prompt") && !!val && !Object.keys(s.on ?? {}).length;
    change(first ? [set, { op: "action", step: s.id, ...STARTS, on: true }, { op: "action", step: s.id, ...FOLLOWS, on: true }] : set);
  };

  const panel = step ? (
    <StepPanel
      org={org} workflow={id} step={step} steps={steps} start={start} agents={agents} readOnly={readOnly}
      problems={problems.filter((p) => p.step === step.id)}
      onName={(n) => n && named(step, n)}
      onKey={(k, val) => keyed(step, k, val as string | boolean | undefined)}
      onAction={(a, on) => change({ op: "action", step: step.id, ...a, on })}
      onStart={() => change({ op: "top", key: "start", value: step.id })}
      onOutcome={(w, to) => change({ op: "outcome", step: step.id, word: w, to })}
      onRename={(w, to) => {
        // The program's rule for a word of a workflow (workflows.rs, word_ok), said in its words.
        if (!/^[a-z][a-z0-9-]*$/.test(to) || to.length > 40) { toast("An outcome word is a lower-case letter, then lower-case letters, digits and dashes, 40 at most.", true); return; }
        if (to !== w && step.outcomes && to in step.outcomes) { toast(`This step has the word ${to} already.`, true); return; }
        change({ op: "rename-outcome", step: step.id, word: w, to });
      }}
      onDrop={(w) => change({ op: "drop-outcome", step: step.id, word: w })}
      onAddOutcome={() => {
        const other = steps.find((s) => s.id !== step.id) ?? step;
        change({ op: "outcome", step: step.id, word: freeWord(Object.keys(step.outcomes ?? {})), to: other.id });
      }}
      onRemove={() => void dropStep(step)}
      onClose={mobile ? () => setSel(null) : undefined}
    />
  ) : (
    <WorkflowPanel name={model?.name ?? v.name ?? id} about={model?.about ?? ""} start={start} steps={steps}
      readOnly={readOnly || !model} problems={problems} warnings={warnings} onTop={(k, val) => change({ op: "top", key: k as "name", value: val })} />
  );

  return (
    <Page
      title={<span className="flex min-w-0 items-center gap-2"><span className="truncate">{model?.name || v.name || id}</span></span>}
      purpose={readOnly
        ? "The built-in workflow: it is not changed. Copy it to make one of your own."
        : "Steps are boxes and outcomes are arrows. Drag the boxes anywhere; they stay where you put them."}
      actions={
        <div className="flex w-full flex-wrap items-center gap-2 md:w-auto">
          <Button variant="ghost" className="h-10 rounded-full" onClick={() => void back()}><ArrowLeft />All workflows</Button>
          {dirty && <Button variant="outline" className="wb-press h-10 rounded-full" onClick={() => { setDraft(null); setOwn(null); }}><Undo2 />Discard</Button>}
          {!readOnly && (
            <Button id="wf-save" variant={dirty ? "default" : "outline"} className={cn("wb-press h-10 rounded-full px-4", dirty && "wb-glow")} disabled={!dirty || saving} onClick={() => void save()}>
              <Save />{saving ? "Saving…" : dirty ? "Save" : "Saved"}
            </Button>
          )}
          <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="ghost" size="icon" className="size-10" aria-label="More for this workflow" />}><MoreHorizontal /></DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
              <DropdownMenuItem disabled={!v.ok} onClick={() => onCopy(id)}><Copy />Copy</DropdownMenuItem>
              {!readOnly && <DropdownMenuItem variant="destructive" onClick={() => void removeWorkflow()}><Trash2 />Remove</DropdownMenuItem>}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      }
    >
      {dialog}
      <div className="flex flex-wrap items-center gap-2">
        <Tabs value={tab} onValueChange={(t) => setTab(t as WorkflowTab)}>
          <TabsList>
            <TabsTrigger value="graph" id="wf-tab-graph" className="px-3">Graph</TabsTrigger>
            <TabsTrigger value="text" id="wf-tab-text" className="px-3">Text</TabsTrigger>
          </TabsList>
        </Tabs>
        <span className="font-mono text-xs text-muted-foreground">{id}.yaml</span>
        {dirty && <span className="rounded-full bg-wb-s-amber/10 px-2 py-0.5 text-xs font-medium text-foreground">Not saved</span>}
        {problems.length > 0 && <span className="rounded-full bg-destructive/10 px-2 py-0.5 text-xs font-medium text-destructive wb-num">{problems.length} problem{problems.length === 1 ? "" : "s"}</span>}
        <span className="ml-auto flex gap-2">
          {mobile && tab === "graph" && <Button variant="outline" className="h-10 rounded-full" onClick={() => { setSel(null); setDetails(true); }}><Settings2 />Details</Button>}
          {!readOnly && model && <Button id="wf-add-step" variant="outline" className="wb-press h-10 rounded-full" onClick={addOne}><Plus />Add step</Button>}
        </span>
      </div>
      {tab === "graph" ? (
        <div className="flex flex-col gap-4 @min-[48rem]/main:flex-row">
          <div className="relative h-[62dvh] min-h-[380px] w-full min-w-0 overflow-hidden @min-[48rem]/main:w-auto @min-[48rem]/main:flex-1 rounded-2xl border bg-card wb-lift @min-[48rem]/main:h-[min(72dvh,760px)]" id="wf-graph">
            {model ? (
              <Graph steps={steps} edges={edges} start={start} positions={positions} agents={agentNames} selected={sel} readOnly={readOnly}
                onSelect={(s) => { setSel(s); if (s) setDetails(false); }} onMoved={moved} onConnect={connect} onEdgeClick={(from) => setSel(from)} />
            ) : (
              <ErrorState name="workflow-text" title="The text cannot be drawn" body={problems.length ? `${saidLine(problems[0])}. Mend it in the Text tab.` : "Mend it in the Text tab."} action={<Button variant="outline" onClick={() => setTab("text")}>Open the text</Button>} />
            )}
          </div>
          {!mobile && <aside className="w-full shrink-0 overflow-y-auto rounded-2xl border bg-card p-5 wb-lift @min-[48rem]/main:w-80 @min-[48rem]/main:max-h-[min(72dvh,760px)]" aria-label="Step details" id="wf-panel">{panel}</aside>}
        </div>
      ) : (
        <TextTab text={text} readOnly={readOnly} problems={problems.map(saidLine)} onChange={(t) => setDraft(t)} />
      )}
      {mobile && (
        <Sheet open={tab === "graph" && (step !== null || details)} onOpenChange={(o: boolean) => { if (!o) { setSel(null); setDetails(false); } }}>
          <SheetContent side="bottom" className="max-h-[82dvh] overflow-y-auto rounded-t-2xl p-5" showCloseButton={!step}>
            <SheetTitle className="sr-only">{step ? `Step ${step.name}` : "This workflow"}</SheetTitle>
            {panel}
          </SheetContent>
        </Sheet>
      )}
    </Page>
  );
}

function TextTab({ text, readOnly, problems, onChange }: { text: string; readOnly: boolean; problems: string[]; onChange: (t: string) => void }) {
  return (
    <div className="grid gap-3">
      {problems.length > 0 && (
        <ul role="alert" className="grid gap-1 rounded-xl bg-destructive/10 p-3 text-sm text-destructive">
          {problems.map((p, i) => <li key={i}>{p}</li>)}
        </ul>
      )}
      <Textarea
        id="wf-text" aria-label="The workflow's file" spellCheck={false} readOnly={readOnly} value={text}
        onChange={(e) => onChange(e.target.value)}
        className="h-[62dvh] min-h-[320px] resize-y rounded-2xl bg-card p-4 font-mono text-xs leading-relaxed wb-lift"
      />
      <p className="text-xs text-muted-foreground">
        This is the file itself{readOnly ? "" : ": what you change here is what Save writes, comments and all"}. The format is in docs/workflows.md.
      </p>
    </div>
  );
}
