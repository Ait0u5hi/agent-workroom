// The form that adds or changes an account, and the one that sets its key: Accounts uses both, and setup's account
// step uses the first. A sign-in is the person's own, in their own terminal: the form shows the command and never asks
// for a password. A key goes to /key and is never shown back.
import { useMemo, useState } from "react";
import { CircleAlert, KeyRound, LogIn, Server } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { Picker, type PickOption } from "@/components/workbench";
import { choiceLabel, settingWords, useSettingWords } from "@/lib/settingWords";
import { useAccounts, type Program } from "@/lib/queries";
import { kindsFor, modelNotListed, programOption, readiness, wayOf, type Account, type KindFacts, type Way } from "@/lib/accounts";
import { cn } from "@/lib/utils";
import { dateTime } from "@/lib/time";
import { CopyText } from "@/components/app/copy";
import { Field, FormDialog, NAME_FIRST, Refusal, Segmented, TextInput } from "@/components/app/form";
import { send } from "@/lib/api";

export const WAY: Record<Way, { words: string; icon: typeof LogIn; about: string }> = {
  signin: { words: "Sign-in", icon: LogIn, about: "A program you sign in to with your own plan, in your own terminal." },
  key: { words: "API key", icon: KeyRound, about: "A provider’s key, or a gateway of your own. The key is kept outside every sandbox." },
  server: { words: "Model server on this machine", icon: Server, about: "Your own server that speaks Anthropic’s Messages API, such as llama.cpp’s server." },
};
/** What a change to an account makes the page ask again. */
export const KEYS = [["accounts"], ["agent-programs"]];

// ------------------------------------------------------------------------------------------------- the form

type Form = {
  way: Way; id: string; label: string; kind: string; login_dir: string; program: string;
  keyMode: "provider" | "gateway"; base_url: string; key_header: string; model: string; context_tokens: string; key: string;
  /** An open ACP agent's own: the words after its program, its network list and its sign-in file. */
  args: string; egress: string; login_file: string;
};
const blank: Form = { way: "signin", id: "", label: "", kind: "claude", login_dir: "", program: "", keyMode: "provider", base_url: "", key_header: "", model: "", context_tokens: "", key: "", args: "", egress: "", login_file: "" };

function formOf(a: Account): Form {
  const way = wayOf(a);
  return {
    ...blank, way, id: a.id, label: a.label, kind: a.kind, login_dir: a.login_dir ?? "",
    keyMode: a.api ? "provider" : "gateway",
    base_url: a.api ? "" : (a.base_url ?? ""), key_header: a.api ? "" : (a.key_header ?? ""),
    model: a.model ?? "", context_tokens: a.context_tokens ? String(a.context_tokens) : "",
    // An ACP agent of a program Workroom does not know has its program written: the form starts with it, so an edit
    // of its other values is not refused for a program left out.
    program: a.kind === "acp" ? a.program ?? "" : "",
    args: a.args ?? "", egress: a.egress ?? "", login_file: a.kind === "acp" ? a.sign_in_file ?? "" : "",
  };
}

/** The settings an account's form says, every key named (empty when it does not apply), as POST /api/accounts takes them. */
function bodyOf(f: Form, kinds: KindFacts[]): Record<string, string | number> {
  const kind = f.way === "key" ? kindsFor(kinds, "key")[0]?.kind ?? f.kind : f.kind;
  const folder = f.way === "signin" && !!kinds.find((k) => k.kind === kind)?.movable_login;
  // A program Workroom does not know (any ACP agent) is started with the words, network and sign-in its account names.
  const open = f.way === "signin" && !kinds.find((k) => k.kind === kind)?.program;
  return {
    kind, label: f.label.trim(),
    login_dir: folder ? f.login_dir.trim() : "",
    program: f.way === "signin" ? f.program.trim() : "",
    api: f.way === "key" && f.keyMode === "provider" ? "anthropic" : "",
    base_url: f.way === "server" || (f.way === "key" && f.keyMode === "gateway") ? f.base_url.trim() : "",
    key_header: f.way === "key" && f.keyMode === "gateway" ? f.key_header.trim() : "",
    model: f.way === "signin" ? "" : f.model.trim(),
    context_tokens: f.way === "server" && f.context_tokens.trim() ? Number(f.context_tokens.trim()) : "",
    args: open ? f.args.trim() : "",
    egress: open ? f.egress.trim() : "",
    login_file: open ? f.login_file.trim() : "",
  };
}

