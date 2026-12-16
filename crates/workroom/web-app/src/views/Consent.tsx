// "Before you start", as a person reads it: a picture of the sandbox and its one way out, what agents can and can't do
// side by side, their rules, what is good to know, and the paths and per-project settings it rests on folded under
// "Read the details". The dialog shows it; the setup steps show the same text as one of their steps.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect } from "react";
import { Icon } from "../lib/icons";
import { acceptConsent, loadConsent, showConsent, useConsent } from "../lib/consent";
import { hide } from "../lib/overlay";
import { toast } from "../shell/toast";

// This machine, the sandbox in it with the agent and its copy, and the one way out to the network, a proxy that lets
// through only the places on the list. Drawn from the text's own details.
function WallPicture({ t }: { t: any }) {
  const items = (label: string): string[] => t.details.find((d: any) => d.label === label)?.items ?? [];
  const net = t.details.find((d: any) => d.label === "Network");
  const places: string[] = net?.code ? net.items : [];
  const extra = [...items("Tool folders, read-only"), ...items("Other folders, read-only")].length;
  return (
    <div className="cs-picture" role="img" aria-label={places.length ? `Agents work in a sandbox on a copy of your project, on this machine. Their only way out is a proxy to ${places.join(", ")}.` : "Agents work in a sandbox on a copy of your project, on this machine, with no network at all."}>
      <div className="cs-machine"><div className="cs-label">Your machine</div>
        <div className="cs-unseen"><Icon name="no" />Your home folder, keys and other projects: not seen</div>
        <div className="cs-box"><div className="cs-label"><Icon name="shield" />Sandbox</div>
          <div className="cs-agent"><b>The agent</b><span>a copy of the project</span>{extra ? <span>folders you added, read-only</span> : null}</div></div></div>
      <div className={`cs-door ${places.length ? "" : "shut"}`}><span className="cs-arrow"></span><span>{places.length ? "one door: a proxy" : "no door"}</span></div>
      <div className="cs-out"><div className="cs-label">The network</div>
        {places.length ? <ul className="cs-list ok">{places.map((x) => <li key={x}><span className="cs-mark"><Icon name="yes" /></span><span className="mono">{x.replace(/:443$/, "")}</span></li>)}</ul> : null}
        <ul className="cs-list no"><li><span className="cs-mark"><Icon name="no" /></span><span>{places.length ? "everything else" : "everywhere, the model's service too"}</span></li></ul></div>
    </div>
  );
}
const List = ({ items, mark, cls }: { items: string[]; mark: string; cls: string }) => (
  <ul className={`cs-list ${cls}`}>{items.map((x, i) => <li key={i}><span className="cs-mark"><Icon name={mark} /></span><span>{x}</span></li>)}</ul>
);
const TONE: Record<string, string> = { ok: "ok", no: "bad", ask: "info" };
export function ConsentBody({ t }: { t: any }) {
  return (
    <>
      <WallPicture t={t} />
      <div className="cs-card cs-two">
        <div><div className="cs-head ok">Agents can</div><List items={t.can} mark="yes" cls="ok" /></div>
        <div><div className="cs-head no">Agents can't</div><List items={t.cannot} mark="no" cls="no" /></div>
      </div>
      <div className="cs-card"><div className="cs-head">Your rules</div>
        <div className="cs-rules">{t.rules.map((r: any) => <div className="cs-rule" key={r.label}><span>{r.label}</span><span className={`pill ${TONE[r.tone] ?? ""}`}>{r.value}</span></div>)}</div>
        {t.rules_note.map((n: string, i: number) => <p className="dim small cs-note" key={i}>{n}</p>)}</div>
      {t.projects ? <div className="cs-card"><div className="cs-head">Projects with their own settings</div><p className="cs-note">{t.projects}</p></div> : null}
      <div className="cs-card"><div className="cs-head">Good to know</div><List items={t.good_to_know} mark="info" cls="info" /></div>
      <details className="cs-details"><summary>Read the details</summary>
        <dl>{t.details.map((d: any) => [<dt key={`t${d.label}`}>{d.label}</dt>, <dd key={`d${d.label}`}>{d.items.map((x: string, i: number) => <div key={i} className={d.code ? "mono" : ""}>{x}</div>)}</dd>])}</dl></details>
    </>
  );
}

export function ConsentDialog() {
  const c = useConsent();
  if (!c) return null;
  return (
    <div className="panel consent" role="dialog" aria-modal="true" aria-labelledby="consent-title">
      <h2 className="text-balance" id="consent-title">Before you start</h2>
      <p id="consent-intro" className="dim">{c.text.intro}</p>
      <div id="consent-changed" className="banner info" hidden={!c.changed?.length}>{c.changed?.length ? `You accepted this before. Since then, this changed: ${c.changed.join(", ")}.` : ""}</div>
      <div id="consent-body"><ConsentBody t={c.text} /></div>
      <div className="row spaced">
        <button id="consent-accept" className="primary" type="button" onClick={() => void acceptConsent()}>I understand, continue</button>
        <button id="consent-later" type="button" onClick={() => hide("consent")}>Not now</button>
      </div>
      <p className="dim small">Accepting is written to the record. You can take it back at any time with <code>workroom consent withdraw</code>.</p>
    </div>
  );
}

// Put off, the page says that no agent starts until it is read.
export function ConsentBanner({ el }: { el: HTMLElement }) {
  const c = useConsent();
  const accepted = c ? !!c.accepted : true;
  useEffect(() => { el.hidden = accepted; }, [el, accepted]);
  return <>No agent starts until you read "Before you start". <button id="consent-open" type="button" onClick={() => loadConsent().then(showConsent).catch((e) => toast(e.message, true))}>Read it</button></>;
}
