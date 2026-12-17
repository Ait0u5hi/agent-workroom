import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { FileText, PenLine, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { Picker } from "@/components/workbench/picker";
import { api, ApiError } from "../../lib/api";
import { queryClient } from "../../lib/query";
import { toast } from "../../shell/toast";

// A step's prompt: the file its agent is told, written where the workflow is built. The file is saved on its own,
// at once (POST /api/orgs/ORG/prompts); which file a step names is part of the workflow's text, saved with Save.

const enc = encodeURIComponent;
export type PromptUse = { workflow: string; workflow_name: string; step: string; step_name: string };
export type PromptListed = { path: string; used_by: PromptUse[]; writable: boolean; sha?: string; chars?: number; problem: string | null };
type PromptView = { path: string; text: string; sha: string; chars: number; used_by: PromptUse[]; writable: boolean; max_bytes: number };

export const usePrompts = (org: string) =>
  useQuery<{ prompts: PromptListed[]; max_bytes: number }>({ queryKey: ["prompts", org], queryFn: () => api("GET", `/api/orgs/${enc(org)}/prompts`) });

// One prompt's text; a file that is not there is null, not an error.
export const usePrompt = (org: string, path: string | undefined) =>
  useQuery<PromptView | null>({
    queryKey: ["prompt", org, path ?? ""], enabled: !!path,
    queryFn: () => api<PromptView>("GET", `/api/orgs/${enc(org)}/prompts?path=${enc(path ?? "")}`)
      .catch((e: ApiError) => { if (e.status === 404) return null; throw e; }),
  });

const againPrompts = () => { for (const key of ["prompts", "prompt"]) void queryClient.invalidateQueries({ queryKey: [key] }); };

// A free file name under prompts/ for a step, from its id: prompts/review.md, then prompts/review-2.md.
export function promptPathFor(workflow: string, step: string, taken: string[]): string {
  const base = `prompts/${step || workflow || "step"}`;
  for (let n = 1; ; n++) {
    const p = n === 1 ? `${base}.md` : `${base}-${n}.md`;
    if (!taken.includes(p)) return p;
  }
}

// The step panel's part: which prompt the step names, a look at its first lines, and the buttons to write it.
export function StepPrompt({ org, workflow, step, path, readOnly, onPick }: {
  org: string; workflow: string; step: string; path?: string; readOnly: boolean; onPick: (path: string | undefined) => void;
}) {
  const list = usePrompts(org);
  const one = usePrompt(org, path);
  const [editing, setEditing] = useState<{ path: string; made: boolean } | null>(null);
  const files = list.data?.prompts ?? [];
  const taken = files.map((p) => p.path);
  // The files that are there: a path a workflow names whose file is missing is listed too, and is the one "Write it"
  // writes, so it does not count as taken (the server refuses a new file where there is one).
  const there = files.filter((p) => !p.problem).map((p) => p.path);
  const missing = !!path && one.data === null;
  const lines = (one.data?.text ?? "").trim().split("\n").slice(0, 4).join("\n");
  const options = [
    { value: "", label: "None", description: "the agent is told the item's title and text" },
    ...files.filter((p) => !p.problem || p.path === path).map((p) => ({
      value: p.path, label: p.path.replace(/^prompts\//, ""),
      description: p.used_by.length ? `named by ${p.used_by.map((u) => u.step_name).join(", ")}` : "named by no step",
    })),
    ...(path && !taken.includes(path) ? [{ value: path, label: path, description: "not there" }] : []),
  ];
  return (
    <section className="grid grid-cols-1 gap-2" aria-label="Prompt" data-part="step-prompt">
      <h3 className="text-balance text-xs font-semibold text-muted-foreground">Prompt</h3>
      <p className="text-xs text-muted-foreground">What the step&apos;s agent is told each time it starts, before the item&apos;s own text.</p>
      <Picker name="wf-prompt" label="Prompt file" value={path ?? ""} options={options}
        onChange={(v) => !readOnly && onPick(v || undefined)} />
      {path && (
        <div className="rounded-lg bg-muted/60 p-3 text-sm" id="wf-prompt-look">
          {one.isLoading ? <p className="text-xs text-muted-foreground">Reading {path}…</p>
            : one.isError ? <p className="text-xs text-destructive">{(one.error as Error).message}</p>
            : missing ? <p className="text-xs text-destructive">There is no file {path} yet: write it, or pick another.</p>
            : lines ? <pre className="line-clamp-4 whitespace-pre-wrap break-words font-sans text-xs text-muted-foreground">{lines}</pre>
            : <p className="text-xs text-muted-foreground">The file is empty.</p>}
        </div>
      )}
      {!readOnly && (
        <div className="flex flex-wrap gap-2">
          {path && (one.data?.writable || (missing && path.startsWith("prompts/"))) && (
            <Button id="wf-prompt-edit" variant="outline" className="wb-press h-9 w-fit rounded-full" onClick={() => setEditing({ path, made: missing })}>
              <PenLine />{missing ? "Write it" : "Edit prompt"}
            </Button>
          )}
          <Button id="wf-prompt-new" variant={path ? "ghost" : "outline"} className="wb-press h-9 w-fit rounded-full"
            onClick={() => setEditing({ path: promptPathFor(workflow, step, taken), made: true })}>
            <Plus />New prompt
          </Button>
        </div>
      )}
      <PromptDialog org={org} open={editing !== null} path={editing?.path ?? ""} made={!!editing?.made} taken={there}
        onClose={() => setEditing(null)}
        onSaved={(p) => { setEditing(null); if (p !== path) onPick(p); }} />
    </section>
  );
}

function PromptDialog({ org, open, path: first, made, taken, onClose, onSaved }: {
  org: string; open: boolean; path: string; made: boolean; taken: string[]; onClose: () => void; onSaved: (path: string) => void;
}) {
  const one = usePrompt(org, open && !made ? first : undefined);
  const [path, setPath] = useState(first);
  const [text, setText] = useState("");
  const [why, setWhy] = useState("");
  const [saving, setSaving] = useState(false);
  // The version of the file the editor's text was read from: the change is saved over that version only. A later
  // reading (the file changed meanwhile, read again live) does not move it, so the save is refused, not written over
  // what someone else saved. `null` is a file that was not there when it was read.
  const [base, setBase] = useState<string | null | undefined>(undefined);
  useEffect(() => { if (open) { setPath(first); setText(""); setWhy(""); setBase(undefined); } }, [open, first]);
  useEffect(() => {
    if (!open || made || base !== undefined || one.data === undefined) return;
    setText(one.data?.text ?? "");
    setBase(one.data ? one.data.sha : null);
  }, [open, made, one.data, base]);
  const unread = !made && base === undefined;
  const max = one.data?.max_bytes ?? 16384;
  const bytes = new TextEncoder().encode(text).length;
  const save = async () => {
    const p = path.trim();
    if (!/^prompts\/[^/].*\.(md|txt)$/.test(p)) { setWhy("A prompt's name is prompts/NAME.md (or .txt)."); return; }
    if (made && taken.includes(p)) { setWhy(`There is a prompt ${p} already: pick it in the list, or give this one another name.`); return; }
    if (bytes > max) { setWhy(`A prompt is at most ${max >> 10} KB.`); return; }
    // A change is saved only over the version it was made from: with the file unread there is none to name.
    if (unread) { setWhy(one.isError ? "The file could not be read, so a change to it cannot be saved: Try again first." : "The file is still being read."); return; }
    setSaving(true);
    try {
      const r = await api("POST", `/api/orgs/${enc(org)}/prompts`,
        made || base === null ? { path: p, text, new: true } : { path: p, text, base_sha: base });
      againPrompts();
      toast(made ? `Wrote ${p}. Save the workflow to use it in this step.` : r.said ?? "Saved.");
      onSaved(p);
    } catch (e) { setWhy((e as Error).message); }
    finally { setSaving(false); }
  };
  const uses = one.data?.used_by ?? [];
  return (
    <Dialog open={open} onOpenChange={(o: boolean) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2"><FileText className="size-4 text-primary" />{made ? "New prompt" : "Edit prompt"}</DialogTitle>
          <DialogDescription>
            {made
              ? "A file in this organization’s prompts folder. The step’s agent is told it each time the step starts it."
              : uses.length > 1
                ? `${uses.length} steps tell their agent this file: ${uses.map((u) => `${u.step_name} (${u.workflow_name})`).join(", ")}. A change reaches each of them.`
                : "Saved at once. The next start of the step reads it; turns that ran before keep what they were told."}
          </DialogDescription>
        </DialogHeader>
        <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void save(); }}>
          <div className="grid gap-1.5">
            <Label htmlFor="wf-prompt-path">File</Label>
            <Input id="wf-prompt-path" className="h-9 font-mono text-xs" value={path} readOnly={!made}
              onChange={(e) => { setPath(e.target.value); setWhy(""); }} />
          </div>
          <div className="grid gap-1.5">
            <Label htmlFor="wf-prompt-text">What the agent is told</Label>
            {unread && one.isError
              ? <div role="alert" className="grid justify-items-start gap-2 rounded-lg bg-destructive/10 p-3 text-sm text-destructive">
                  <span>{path} could not be read: {(one.error as Error).message}</span>
                  <Button id="wf-prompt-retry" type="button" size="sm" variant="outline" className="wb-press h-8 rounded-full" onClick={() => void one.refetch()}>Try again</Button>
                </div>
              : unread
              ? <p className="text-sm text-muted-foreground" aria-busy="true">Reading the file…</p>
              : <Textarea id="wf-prompt-text" value={text} rows={14} spellCheck autoFocus
                  placeholder="Read the change on the item's branch. Say what is wrong with it, file and line, and what to do instead."
                  className="min-h-[240px] resize-y font-mono text-xs leading-relaxed"
                  onChange={(e) => { setText(e.target.value); setWhy(""); }} />}
            <p className={bytes > max ? "wb-num text-xs text-destructive" : "wb-num text-xs text-muted-foreground"}>
              {bytes < 1024 ? `${bytes} bytes` : `${(bytes / 1024).toFixed(1)} KB`} of {max >> 10} KB. Plain text or Markdown. The outcome words and the item come after it by themselves.
            </p>
          </div>
          {why && <p role="alert" className="text-sm text-destructive">{why}</p>}
          <DialogFooter className="gap-2">
            <Button type="button" variant="outline" onClick={onClose}>Cancel</Button>
            <Button id="wf-prompt-save" type="submit" disabled={saving}>{saving ? "Saving…" : made ? "Write it" : "Save"}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