/** What is missing before the server is asked, in words; the server still checks the rest and says what it refuses. */
function missingIn(f: Form, kinds: KindFacts[]): Partial<Record<keyof Form, string>> {
  const out: Partial<Record<keyof Form, string>> = {};
  if (!f.label.trim() && !f.id.trim()) out.label = NAME_FIRST;
  const k = kinds.find((x) => x.kind === f.kind);
  if (f.way === "signin" && k && !k.program && !f.program.trim()) out.program = `Say which program: ${k.name} has no usual name.`;
  if (f.way === "server" || (f.way === "key" && f.keyMode === "gateway")) {
    if (!f.base_url.trim()) out.base_url = "Give the server’s address, such as http://127.0.0.1:8010.";
  }
  if (f.way === "server" && !f.model.trim()) out.model = "Give the model’s name as the server knows it.";
  if (f.way === "key" && f.keyMode === "gateway" && !f.key_header.trim()) out.key_header = "Say which header takes the key, such as authorization.";
  if (f.way === "server" && f.context_tokens.trim() && !/^\d+$/.test(f.context_tokens.trim())) out.context_tokens = "A whole number, such as 131072.";
  return out;
}

// An ACP agent of any other program, in the server's words for it, as Settings offers it.
const acpKind = (): PickOption => {
  const [label, help] = choiceLabel(settingWords("agent.kind"), "acp");
  return { value: "acp", label, description: help || undefined };
};
// The programs an account with a sign-in can be of; one with no usual program (any ACP agent) is named as Settings names it.
const signinKinds = (kinds: KindFacts[], programs: Program[]): PickOption[] => kindsFor(kinds, "signin").map((k) => {
  if (!k.program) return acpKind();
  const p = programs.find((x) => x.kind === k.kind);
  return programOption(k.kind, p?.name ?? k.name, p);
});

