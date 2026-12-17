// What the Accounts, Usage and budgets, and Tools pages share: a form dialog, a labelled field, a command to copy, the
// note that "Before you start" asks again, the row of a list that becomes a card on a phone, and how figures are
// written. Each page is still one file; these are only the parts all three draw the same way.
import { useId, useState, type FormEvent, type ReactNode } from "react";
import { AlertTriangle, Check, Copy, MoreHorizontal, ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { act, api } from "@/lib/api";
import { loadConsent } from "@/lib/consent";
import { queryClient } from "@/lib/query";
import { toast } from "@/shell/toast";

// A POST whose answer says in words what happened (`said`): the words are shown, a refusal in its own words (by act,
// which also opens "Before you start" when the refusal asks for it), and the parts of the page named by `keys` are read
// again. `r` is null when it was refused, and `error` then holds the refusal, for the form that sent it to show too.
export async function send<T extends { said?: string }>(path: string, body: unknown, keys: string[][], fallback: string | null = "Saved"):
  Promise<{ r: T | null; error: string | null }> {
  let error: string | null = null;
  const r = await act(async () => {
    try { return await api<T>("POST", path, body); } catch (e) { error = (e as Error).message; throw e; }
  });
  for (const k of keys) void queryClient.invalidateQueries({ queryKey: k });
  if (r && (r.said ?? fallback)) toast((r.said ?? fallback) as string);
  return { r, error };
}

/** A refusal of the server, in its own words, inside the form that was refused. */
export function Refusal({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <p role="alert" className="flex items-start gap-2 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">
      <AlertTriangle className="mt-0.5 size-4 shrink-0" /><span className="min-w-0 break-words">{text}</span>
    </p>
  );
}

/** A dialog that holds one form: its title, a line of what it does, the fields, then Cancel and the one action. */
export function FormDialog({ open, onOpenChange, title, description, children, submit, busy, onSubmit, id, wide }: {
  open: boolean; onOpenChange: (open: boolean) => void; title: ReactNode; description?: ReactNode; children: ReactNode;
  submit: string; busy?: boolean; onSubmit: () => void; id: string; wide?: boolean;
}) {
  const go = (e: FormEvent) => { e.preventDefault(); if (!busy) onSubmit(); };
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className={cn("max-h-[calc(100dvh-2rem)] gap-5 [&_h2]:m-0 [&_p]:m-0 overflow-y-auto rounded-2xl p-5", wide ? "sm:max-w-xl" : "sm:max-w-lg")}>
        <form id={id} noValidate onSubmit={go} className="grid gap-5">
          <DialogHeader>
            <DialogTitle className="text-balance font-display text-xl font-bold tracking-tight">{title}</DialogTitle>
            {description && <DialogDescription>{description}</DialogDescription>}
          </DialogHeader>
          {children}
          <DialogFooter className="-mx-5 -mb-5 rounded-b-2xl px-5">
            <Button type="button" variant="ghost" className="h-10 rounded-full px-4" onClick={() => onOpenChange(false)}>Cancel</Button>
            <Button type="submit" id={`${id}-save`} className="wb-glow wb-press h-10 rounded-full px-5">{busy ? "Saving…" : submit}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** A labelled field: the label, a hint under it, the control, and what is wrong once there is something. */
export function Field({ label, hint, error, children, optional }: {
  label: string; hint?: ReactNode; error?: string | null; optional?: boolean;
  children: (props: { id: string; "aria-describedby"?: string; "aria-invalid"?: boolean }) => ReactNode;
}) {
  const id = useId();
  const hintId = `${id}-hint`, errId = `${id}-err`;
  const described = [hint ? hintId : "", error ? errId : ""].filter(Boolean).join(" ") || undefined;
  return (
    <div className="grid gap-1.5">
      <label htmlFor={id} className="text-sm font-semibold">
        {label}{optional && <span className="font-normal text-muted-foreground"> (optional)</span>}
      </label>
      {hint && <p id={hintId} className="-mt-1 text-xs text-muted-foreground">{hint}</p>}
      {children({ id, "aria-describedby": described, "aria-invalid": error ? true : undefined })}
      {error && <p id={errId} role="alert" className="text-xs font-medium text-destructive">{error}</p>}
    </div>
  );
}

/** A text input sized for a form in a dialog. */
export function TextInput({ mono, className, ...props }: React.ComponentProps<"input"> & { mono?: boolean }) {
  return <Input {...props} className={cn("h-10 rounded-lg", mono && "font-mono text-sm", className)} />;
}

/** A choice of two to four, drawn as pills in a row (a radio group): for the few choices a form leads with. */
export function Segmented<T extends string>({ name, label, options, value, onChange }: {
  name: string; label: string; options: { value: T; label: string }[]; value: T; onChange: (v: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex w-fit flex-wrap gap-1 justify-self-start rounded-full bg-muted p-1">
      {options.map((o) => (
        <button
          key={o.value} type="button" role="radio" aria-checked={value === o.value} data-slot="segment" data-name={name} data-value={o.value}
          onClick={() => onChange(o.value)}
          className={cn(
            "wb-press h-8 rounded-full px-3 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
            value === o.value ? "bg-background text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground",
          )}
        >{o.label}</button>
      ))}
    </div>
  );
}

/** A command for the person's own terminal, with a button that copies it. */
export function Command({ text, className }: { text: string; className?: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try { await navigator.clipboard.writeText(text); setCopied(true); setTimeout(() => setCopied(false), 1500); }
    catch { toast("The browser did not let the page copy. Select the command and copy it yourself.", true); }
  };
  return (
    <div className={cn("flex min-w-0 items-center gap-2 rounded-lg bg-muted py-1 pl-3 pr-1", className)}>
      <code data-slot="command" className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap py-1 font-mono text-xs">{text}</code>
      <Button type="button" variant="ghost" size="icon" className="size-8 shrink-0 rounded-md" aria-label={copied ? "Copied" : "Copy the command"} onClick={() => void copy()}>
        {copied ? <Check className="size-4 text-wb-s-green" /> : <Copy className="size-4" />}
      </Button>
    </div>
  );
}

/** "Before you start" must be read again before the next agent starts: said once, with the button that opens it. */
export function ConsentNote({ needed }: { needed?: boolean }) {
  if (!needed) return null;
  return (
    <div role="status" className="flex flex-wrap items-center gap-3 rounded-2xl bg-wb-s-amber/10 px-4 py-3 text-sm text-foreground">
      <ShieldAlert className="size-4 shrink-0 text-wb-s-amber" />
      <span className="min-w-0 flex-1">What agents may use has changed, so <b>“Before you start”</b> asks you again before the next agent starts.</span>
      <Button variant="outline" className="h-9 rounded-full" onClick={() => void loadConsent()}>Read it</Button>
    </div>
  );
}

/** What is wrong with the settings as Workroom reads them, said once at the top of a page. */
export function ProblemNote({ problem }: { problem?: string | null }) {
  if (!problem) return null;
  return (
    <div role="alert" className="flex items-start gap-3 rounded-2xl bg-wb-s-red/10 px-4 py-3 text-sm text-foreground">
      <AlertTriangle className="mt-0.5 size-4 shrink-0 text-wb-s-red" />
      <span className="min-w-0 flex-1 break-words">{problem}</span>
    </div>
  );
}

export type MenuAction = { label: string; icon?: React.ComponentType<{ className?: string }>; run: () => void; danger?: boolean; id?: string };

/** The "more" menu of a row: its actions, the one that takes something away last and apart. */
export function RowMenu({ label, actions }: { label: string; actions: MenuAction[] }) {
  const safe = actions.filter((a) => !a.danger), danger = actions.filter((a) => a.danger);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon" className="size-10 rounded-full" aria-label={label} />}
      >
        <MoreHorizontal className="size-4" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-44">
        {safe.map((a) => (
          <DropdownMenuItem key={a.label} id={a.id} onClick={a.run} className="gap-2 py-2">
            {a.icon && <a.icon className="size-4" />}{a.label}
          </DropdownMenuItem>
        ))}
        {safe.length > 0 && danger.length > 0 && <DropdownMenuSeparator />}
        {danger.map((a) => (
          <DropdownMenuItem key={a.label} id={a.id} variant="destructive" onClick={a.run} className="gap-2 py-2">
            {a.icon && <a.icon className="size-4" />}{a.label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** When a rest ends: the time, and the date too when it is not today. */
export function restEnds(ts: number) {
  const d = new Date(ts * 1000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? time : `${d.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" })} ${time}`;
}

/** A short pill that names a state in words, with its icon; the tone is a status role, never a colour of its own. */
export function Pill({ tone = "muted", icon: Icon, children, title }: {
  tone?: "green" | "amber" | "red" | "muted" | "primary"; icon?: React.ComponentType<{ className?: string }>; children: ReactNode; title?: string;
}) {
  const tones = {
    green: "bg-wb-s-green/10 text-wb-s-green", amber: "bg-wb-s-amber/10 text-wb-s-amber", red: "bg-wb-s-red/10 text-wb-s-red",
    muted: "bg-muted text-muted-foreground", primary: "bg-primary/10 text-primary",
  };
  return (
    <span title={title} className={cn("inline-flex max-w-full items-center gap-1.5 whitespace-nowrap rounded-full px-2.5 py-1 text-xs font-semibold", tones[tone])}>
      {Icon && <Icon className="size-3.5 shrink-0" />}<span className="truncate">{children}</span>
    </span>
  );
}

/** The card a list of rows sits in, with its heading and actions. */
export function ListCard({ title, count, actions, children, id }: { title: ReactNode; count?: number; actions?: ReactNode; children: ReactNode; id?: string }) {
  return (
    <section id={id} className="wb-enter wb-lift overflow-hidden rounded-2xl bg-card">
      <div className="flex flex-wrap items-center gap-3 px-5 pb-3 pt-4">
        <h2 className="mr-auto text-balance font-display text-xl font-bold tracking-tight">
          {title}{count !== undefined && <span className="wb-num ml-2 font-mono text-sm font-normal text-muted-foreground">{count}</span>}
        </h2>
        {actions}
      </div>
      {children}
    </section>
  );
}

// ------------------------------------------------------------------------------------------------- figures

const usd = (n: number) => new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: n !== 0 && Math.abs(n) < 0.1 ? 4 : 2,
}).format(n);
/** Dollars as reported; not reported is said, never written as $0. */
export const dollars = (n: number | null | undefined) => (n === null || n === undefined ? "not reported" : usd(n));
export const whole = (n: number | null | undefined) => (n === null || n === undefined ? "—" : new Intl.NumberFormat("en-US").format(n));
export const compact = (n: number) => new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(n);
/** A time the program gave in seconds since 1970, as a short local date and time. */
export const when = (secs: number) => new Date(secs * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
