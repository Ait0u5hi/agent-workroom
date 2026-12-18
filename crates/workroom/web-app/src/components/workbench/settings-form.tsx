// @wb-kit name=wb-settings-form title="Settings form" deps=sonner ui=input,label,switch,select,button,sonner kit=wb-log,wb-notify
import { useRef, useState, type FormEvent, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { logAction } from "./log";
import { notify } from "./notify";

// shadcn's Radix switch is 32x18 with no hit area around it (the Base UI one has one): reach 24 px tall either way.
const HIT = "relative after:absolute after:-inset-1 after:content-['']";

export type Value = string | boolean;
export type Field =
  | { kind: "text"; id: string; label: string; hint?: string; required?: boolean; pattern?: string; type?: "text" | "email" | "url" | "number"; error?: string; mono?: boolean }
  | { kind: "switch"; id: string; label: string; hint?: string }
  | { kind: "select"; id: string; label: string; hint?: string; options: { value: string; label: string }[] };
export type Section = { id: string; title: string; body?: ReactNode; fields: Field[] };

/** Sections with a title and a line of why on the left, fields on the right (Vercel, Linear settings). Native
 *  validation (required, pattern, type) with the error shown only once the person has touched the field, the way
 *  :user-invalid behaves. The save bar appears only when something changed; Save and Discard are logged. */
export function SettingsForm({ sections, values: initial, onSave }: {
  sections: Section[]; values: Record<string, Value>; onSave?: (values: Record<string, Value>) => void;
}) {
  const [saved, setSaved] = useState(initial);
  const [values, setValues] = useState(initial);
  const [touched, setTouched] = useState<Set<string>>(new Set());
  const [bad, setBad] = useState<Set<string>>(new Set());
  const form = useRef<HTMLFormElement>(null);
  const changed = Object.keys(values).filter((k) => values[k] !== saved[k]);
  const set = (id: string, v: Value) => setValues((s) => ({ ...s, [id]: v }));
  const mark = (el: HTMLInputElement) => {
    setTouched((t) => new Set(t).add(el.name));
    setBad((b) => { const n = new Set(b); if (el.checkValidity()) n.delete(el.name); else n.add(el.name); return n; });
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const el = form.current!;
    if (!el.checkValidity()) {
      const invalid = [...el.querySelectorAll<HTMLInputElement>("input:invalid")].map((i) => i.name);
      setTouched(new Set(invalid)); setBad(new Set(invalid));
      logAction("settings.invalid", { fields: invalid });
      el.querySelector<HTMLInputElement>("input:invalid")?.focus();
      return;
    }
    const before = saved;
    setSaved(values); onSave?.(values);
    notify("settings.save", "Settings saved", { body: changed.join(", "), detail: { fields: changed }, undo: () => { setSaved(before); setValues(before); } });
  };
  const discard = () => { logAction("settings.discard", { fields: changed }); setValues(saved); setTouched(new Set()); setBad(new Set()); };
  return (
    <form ref={form} noValidate onSubmit={submit} className="space-y-4 pb-20">
      {sections.map((s) => (
        <section key={s.id} className="wb-enter wb-lift grid gap-5 rounded-2xl bg-card p-5 md:grid-cols-[minmax(0,16rem)_1fr] md:gap-8">
          <div>
            <h2 className="text-balance font-display text-lg font-bold tracking-tight">{s.title}</h2>
            {s.body && <p className="mt-1 text-sm text-muted-foreground">{s.body}</p>}
          </div>
          <div className="space-y-5">
            {s.fields.map((f) => {
              const err = f.kind === "text" && touched.has(f.id) && bad.has(f.id);
              const hintId = `${f.id}-hint`;
              return (
                <div key={f.id} className={cn(f.kind === "switch" && "flex items-start justify-between gap-4")}>
                  <div className={cn(f.kind !== "switch" && "mb-1.5")}>
                    <Label htmlFor={f.id} className="font-semibold">{f.label}{f.kind === "text" && f.required && <span className="text-muted-foreground"> *</span>}</Label>
                    {f.hint && <p id={hintId} className="mt-0.5 text-xs text-muted-foreground">{f.hint}</p>}
                  </div>
                  {f.kind === "text" && (
                    <>
                      <Input
                        id={f.id} name={f.id} type={f.type ?? "text"} required={f.required} pattern={f.pattern}
                        value={String(values[f.id] ?? "")} aria-invalid={err || undefined} aria-describedby={f.hint ? hintId : undefined}
                        className={cn("max-w-md", f.mono && "font-mono", err && "border-destructive focus-visible:ring-destructive")}
                        onChange={(e) => { set(f.id, e.target.value); if (touched.has(f.id)) mark(e.target); }}
                        onBlur={(e) => mark(e.target)}
                      />
                      {err && <p role="alert" className="mt-1.5 text-xs font-medium text-destructive">{f.error ?? "Check this value."}</p>}
                    </>
                  )}
                  {f.kind === "switch" && (
                    <Switch id={f.id} className={HIT} checked={Boolean(values[f.id])} aria-describedby={f.hint ? hintId : undefined}
                      onCheckedChange={(v) => { logAction("settings.toggle", { id: f.id, on: v }); set(f.id, v); }} />
                  )}
                  {f.kind === "select" && (
                    <Select value={String(values[f.id] ?? "")} onValueChange={(v: string | null) => { logAction("settings.select", { id: f.id, value: v }); set(f.id, v ?? ""); }}>
                      <SelectTrigger id={f.id} className="max-w-md"><SelectValue /></SelectTrigger>
                      <SelectContent>{f.options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}</SelectContent>
                    </Select>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      ))}
      {changed.length > 0 && (
        <section aria-label="Unsaved changes" className="wb-float fixed inset-x-3 bottom-3 z-40 mx-auto flex max-w-xl items-center gap-3 rounded-2xl bg-card px-4 py-3">
          <span className="mr-auto text-sm"><b>{changed.length}</b> unsaved {changed.length === 1 ? "change" : "changes"}</span>
          <Button type="button" variant="ghost" className="rounded-full" onClick={discard}>Discard</Button>
          <Button type="submit" className="wb-glow rounded-full">Save</Button>
        </section>
      )}
    </form>
  );
}