export function AccountDialog({ account, programs, current, onClose }: { account: Account | null; programs: Program[]; current?: Account; onClose: () => void }) {
  useSettingWords();
  // What Workroom knows of each kind: which take a sign-in, a login folder of their own, a key or a model server.
  const kinds: KindFacts[] = useAccounts({ staleTime: 10_000 }).data?.kinds ?? [];
  const editing = account !== null;
  const start = useMemo(() => (account ? formOf(account) : blank), [account]);
  const [f, setF] = useState<Form>(start);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const [done, setDone] = useState<{ id: string; command: string | null; said: string; keyNote: string | null; offered: boolean; modelNote: string | null } | null>(null);
  // A new account is offered for new tasks unless the person says not: what most tools do once a login is added.
  const [offer, setOffer] = useState(true);
  // New work runs as it when what it runs as now cannot run a turn: no account yet, or one that is not ready, as setup
  // and the account's row say it (not signed in, no sign-in for agents, no key, a server that does not answer). A person
  // whose account is ready keeps it unless they say otherwise.
  const currentReadiness = current ? readiness(current) : null;
  const currentReady = currentReadiness?.tone === "green";
  const [useIt, setUseIt] = useState(!currentReady);
  const set = <K extends keyof Form>(k: K, v: Form[K]) => setF((s) => ({ ...s, [k]: v }));
  const missing = tried ? missingIn(f, kinds) : {};
  // What Workroom knows of the program the form names now.
  const kind = kinds.find((k) => k.kind === f.kind);

  const save = async () => {
    setTried(true); setRefused(null);
    if (Object.keys(missingIn(f, kinds)).length) return;
    setBusy(true);
    const body = bodyOf(f, kinds);
    type Check = { model: string; listed: boolean; offers: string[] } | null;
    let r: { said?: string; account?: { id: string; sign_in_command: string | null }; model_check?: Check } | null, error: string | null;
    if (editing) {
      const before = bodyOf(start, kinds);
      const changed = Object.fromEntries(Object.entries(body).filter(([k, v]) => v !== before[k]));
      if (!Object.keys(changed).length) { setBusy(false); onClose(); return; }
      ({ r, error } = await send(`/api/accounts/${encodeURIComponent(account.id)}`, changed, KEYS));
    } else {
      const fresh = Object.fromEntries(Object.entries(body).filter(([, v]) => v !== ""));
      if (f.id.trim()) fresh.id = f.id.trim();
      ({ r, error } = await send("/api/accounts", { ...fresh, offer, default: offer && useIt }, KEYS, null));
    }
    if (!r) { setBusy(false); setRefused(error); return; }
    let keyNote: string | null = null;
    const id = r.account?.id ?? account?.id ?? "";
    if (!editing && f.way === "key" && f.key.trim()) {
      const k = await send<{ said?: string }>(`/api/accounts/${encodeURIComponent(id)}/key`, { key: f.key.trim() }, KEYS, null);
      keyNote = k.r ? "Its key is kept outside every sandbox." : `The account is saved, but its key was not kept: ${k.error}`;
    }
    setBusy(false);
    // The server was asked for its models: a model it does not list is said, and the account is kept as typed.
    const check = r.model_check;
    const modelNote = check && !check.listed ? modelNotListed(check.model, check.offers) : null;
    if (editing && !modelNote) { onClose(); return; }
    setDone({ id, command: r.account?.sign_in_command ?? null, said: r.said ?? "", keyNote, offered: offer, modelNote });
  };

  if (done) {
    return (
      <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} title={editing ? "Account saved" : "Account added"} submit="Done" cancel={null} onSubmit={onClose}
        description={editing ? <>Saved. Its tasks ask for the model it names from their next turn.</> : <>Saved as <span className="font-mono">{done.id}</span>. {done.offered
          ? <>New task offers it now; “Before you start” asks you again before an agent starts.</>
          : <>New task does not offer it until you switch on “Offered for new tasks” in its row.</>}</>}>
        {done.modelNote && (
          <p id="account-model-note" role="alert" className="flex gap-2 rounded-lg bg-wb-s-amber/10 px-3 py-2 text-sm text-foreground">
            <CircleAlert className="mt-0.5 size-4 shrink-0 text-wb-s-amber" aria-hidden />{done.modelNote} Edit the account to change it.
          </p>
        )}
        {done.command && (
          <div className="grid gap-2">
            <p className="text-sm font-semibold">Now sign it in</p>
            <p className="text-sm text-muted-foreground">Run this in a terminal on the machine Workroom runs on. The program asks for your sign-in itself; Workroom never sees it.</p>
            <CopyText text={done.command} />
          </div>
        )}
        {done.keyNote && <p className="text-sm text-muted-foreground">{done.keyNote}</p>}
        {!done.command && f.way === "key" && !f.key.trim() && <p className="text-sm text-muted-foreground">It has no key yet: choose Set key in its row’s menu.</p>}
      </FormDialog>
    );
  }

  const field = (k: keyof Form, props: { label: string; hint?: React.ReactNode; optional?: boolean; placeholder?: string; mono?: boolean; type?: string; inputMode?: "numeric"; autoComplete?: string }) => (
    <Field label={props.label} hint={props.hint} optional={props.optional} error={missing[k]}>
      {(p) => <TextInput {...p} name={k} type={props.type ?? "text"} inputMode={props.inputMode} mono={props.mono} placeholder={props.placeholder}
        autoComplete={props.autoComplete ?? "off"} spellCheck={false} value={String(f[k])} onChange={(e) => set(k, e.target.value as never)} />}
    </Field>
  );

  return (
    <FormDialog id="account-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()} wide
      title={editing ? `Edit ${account.label}` : "Add account"} submit={editing ? "Save" : "Add account"}
      description={editing ? "A value you leave as it is stays as it is." : "An account is a login you already have, a key, or a server of your own. Choose what it is first."}>
      {!editing ? (
        <div role="radiogroup" aria-label="What it is" className="grid gap-2 sm:grid-cols-3">
          {(Object.keys(WAY) as Way[]).map((w) => {
            const I = WAY[w].icon;
            return (
              <button key={w} type="button" role="radio" aria-checked={f.way === w} data-slot="choice" data-way={w}
                onClick={() => setF((s) => ({ ...s, way: w, kind: kindsFor(kinds, w).some((k) => k.kind === s.kind) ? s.kind : kindsFor(kinds, w)[0]?.kind ?? s.kind }))}
                className={cn("wb-press flex items-start gap-3 rounded-xl border p-3 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:flex-col sm:gap-1.5",
                  f.way === w ? "border-primary bg-primary/5" : "bg-transparent hover:bg-muted")}>
                <I className={cn("mt-0.5 size-4 shrink-0 sm:mt-0", f.way === w ? "text-primary" : "text-muted-foreground")} />
                <span className="grid gap-1">
                  <span className="text-sm font-semibold">{WAY[w].words}</span>
                  <span className="text-xs text-muted-foreground">{WAY[w].about}</span>
                </span>
              </button>
            );
          })}
        </div>
      ) : (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">{(() => { const I = WAY[f.way].icon; return <I className="size-4" />; })()}{WAY[f.way].words} · <span className="font-mono">{account.id}</span></p>
      )}

      <div className="grid gap-4 sm:grid-cols-2">
        {field("label", { label: "Name", hint: "What you call it, shown where a task chooses its agent.", placeholder: f.way === "server" ? "Qwen on this machine" : f.way === "key" ? "Claude API" : "Work plan" })}
        {!editing && field("id", { label: "Id", optional: true, mono: true, hint: "Lower-case letters, digits and dashes. Left empty, it is made from the name.", placeholder: "work" })}
      </div>

      {f.way === "signin" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Picker name="account-kind" label="Program" options={signinKinds(kinds, programs)} value={f.kind} onChange={(v) => set("kind", v)} className="h-10 max-w-none" />
          </div>
          {kind?.movable_login && field("login_dir", {
            label: "Login folder", optional: true, mono: true, placeholder: kind.login_dir ? `${kind.login_dir}-work` : "",
            hint: "A folder of its own for this login, in your home folder. Left empty, it is the program’s usual login.",
          })}
          {kind && kind.program && !kind.movable_login && <p className="text-xs text-muted-foreground">{kind.name} keeps one login on this machine, so it has no login folder.</p>}
          {field("program", { label: "Program path", optional: !!kind?.program, mono: true, placeholder: kind && !kind.program ? "/usr/local/bin/my-agent" : "", hint: "Only when it is not the program’s usual one on PATH." })}
          {kind && !kind.program && (
            <>
              {field("args", { label: "Start words", optional: true, mono: true, placeholder: "acp --model fast", hint: "The words after the program that start it speaking ACP. Left empty, none." })}
              <div className="grid gap-4 sm:grid-cols-2">
                {field("egress", { label: "Network", optional: true, mono: true, placeholder: "api.example.com:443", hint: "The places it may reach, as host:port, with commas between. Left empty, it has no network." })}
                {field("login_file", { label: "Sign-in file", optional: true, mono: true, placeholder: "~/.my-agent/token.json", hint: "The one file it keeps its sign-in in, shown to it read-only. Left empty, none." })}
              </div>
            </>
          )}
          <p className="rounded-lg bg-muted px-3 py-2 text-xs text-muted-foreground">You sign it in yourself, in a terminal: once it is added, the page shows the command. No password is asked for here or kept.</p>
        </>
      )}

      {f.way === "key" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Where the key is sent</span>
            <Segmented name="key-mode" label="Where the key is sent" value={f.keyMode} onChange={(v) => set("keyMode", v)}
              options={[{ value: "provider", label: "The Claude API" }, { value: "gateway", label: "A gateway of my own" }]} />
          </div>
          {f.keyMode === "gateway" && (
            <div className="grid gap-4 sm:grid-cols-2">
              {field("base_url", { label: "Address", mono: true, placeholder: "https://llm.example.org:8443", hint: "HTTPS, a host and a port, no path." })}
              {field("key_header", { label: "Header that takes the key", mono: true, placeholder: "authorization", hint: "authorization sends it as Bearer KEY." })}
            </div>
          )}
          {field("model", { label: "Model", optional: true, mono: true, hint: "Left empty, Claude Code asks for its own models." })}
          {!editing && field("key", { label: "Key", optional: true, type: "password", mono: true, autoComplete: "new-password",
            hint: "Kept in Workroom’s data folder, outside every sandbox, and never shown again. You can set it later too." })}
        </>
      )}

      {f.way === "server" && (
        <>
          <div className="grid gap-1.5">
            <span className="text-sm font-semibold">Program</span>
            <Segmented name="server-kind" label="Program" value={f.kind} onChange={(v) => set("kind", v)}
              options={kindsFor(kinds, "server").map((k) => ({ value: k.kind, label: k.name }))} />
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            {field("base_url", { label: "Server address", mono: true, placeholder: "http://127.0.0.1:8010", hint: "http:// or https://, a host and a port, no path." })}
            {field("model", { label: "Model", mono: true, placeholder: "qwen3-coder", hint: "Its name as the server knows it." })}
          </div>
          {field("context_tokens", { label: "Context size in tokens", optional: true, mono: true, inputMode: "numeric", placeholder: "131072",
            hint: "What the server was started with (llama.cpp: --ctx-size). From 1024 to 10000000." })}
        </>
      )}
      {!editing && (
        <label htmlFor="account-offer" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-offer" className="mt-0.5" checked={offer} onCheckedChange={(v: boolean) => setOffer(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Offer it for new tasks</span>
            <span className="text-xs text-muted-foreground">New task lists it as an agent to run as. “Before you start” asks you again before an agent starts.</span></span>
        </label>
      )}
      {!editing && offer && (
        <label htmlFor="account-default" className="flex items-start gap-3 rounded-lg border px-3 py-2.5 text-sm">
          <Switch id="account-default" className="mt-0.5" checked={useIt} onCheckedChange={(v: boolean) => setUseIt(v)} />
          <span className="grid gap-0.5"><span className="font-medium">Use it for new work</span>
            <span className="text-xs text-muted-foreground">{`A task, quick chat or item that names no agent runs as it${current ? `, in place of ${current.label}${currentReady ? "" : `, which cannot run a turn yet (${currentReadiness?.words.toLowerCase()})`}` : ""}. You can change it on this page.`}</span></span>
        </label>
      )}
      <Refusal text={refused} />
    </FormDialog>
  );
}

