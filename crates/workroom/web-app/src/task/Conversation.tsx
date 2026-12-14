// The conversation as the person reads it: the blocks buildConversation makes, drawn with the page's own classes.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { act, api } from "../lib/api";
import { agentName, ago, hm } from "../lib/words";
import { sumSteps, type Block, type Item, type Step } from "./conversation";
import { go } from "../lib/route";
import { Markdown } from "../lib/Markdown";

function StepRow({ s }: { s: Step }) {
  const [open, setOpen] = useState(s.open);
  useEffect(() => { if (s.open) setOpen(true); }, [s.open]);
  return (
    <div className={`step${s.out ? " has-out" : ""}`} data-cat={s.cat} data-kind={s.think ? "think" : "tool"} data-state={s.state || undefined}>
      <button type="button" className="step-line" aria-expanded={open && !!s.out} title={s.title || undefined} onClick={() => { if (s.out) setOpen(!open); }}>
        <span className="step-dot" aria-hidden="true" /><span className="step-text">{s.done}</span><span className={`step-tag ${s.state}`}>{s.tag}</span>
      </button>
      {s.detail ? <div className="step-cmd mono">{s.detail}</div> : null}
      <pre className="step-out" hidden={!open || !s.out}>{s.out}</pre>
    </div>
  );
}

function Steps({ steps }: { steps: Step[] }) {
  const { sum, waiting, refused, failed } = sumSteps(steps);
  return (
    <details className="steps" data-kind="steps">
      <summary><span className="steps-sum">{sum}</span><span className="steps-state">
        {waiting ? <span className="pill warn">waiting for you</span> : null}
        {refused ? <span className="bad">{`${refused} refused`}</span> : null}
        {failed ? <span className="bad">{`${failed} failed`}</span> : null}
      </span></summary>
      <div className="steps-list">{steps.map((s) => <StepRow key={s.key} s={s} />)}</div>
    </details>
  );
}

// One decision: its area, the choice over the other options and the reason, marked when it may not be undone easily.
// A person can reverse it: what they choose instead, and why, kept as their own decision in the record.
export function DecisionRow({ d, cls, task }: { d: any; cls: string; task?: any }) {
  const [form, setForm] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const oneWay = d.reversible !== true && d.reversible !== 1;
  const others: string[] = (d.options ?? []).filter((o: string) => o !== d.choice);
  return (
    <div className={cls} data-kind="decision" data-decision={d.id ? String(d.id) : undefined}>
      <span className="pill info dec-area">{d.area ?? ""}</span>{" "}
      <span className={`dec-choice${d.reversed_choice ? " dec-was" : ""}`}>{d.choice ?? ""}</span>
      {others.length ? <span className="dim dec-over">{` over ${others.join(", ")}`}</span> : null}
      {d.reason ? <span className="dim">{` · ${d.reason}`}</span> : null}
      {oneWay ? <span className="pill warn dec-oneway" title="The agent says this may not be undone easily, or did not say.">one-way</span> : null}
      {d.reversed_choice ? <span className="dec-reversed"><span className="pill ok">reversed</span>{` now ${d.reversed_choice}`}<span className="dim">{` · ${d.reversed_reason ?? ""}`}</span></span> : null}
      {task ? <button className="link dec-task" type="button" onClick={() => go(`task-${task.id}`)}>{task.title ?? "the task"}</button> : null}
      {task?.ts ? <span className="dim small">{` ${ago(task.ts)}`}</span> : null}
      {done !== null ? <span className="dec-reversed"><span className="pill ok">reversed</span>{` now ${done}`}</span>
        : form ? <ReverseForm d={d} others={others} onCancel={() => setForm(false)} onDone={setDone} />
        : d.id && !d.reversed_choice ? <button className="link dec-reverse" type="button" onClick={() => setForm(true)}>Reverse</button> : null}
    </div>
  );
}
function ReverseForm({ d, others, onCancel, onDone }: { d: any; others: string[]; onCancel: () => void; onDone: (choice: string) => void }) {
  const [pick, setPick] = useState(others[0] ?? "");
  const [own, setOwn] = useState("");
  const [why, setWhy] = useState("");
  const first = useRef<HTMLSelectElement & HTMLInputElement>(null);
  const ownRef = useRef<HTMLInputElement>(null);
  useEffect(() => { (others.length ? first.current : ownRef.current)?.focus(); }, [others.length]);
  const custom = !others.length || pick === "";
  return (
    <form className="dec-form" onSubmit={async (e) => {
      e.preventDefault();
      const choice = custom ? own : pick;
      const r = await act(() => api("POST", `/api/decisions/${d.id}/reverse`, { choice, reason: why }), "Reversed. It is in the record.");
      if (r) onDone(choice);
    }}>
      <select ref={first} className="dec-pick" aria-label="What you choose instead" hidden={!others.length} value={pick} onChange={(e) => setPick(e.target.value)}>
        {others.map((o) => <option key={o} value={o}>{o}</option>)}<option value="">Something else…</option>
      </select>
      <input ref={ownRef} className="dec-own" placeholder="What you choose instead" hidden={!custom} value={own} onChange={(e) => setOwn(e.target.value)} />
      <input className="dec-why" placeholder="Why, in a sentence" value={why} onChange={(e) => setWhy(e.target.value)} />
      <button className="primary dec-save" type="submit">Reverse</button>
      <button className="dec-cancel" type="button" onClick={onCancel}>Cancel</button>
      <p className="dim small">Kept in the record as your decision in this area. It counts toward how much agents decide alone here; tell the agent in its task if its work should change.</p>
    </form>
  );
}

