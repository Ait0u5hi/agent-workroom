// @wb-kit name=wb-import-from title="Import from a link or a file (check, then add)" deps=lucide-react ui=dialog,button,input kit=wb-log,wb-picker
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, FileUp, Link2, LoaderCircle, PackagePlus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { logAction } from "./log";
import { Picker, type PickOption } from "./picker";

/** What the person gave: a link they pasted, or a file they picked or dropped. */
export type ImportSource = { kind: "link"; url: string } | { kind: "file"; file: File };

/** What the app found before anything is written. `ok` false blocks Add and shows `problem`. */
export type ImportCheck = {
  ok: boolean;
  /** What will be added, by name ("refactor"). */
  title?: ReactNode;
  /** One line about it: its description. */
  summary?: ReactNode;
  /** Why it cannot be added, in words, with what to do. */
  problem?: ReactNode;
  /** Short facts: "4 files", "MIT", "from github/awesome-copilot at 1a2b3c4". */
  facts?: ReactNode[];
  /** The files that come with it, as paths; a long list is cut and says how many more. */
  files?: string[];
  /** Addable, but worth a second look: "a skill with this name is already in ~/skills". */
  warning?: ReactNode;
  /** Where it can go (or another choice the add needs); `suggested` is picked first. */
  options?: PickOption[];
  suggested?: string;
  /** Anything the app wants back at Add time, such as the id of a staged copy. Not shown. */
  ref?: string;
};

type Phase = { at: "idle" } | { at: "checking" } | { at: "checked"; source: ImportSource; result: ImportCheck } | { at: "adding" };

const FILES_SHOWN = 8;
const units = ["B", "KB", "MB", "GB"];
const bytes = (n: number) => { let i = 0; while (n >= 1000 && i < units.length - 1) { n /= 1000; i++; } return `${i === 0 || n >= 10 ? Math.round(n) : n.toFixed(1)} ${units[i]}`; };

/** Import something in two steps the person can see: paste a link, or pick or drop a file; Check (or Enter, or Add
 *  before a check) asks the app what is there; then Add writes it. Nothing is written until Add is chosen after a
 *  passing check, and changing the link or the file clears the check. A link and a file are one or the other: giving
 *  one clears the other. `accept` limits the file picker (".md,.zip"); a file over `maxBytes` is refused here, before
 *  it is sent. `check` and `add` reject with an Error whose message is shown in the dialog. Every step is logged as
 *  `<name>.check`, `<name>.add`, `<name>.file`. */