export function KeyDialog({ account, onClose }: { account: Account; onClose: () => void }) {
  const [key, setKey] = useState("");
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const k = account.key;
  const save = async () => {
    setTried(true); setRefused(null);
    if (!key.trim()) return;
    setBusy(true);
    const { r, error } = await send(`/api/accounts/${encodeURIComponent(account.id)}/key`, { key: key.trim() }, KEYS);
    setBusy(false);
    if (r) { setKey(""); onClose(); } else setRefused(error);
  };
  return (
    <FormDialog id="key-form" open onOpenChange={(o) => !o && onClose()} busy={busy} onSubmit={() => void save()}
      title={`${k?.set ? "Replace" : "Set"} the key of ${account.label}`} submit="Keep key"
      description={<>It is sent only to <span className="font-mono">{k?.host ? `${k.host}:${k.port}` : account.base_url}</span>, by Workroom, outside the sandbox. The agent never holds it, and no page shows it again.</>}>
      {k?.set && (
        <p className="text-sm text-muted-foreground">Now: a key{k.last4 ? <> ending in <span className="font-mono">{k.last4}</span></> : null}{k.set_at ? `, set ${dateTime(k.set_at)}` : ""}{k.usable ? "." : `, not usable: ${k.why}`}</p>
      )}
      <Field label="Key" error={tried && !key.trim() ? "Paste the key." : null} hint="One word of 8 to 512 characters. Give the account a key with a spending limit, made for this use.">
        {(p) => <TextInput {...p} name="key" type="password" mono autoComplete="new-password" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} />}
      </Field>
      <Refusal text={refused} />
    </FormDialog>
  );
}
