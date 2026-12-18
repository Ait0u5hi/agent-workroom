// A list of short words edited in place: each as a chip with × to take it off, and a box with Add to put one on. The
// network allow-list and the other list settings are drawn with it, in Settings and in setup alike, so a place is
// written the same way wherever it is added.
import { useState } from "react";

/** A network place as the lists keep one: `host:port`, the port 443 where none is given. */
export const withPort = (x: string) => (/:\d+$/.test(x) ? x : `${x}:443`);

export function ListControl({ items, save, label, hint, empty, fid, normalize, inputId, addId }: {
  items: string[];
  /** Called with the whole list after a change: an item added at the end, or one taken off. */
  save: (items: string[]) => void;
  label: string;
  hint: string;
  /** What is shown when the list is empty. */
  empty: string;
  /** Each part's `data-fid`, for a page that names its controls so. */
  fid?: (part: string) => string;
  /** What an item becomes as it is added (withPort for network places). */
  normalize?: (x: string) => string;
  inputId?: string;
  addId?: string;
}) {
  const [text, setText] = useState("");
  const add = () => {
    const typed = text.trim();
    if (!typed) return;
    const x = normalize ? normalize(typed) : typed;
    setText("");
    if (!items.includes(x)) save([...items, x]);
  };
  return (
    <div className="setting-list">
      <div className="chips">{items.length ? items.map((x, i) => (
        <span className="chip host" data-item={x} key={x}>{x}
          <button className="x" type="button" title={`Take ${x} off`} aria-label={`Take ${x} off`} data-fid={fid?.(`x${i}`)} onClick={() => save(items.filter((_, j) => j !== i))}>×</button></span>
      )) : <span className="dim small">{empty}</span>}</div>
      <div className="row">
        <input id={inputId} type="text" className="mono" placeholder={hint} aria-label={`Add to ${label}`} data-fid={fid?.("add")} autoComplete="off" spellCheck={false}
          value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") add(); }} />
        <button id={addId} type="button" data-fid={fid?.("addbtn")} onClick={add}>Add</button>
      </div>
    </div>
  );
}

/** Places agents often need, offered beside the network list so a person adds one without knowing its host names.
 *  Each adds its sites at port 443; the list stays the person's to read and change. */
export const NETWORK_PRESETS: { name: string; hosts: string[] }[] = [
  { name: "npm packages", hosts: ["registry.npmjs.org"] },
  { name: "Python packages", hosts: ["pypi.org", "files.pythonhosted.org"] },
  { name: "Rust crates", hosts: ["index.crates.io", "static.crates.io"] },
  { name: "GitHub", hosts: ["github.com", "api.github.com", "codeload.github.com", "objects.githubusercontent.com"] },
  { name: "Wikipedia", hosts: ["en.wikipedia.org"] },
];

/** The presets as buttons: one adds its sites that the list does not have yet. */
export function NetworkPresets({ items, save, fid }: { items: string[]; save: (items: string[]) => void; fid?: (part: string) => string }) {
  return (
    <div className="row small presets" aria-label="Common places to add">
      <span className="dim">Add a common one:</span>
      {NETWORK_PRESETS.map((p) => {
        const hosts = p.hosts.map(withPort);
        const has = hosts.every((h) => items.includes(h));
        return <button key={p.name} type="button" className="quiet" data-preset={p.name} data-fid={fid?.(`preset:${p.name}`)} disabled={has} title={hosts.join(", ")}
          onClick={() => save([...items, ...hosts.filter((h) => !items.includes(h))])}>{has ? `${p.name} ✓` : p.name}</button>;
      })}
    </div>
  );
}