export function ImportFrom({ name = "import", open, onOpenChange, title = "Import", body, linkLabel = "Link",
  linkPlaceholder = "https://github.com/owner/repo/tree/main/path", fileLabel = "Or upload a file", accept, maxBytes,
  fileHint, optionLabel = "Add to", addLabel = "Add", check, add, footnote }: {
  name?: string; open: boolean; onOpenChange: (open: boolean) => void;
  title?: ReactNode; body?: ReactNode; linkLabel?: string; linkPlaceholder?: string; fileLabel?: string;
  /** File types the picker offers, as an input's accept attribute. */
  accept?: string;
  /** The largest file taken, in bytes. */
  maxBytes?: number;
  /** Under the drop zone: what kinds of file fit ("a SKILL.md, or a .zip of a skill folder"). */
  fileHint?: ReactNode;
  optionLabel?: string; addLabel?: string;
  check: (source: ImportSource) => Promise<ImportCheck>;
  /** Resolves once it is added; the dialog then closes. Gets the passing check, for its `ref`. */
  add: (source: ImportSource, option: string | undefined, checked: ImportCheck) => Promise<void>;
  /** Under the form: another way to do it (a command to copy), or what happens next. */
  footnote?: ReactNode;
}) {
  const linkId = useId(), fileId = useId(), help = useId();
  const [url, setUrl] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [over, setOver] = useState(false);
  // What is given right now: a check that comes back after it changed is for something no one wants any more.
  const given = useRef<string>("");
  const picker = useRef<HTMLInputElement>(null);
  const [phase, setPhase] = useState<Phase>({ at: "idle" });
  const [option, setOption] = useState<string | undefined>();
  const [error, setError] = useState<ReactNode>(null);
  const keyOf = (s: ImportSource) => s.kind === "link" ? `link:${s.url}` : `file:${s.file.name}:${s.file.size}:${s.file.lastModified}`;
  const reset = () => { if (phase.at === "checked" || phase.at === "checking") setPhase({ at: "idle" }); setError(null); };
  const close = () => {
    given.current = ""; setUrl(""); setFile(null); setPhase({ at: "idle" }); setError(null); setOption(undefined); setOver(false);
    if (picker.current) picker.current.value = "";
    onOpenChange(false);
  };
  const source = (): ImportSource | null => file ? { kind: "file", file } : url.trim() ? { kind: "link", url: url.trim() } : null;

  const takeFile = (f: File | undefined) => {
    if (!f) return;
    logAction(`${name}.file`, { size: f.size });
    if (maxBytes !== undefined && f.size > maxBytes) {
      setFile(null); given.current = ""; reset();
      setError(`${f.name} is ${bytes(f.size)}; files up to ${bytes(maxBytes)} are taken.`);
      return;
    }
    setUrl(""); setFile(f); given.current = keyOf({ kind: "file", file: f }); reset();
  };
  const runCheck = async (s = source()) => {
    if (!s) { setError("Paste a link or choose a file first."); return; }
    const key = keyOf(s);
    logAction(`${name}.check`, { kind: s.kind });
    setError(null);
    setPhase({ at: "checking" });
    try {
      const result = await check(s);
      if (given.current !== key) return; // the link or file changed while this check ran
      setPhase({ at: "checked", source: s, result });
      setOption(result.suggested ?? result.options?.[0]?.value);
    } catch (e) {
      if (given.current !== key) return;
      setPhase({ at: "idle" });
      setError(e instanceof Error ? e.message : "It could not be checked.");
    }
  };
  const runAdd = async () => {
    if (phase.at !== "checked" || !phase.result.ok) return;
    const keep = phase;
    logAction(`${name}.add`, { option });
    setError(null);
    setPhase({ at: "adding" });
    try {
      await add(keep.source, option, keep.result);
      close();
    } catch (e) {
      setPhase(keep);
      setError(e instanceof Error ? e.message : "It was not added.");
    }
  };
  // A file can also be dropped on the zone. The listeners go on the element itself: the zone is the file input's
  // label, which already opens the picker on a click or a key, so drop is a shortcut, not the only way in.
  const drop = useRef({ busy: false, take: takeFile });
  useEffect(() => { drop.current = { busy: phase.at === "checking" || phase.at === "adding", take: takeFile }; });
  const zone = useCallback((el: HTMLLabelElement | null) => {
    if (!el) return;
    const hover = (e: DragEvent) => { e.preventDefault(); if (!drop.current.busy) setOver(true); };
    const leave = () => setOver(false);
    const dropped = (e: DragEvent) => { e.preventDefault(); setOver(false); if (!drop.current.busy) drop.current.take(e.dataTransfer?.files?.[0]); };
    el.addEventListener("dragover", hover); el.addEventListener("dragleave", leave); el.addEventListener("drop", dropped);
    return () => { el.removeEventListener("dragover", hover); el.removeEventListener("dragleave", leave); el.removeEventListener("drop", dropped); };
  }, []);
  const checked = phase.at === "checked" ? phase.result : null;
  const busy = phase.at === "checking" || phase.at === "adding";
  const shown = checked?.files?.slice(0, FILES_SHOWN) ?? [];
  const more = (checked?.files?.length ?? 0) - shown.length;
  return (
    <Dialog open={open} onOpenChange={(o: boolean) => { if (busy) return; if (o) onOpenChange(true); else close(); }}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2"><PackagePlus className="size-4 text-muted-foreground" aria-hidden />{title}</DialogTitle>
          {body && <DialogDescription>{body}</DialogDescription>}
        </DialogHeader>
        <form className="min-w-0 space-y-3" onSubmit={(e) => { e.preventDefault(); if (!busy) void (checked?.ok ? runAdd() : runCheck()); }}>
          <label htmlFor={linkId} className="block text-sm font-medium">{linkLabel}</label>
          <div className="flex gap-2">
            <div className="relative min-w-0 flex-1">
              <Link2 className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden />
              <Input id={linkId} name={`${name}-link`} type="url" inputMode="url" value={url} placeholder={linkPlaceholder} autoComplete="off" spellCheck={false}
                aria-describedby={help} className="pl-8 font-mono text-sm" disabled={phase.at === "adding"}
                onChange={(e) => {
                  setUrl(e.target.value); setFile(null); if (picker.current) picker.current.value = "";
                  given.current = e.target.value.trim() ? `link:${e.target.value.trim()}` : ""; reset();
                }} />
            </div>
            <Button type="button" variant="outline" className="wb-press shrink-0" disabled={busy || (!url.trim() && !file)} onClick={() => void runCheck()}>
              {phase.at === "checking" ? <LoaderCircle className="size-4 animate-spin" aria-hidden /> : null}Check
            </Button>
          </div>
          <div className="space-y-1.5">
            <span id={fileId} className="block text-sm font-medium">{fileLabel}</span>
            <label ref={zone} data-over={over || undefined}
              className={cn("wb-press flex min-h-16 cursor-pointer items-center gap-3 rounded-xl border border-dashed bg-muted/40 px-3 py-2.5 text-sm",
                "focus-within:ring-2 focus-within:ring-ring hover:bg-muted/70 data-[over]:border-primary data-[over]:bg-accent",
                busy && "pointer-events-none opacity-60")}>
              <FileUp className="size-5 shrink-0 text-muted-foreground" aria-hidden />
              <input ref={picker} type="file" name={`${name}-file`} accept={accept} aria-labelledby={fileId} className="sr-only" disabled={busy}
                onChange={(e) => takeFile(e.target.files?.[0])} />
              {file ? (
                <span className="flex min-w-0 flex-1 items-center gap-2">
                  <span className="min-w-0 truncate font-mono text-xs" title={file.name}>{file.name}</span>
                  <span className="shrink-0 text-xs text-muted-foreground">{bytes(file.size)}</span>
                </span>
              ) : (
                <span className="min-w-0 flex-1 text-muted-foreground">Drop a file here, or <span className="font-medium text-foreground underline underline-offset-2">choose one</span></span>
              )}
              {file && (
                <button type="button" aria-label={`Remove ${file.name}`} className="wb-press rounded-md p-1 text-muted-foreground hover:bg-background hover:text-foreground"
                  onClick={(e) => { e.preventDefault(); setFile(null); given.current = ""; if (picker.current) picker.current.value = ""; reset(); }}>
                  <X className="size-4" aria-hidden />
                </button>
              )}
            </label>
            {fileHint && <p className="text-xs text-muted-foreground">{fileHint}</p>}
          </div>
          <p id={help} className="text-xs text-muted-foreground">Check shows what is there. Nothing is written until you choose {addLabel}.</p>
          <div aria-live="polite" className="min-w-0">
            {checked && (checked.ok ? (
              <div className="min-w-0 space-y-2 rounded-xl bg-muted/60 p-3 text-sm" data-check="ok">
                <p className="flex min-w-0 items-center gap-2 font-medium"><CheckCircle2 className="size-4 shrink-0 text-[var(--wb-s-green,var(--primary))]" aria-hidden />
                  <span className="min-w-0 truncate font-mono">{checked.title}</span></p>
                {checked.summary && <p className="line-clamp-3 text-muted-foreground">{checked.summary}</p>}
                {checked.facts && checked.facts.length > 0 && <ul className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground">{checked.facts.map((f, i) => <li key={i}>{f}</li>)}</ul>}
                {shown.length > 0 && (
                  <ul aria-label="Files" className="space-y-0.5 rounded-lg bg-background/70 p-2 font-mono text-xs">
                    {shown.map((f) => <li key={f} className="truncate" title={f}>{f}</li>)}
                    {more > 0 && <li className="font-sans text-muted-foreground">and {more} more</li>}
                  </ul>
                )}
                {checked.warning && <p className="flex items-start gap-2 text-xs"><AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-[var(--wb-s-amber,var(--foreground))]" aria-hidden />{checked.warning}</p>}
                {checked.options && checked.options.length > 0 && (
                  <div className="space-y-1 pt-1">
                    <span className="block text-xs font-medium">{optionLabel}</span>
                    <Picker name={`${name}-option`} label={optionLabel} options={checked.options} value={option} onChange={setOption} />
                  </div>
                )}
              </div>
            ) : (
              <p role="alert" data-check="problem" className="flex items-start gap-2 rounded-xl bg-[var(--wb-s-red-bg,var(--muted))] p-3 text-sm text-[var(--wb-s-red,var(--destructive))]">
                <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden /><span className="min-w-0 break-words">{checked.problem ?? "This cannot be added."}</span>
              </p>
            ))}
            {error && <p role="alert" className="text-sm text-[var(--wb-s-red,var(--destructive))]">{error}</p>}
          </div>
          {footnote && <div className="border-t pt-3 text-xs text-muted-foreground">{footnote}</div>}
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
