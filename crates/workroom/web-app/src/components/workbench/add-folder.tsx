// @wb-kit name=wb-add-folder title="Add a folder (check, then add)" deps=lucide-react ui=dialog,button,input kit=wb-log,wb-picker
import { useId, useRef, useState, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, FolderPlus, LoaderCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { logAction } from "./log";
import { Picker, type PickOption } from "./picker";

/** What the app found at a folder before anything is written. `ok` false blocks Add and shows `problem`. */
export type FolderCheck = {
  ok: boolean;
  /** The folder as the app will store it (expanded, normalised): shown back so the person sees what is added. */
  path?: string;
  /** Why it cannot be added, in words, with what to do. */
  problem?: ReactNode;
  /** Short facts: "12 skills", "in a git repository". */
  facts?: ReactNode[];
  /** Addable, but worth a second look: "no SKILL.md found yet". */
  warning?: ReactNode;
  /** A few names found there, as a preview. */
  sample?: string[];
  /** Choices for how to read the folder (a layout, a kind); `suggested` is picked first. */
  options?: PickOption[];
  suggested?: string;
};

type Phase = { at: "idle" } | { at: "checking" } | { at: "checked"; path: string; result: FolderCheck } | { at: "adding" };

/** Add a folder in two steps the person can see: type or pick a path, Check (or Enter, or Add before a check) asks
 *  the app what is there, then Add writes it. Nothing is written until Add is chosen after a passing check; changing
 *  the path clears the check. `check` and `add` reject with an
 *  Error whose message is shown in the dialog. Every step is logged as `<name>.check`, `<name>.add`. */
export function AddFolder({ name = "folder", open, onOpenChange, title = "Add a folder", body, label = "Folder",
  placeholder = "~/path/to/folder", suggestions, optionLabel = "Read it as", addLabel = "Add", check, add, footnote }: {
  name?: string; open: boolean; onOpenChange: (open: boolean) => void;
  title?: ReactNode; body?: ReactNode; label?: string; placeholder?: string;
  /** Paths offered as one-click fills (folders the app knows exist). */
  suggestions?: string[];
  optionLabel?: string; addLabel?: string;
  check: (path: string) => Promise<FolderCheck>;
  /** Resolves once the folder is added; the dialog then closes. */
  add: (path: string, option: string | undefined) => Promise<void>;
  /** Under the form: another way to do it (a command to copy), or what happens next. */
  footnote?: ReactNode;
}) {
  const field = useId(), help = useId();
  const [path, setPath] = useState("");
  // The path as typed right now: a check that comes back after the field changed is for a path no one wants any more.
  const typed = useRef("");
  const [phase, setPhase] = useState<Phase>({ at: "idle" });
  const [option, setOption] = useState<string | undefined>();
  const [error, setError] = useState<ReactNode>(null);
  const close = () => { typed.current = ""; setPath(""); setPhase({ at: "idle" }); setError(null); setOption(undefined); onOpenChange(false); };

  const runCheck = async (p = path) => {
    const want = p.trim();
    if (!want) { setError("Type a folder first."); return; }
    logAction(`${name}.check`, {});
    setError(null);
    setPhase({ at: "checking" });
    try {
      const result = await check(want);
      if (typed.current.trim() !== want) return; // the field changed while this check ran; its onChange reset the phase
      setPhase({ at: "checked", path: want, result });
      setOption(result.suggested ?? result.options?.[0]?.value);
    } catch (e) {
      if (typed.current.trim() !== want) return;
      setPhase({ at: "idle" });
      setError(e instanceof Error ? e.message : "The folder could not be checked.");
    }
  };
  const runAdd = async () => {
    if (phase.at !== "checked" || !phase.result.ok) return;
    const target = phase.path;
    const keep = phase;
    logAction(`${name}.add`, { option });
    setError(null);
    setPhase({ at: "adding" });
    try {
      await add(target, option);
      close();
    } catch (e) {
      setPhase(keep);
      setError(e instanceof Error ? e.message : "The folder was not added.");
    }
  };
  const checked = phase.at === "checked" ? phase.result : null;
  const busy = phase.at === "checking" || phase.at === "adding";
  return (
    <Dialog open={open} onOpenChange={(o: boolean) => { if (busy) return; if (o) onOpenChange(true); else close(); }}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2"><FolderPlus className="size-4 text-muted-foreground" aria-hidden />{title}</DialogTitle>
          {body && <DialogDescription>{body}</DialogDescription>}
        </DialogHeader>
        <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (!busy) void (checked?.ok ? runAdd() : runCheck()); }}>
          <label htmlFor={field} className="block text-sm font-medium">{label}</label>
          <div className="flex gap-2">
            <Input id={field} name={`${name}-path`} value={path} placeholder={placeholder} autoComplete="off" spellCheck={false}
              aria-describedby={help} className="min-w-0 flex-1 font-mono text-sm" disabled={phase.at === "adding"}
              onChange={(e) => { typed.current = e.target.value; setPath(e.target.value); if (phase.at === "checked" || phase.at === "checking") setPhase({ at: "idle" }); setError(null); }} />
            <Button type="button" variant="outline" className="wb-press shrink-0" disabled={busy || !path.trim()} onClick={() => void runCheck()}>
              {phase.at === "checking" ? <LoaderCircle className="size-4 animate-spin" aria-hidden /> : null}Check
            </Button>
          </div>
          <p id={help} className="text-xs text-muted-foreground">Enter checks the folder. Nothing is written until you choose {addLabel}.</p>
          {suggestions && suggestions.length > 0 && phase.at !== "checked" && (
            <div className="flex flex-wrap items-center gap-1.5 text-xs">
              <span className="text-muted-foreground">Found on this machine:</span>
              {suggestions.map((s) => (
                <button key={s} type="button" onClick={() => { logAction(`${name}.suggestion`, {}); typed.current = s; setPath(s); void runCheck(s); }}
                  className="wb-press min-h-7 rounded-full bg-muted px-2.5 font-mono hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">{s}</button>
              ))}
            </div>
          )}
          <div aria-live="polite">
            {checked && (checked.ok ? (
              <div className="space-y-2 rounded-xl bg-muted/60 p-3 text-sm" data-check="ok">
                <p className="flex items-center gap-2 font-medium"><CheckCircle2 className="size-4 shrink-0 text-[var(--wb-s-green,var(--primary))]" aria-hidden />
                  <code className="min-w-0 truncate font-mono text-xs" title={checked.path}>{checked.path ?? (phase.at === "checked" ? phase.path : "")}</code></p>
                {checked.facts && checked.facts.length > 0 && <ul className="flex flex-wrap gap-x-3 gap-y-1 text-muted-foreground">{checked.facts.map((f, i) => <li key={i}>{f}</li>)}</ul>}
                {checked.sample && checked.sample.length > 0 && <p className="text-xs text-muted-foreground">e.g. <span className="font-mono">{checked.sample.join(", ")}</span></p>}
                {checked.warning && <p className="flex items-start gap-2 text-xs"><AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-[var(--wb-s-amber,var(--foreground))]" aria-hidden />{checked.warning}</p>}
                {checked.options && checked.options.length > 1 && (
                  <div className="space-y-1 pt-1">
                    <span className="block text-xs font-medium">{optionLabel}</span>
                    <Picker name={`${name}-option`} label={optionLabel} options={checked.options} value={option} onChange={setOption} />
                  </div>
                )}
              </div>
            ) : (
              <p role="alert" data-check="problem" className="flex items-start gap-2 rounded-xl bg-[var(--wb-s-red-bg,var(--muted))] p-3 text-sm text-[var(--wb-s-red,var(--destructive))]">
                <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden /><span>{checked.problem ?? "This folder cannot be added."}</span>
              </p>
            ))}
            {error && <p role="alert" className="text-sm text-[var(--wb-s-red,var(--destructive))]">{error}</p>}
          </div>
          {footnote && <div className={cn("border-t pt-3 text-xs text-muted-foreground")}>{footnote}</div>}
          <DialogFooter>
            <Button type="button" variant="outline" className="wb-press" disabled={busy} onClick={close}>Cancel</Button>
            <Button type="submit" className="wb-press">
              {phase.at === "adding" && <LoaderCircle className="size-4 animate-spin" aria-hidden />}{addLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