function Chip({ ic, name, title }: { ic: string; name: string; title: string }) {
  return <span className="cm-chip" title={title}><span className="ic">{ic}</span><span className="nm">{name}</span></span>;
}

function ItemView({ item }: { item: Item }) {
  switch (item.t) {
    case "steps": return <Steps steps={item.steps} />;
    case "you": {
      const sent = [
        ...item.attachments.map((a: any) => <Chip key={`a-${a.name}`} ic={/^image\//.test(a.type) ? "img" : (String(a.name).split(".").pop() ?? "").slice(0, 3)} name={a.name} title={`${a.name} · ${Math.max(1, Math.round((a.size ?? 0) / 1024))} KB`} />),
        ...item.mentions.map((m) => <Chip key={`m-${m}`} ic="@" name={m} title="Pointed at in the work copy" />)];
      return <div data-kind="prompt">
        {sent.length ? <div className="sent-with">{sent}</div> : null}
        <div className="say">{item.text}</div>
        {item.steered ? <div className="dim small steered">Sent while it worked: it went in after a step</div> : null}
      </div>;
    }
    // The agent's words are Markdown; an answer the person picked stays as they gave it.
    case "say": return item.kind === "say"
      ? <div className="say md-say" data-kind={item.kind}><Markdown text={item.text} /></div>
      : <div className="say" data-kind={item.kind}>{item.text}</div>;
    case "asked": return <div className="say asked md-say" data-kind="ask"><span className="asked-label">Asks you</span><Markdown text={item.question} /></div>;
    case "event": return <div className="event" data-kind={item.kind}>{item.text}</div>;
    case "decision": return <DecisionRow d={item.d} cls="event decision" />;
    case "reversed": return <div className="event decision" data-kind="decision_reversed"><span className="pill info dec-area">{item.d.area ?? ""}</span>
      {` You reversed "${item.d.was ?? ""}": now ${item.d.choice ?? ""}`}<span className="dim">{` · ${item.d.reason ?? ""}`}</span></div>;
  }
}

export function BlockView({ b }: { b: Block }) {
  switch (b.t) {
    case "msg": {
      const name = b.who === "you" ? "You" : agentName(b.role);
      return <div className={`msg ${b.who}`}><div className="avatar">{name[0]}</div>
        <div><div className="who">{name}<span>{` · ${hm(b.ts)}`}</span></div>
          <div className="body">{b.items.map((it) => <ItemView key={it.key} item={it} />)}</div></div></div>;
    }
    case "setup":
      return <details className={`setup${b.bad ? " bad" : ""}`} open={b.bad || undefined}>
        <summary><span className="setup-sum">{b.sum}</span><span className="dim">{` · ${hm(b.ts)}`}</span></summary>
        <div className="setup-list">{b.rows.map((r) => <div key={r.key} data-kind="note"><div className={`step ${r.error ? "bad" : ""}`}>{r.text}</div>
          {r.lines.length ? <div className="sub">{r.lines.map((x, i) => <div key={i}>{x}</div>)}</div> : null}</div>)}</div>
      </details>;
    case "event": return <div className={`event${b.cls ? ` ${b.cls}` : ""}`} data-kind={b.kind}>{b.text}</div>;
    case "turnEnd": return <div className={`turn-end ${b.bad ? "bad" : ""}`} data-kind="result">{b.text}</div>;
    case "check":
      return <details className={`event check ${b.passed ? "ok" : "bad"}`} data-kind="check" open={(!b.passed && !!b.output) || undefined}>
        <summary>{b.words}</summary><div className="mono small dim">{b.command}</div>
        {b.output ? <pre className="step-out">{b.output}</pre> : null}
      </details>;
  }
}
