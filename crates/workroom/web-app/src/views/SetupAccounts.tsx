// Setup's account step: what agents run as. It lists the accounts Accounts lists (a login of a program found on this
// machine, an API key, a model server of the person's own), says in Accounts' words whether each can run a turn now,
// and lets the person pick the one new work runs as, or add one with Accounts' own form. Nothing here calls a model:
// "Check again" asks each program for its sign-in and each server for its models, as Accounts does.
// Setup is one of page.css's islands (`.legacy`), so the kit's reset does not reach inside it: lists and borders say
// their margins and colours here themselves.
import { useEffect, useRef, useState } from "react";
import { Check, CircleAlert, CircleCheck, Plus, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState, ErrorState, LoadingRows } from "@/components/workbench";
import { Pill } from "@/components/app/pill";
import { CopyText } from "@/components/app/copy";
import { readiness, runNewWorkAs, wayOf, type Account } from "@/lib/accounts";
import { useAccounts, useAgentPrograms } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { AccountDialog, WAY } from "../pages/account-dialog";

/** Can run a turn now, as Accounts' state pill says it ("Signed in", "Key set", "Server answers"). */
export const ready = (a: Account) => readiness(a).tone === "green";

/** Where it reaches, in a few words: the program, else its server and model. */
function where(a: Account) {
  const way = wayOf(a);
  if (way === "server") return [a.kind_name, a.base_url, a.model].filter(Boolean).join(" · ");
  if (way === "key") return [a.api === "anthropic" ? "Claude API" : a.base_url, a.model].filter(Boolean).join(" · ");
  return [a.default ? null : a.kind_name, a.version].filter(Boolean).join(" · ");
}

export function AccountsStep({ onSaved }: { onSaved?: () => void }) {
  const q = useAccounts({ refetchOnMount: "always" });
  const programs = useAgentPrograms();
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const all = q.data?.accounts ?? [];
  const shown = all.filter((a) => !(a.default && !a.found));
  const missing = all.filter((a) => a.default && !a.found);
  const current = all.find((a) => a.new_work_default);
  const others = shown.filter((a) => a !== current && ready(a));

  const use = async (a: Account) => {
    setBusy(a.id);
    if (await runNewWorkAs(a)) onSaved?.();
    setBusy(null);
  };
  const again = () => { void q.refetch(); void programs.refetch(); };
  // Each new reading of the accounts (an account added or changed, also while its dialog is still open) reads the
  // settings file again for setup's side panel, which shows the file as it is now.
  const seen = useRef(0);
  const saved = useRef(onSaved);
  saved.current = onSaved;
  useEffect(() => {
    if (!q.dataUpdatedAt) return;
    if (seen.current && q.dataUpdatedAt !== seen.current) saved.current?.();
    seen.current = q.dataUpdatedAt;
  }, [q.dataUpdatedAt]);

  if (q.isError) return <div className="kit"><ErrorState name="accounts" body={(q.error as Error).message} onRetry={again} /></div>;
  if (q.isPending) return <div className="kit"><LoadingRows label="Asking each program for its sign-in" /></div>;

  return (
    <div id="su-accounts" className="kit grid gap-4">
      {current ? (
        <div id="su-accounts-now" data-ready={ready(current) ? "yes" : "no"} role="status"
          className="flex items-start gap-3 rounded-2xl border border-border bg-card px-4 py-3 text-sm">
          {ready(current) ? <CircleCheck className="mt-0.5 size-4 shrink-0 text-wb-s-green" /> : <CircleAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" />}
          <span className="min-w-0 flex-1">{ready(current)
            ? <>New work runs as <b>{current.label}</b>, and it is ready: {readiness(current).words.toLowerCase()}.</>
            : <>New work runs as <b>{current.label}</b>, which cannot run a turn yet ({readiness(current).words.toLowerCase()}).
              {" "}{others.length ? "Pick one that is ready below, sign it in, or add another." : "Sign it in, or add an account below."}</>}</span>
        </div>
      ) : null}

      {shown.length === 0 ? (
        <div className="rounded-2xl bg-card">
          <EmptyState title="No account yet" body="No agent program was found on this machine. Add an API key or a model server of your own, or install a program and check again."
            action={<Button variant="outline" className="h-10 rounded-full" onClick={() => setAdding(true)}><Plus className="size-4" /> Add account</Button>} />
        </div>
      ) : (
        <ul className="m-0 grid list-none gap-2 p-0" aria-label="Your accounts">
          {shown.map((a) => {
            const r = readiness(a);
            const way = wayOf(a);
            const Icon = WAY[way].icon;
            const needsSignIn = way === "signin" && a.found && a.signed_in !== "yes" && !a.sign_in_hidden && a.sign_in_command;
            return (
              <li key={a.id} data-account={a.id} data-new-work={a.new_work_default ? "yes" : "no"}
                className={cn("grid gap-3 rounded-2xl border border-border bg-card px-4 py-3", a.new_work_default && "border-primary")}>
                <div className="flex flex-wrap items-center gap-3">
                  <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"><Icon className="size-4" /></span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-semibold" title={a.label}>{a.label}</div>
                    <div className="truncate font-mono text-xs text-muted-foreground" title={where(a)}>{where(a) || WAY[way].words}</div>
                  </div>
                  <Pill tone={r.tone} icon={r.icon} title={r.why || undefined}>{r.words}</Pill>
                  {a.new_work_default
                    ? <span className="inline-flex items-center gap-1 text-xs font-semibold text-primary" data-slot="new-work"><Check className="size-3.5" />New work runs as it</span>
                    : <Button id={`su-use-${a.id}`} variant={ready(a) ? "default" : "outline"} className="h-9 rounded-full px-4"
                        disabled={busy !== null || !a.found} onClick={() => void use(a)}>{busy === a.id ? "Saving…" : "Use for new work"}</Button>}
                </div>
                {needsSignIn ? (
                  <div className="grid gap-1.5">
                    <p className="text-xs text-muted-foreground">Sign it in from a terminal on the machine Workroom runs on, then check again. Workroom never sees your password.</p>
                    <CopyText text={a.sign_in_command!} className="max-w-2xl" />
                  </div>
                ) : r.tone !== "green" && r.why ? <p className="text-xs text-muted-foreground">{r.why.charAt(0).toUpperCase() + r.why.slice(1)}</p> : null}
              </li>
            );
          })}
        </ul>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button id="su-account-add" variant="outline" className="h-10 rounded-full px-4" onClick={() => setAdding(true)}><Plus className="size-4" /> Add account</Button>
        <Button id="su-accounts-again" variant="ghost" className="h-10 rounded-full px-4" disabled={q.isFetching} onClick={again}>
          <RefreshCw className={cn("size-4", q.isFetching && "motion-safe:animate-spin")} /> {q.isFetching ? "Checking…" : "Check again"}</Button>
      </div>
      {missing.length > 0 && (
        <p id="su-accounts-missing" className="text-xs text-muted-foreground">Not on this machine: {missing.map((a) => a.kind_name).join(", ")}. Install one and check again: its own login shows here.</p>
      )}
      <p className="text-xs text-muted-foreground">A task can still choose any account that is offered for new tasks. You can add more, and change this, on Accounts at any time.</p>

      {adding && (
        <AccountDialog account={null} programs={programs.data?.agents ?? []} current={current}
          onClose={() => { setAdding(false); onSaved?.(); }} />
      )}
    </div>
  );
}
