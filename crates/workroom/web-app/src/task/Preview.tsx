// A changed file shown as what it is, beside its diff in Review & finish: Markdown drawn (with the same rules as what an
// agent writes: no HTML, no fetched pictures, only web links), a CSV or TSV file as a table, a picture as it was and as
// it is. Read from the commits the diff compares (GET /api/tasks/:id/file), never from the files on disk.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { Markdown } from "../lib/Markdown";

export type PreviewKind = "markdown" | "table" | "image";
/** The preview a file gets, by its name; null for one shown as its diff only. */
export function previewOf(path: string): PreviewKind | null {
  const p = path.toLowerCase();
  if (/\.(md|markdown)$/.test(p)) return "markdown";
  if (/\.(csv|tsv)$/.test(p)) return "table";
  if (/\.(png|jpe?g|gif|webp)$/.test(p)) return "image";
  return null;
}

/** The rows of a CSV (or, with a tab, TSV) text: quoted fields may hold the separator, quotes ("") and line ends. */
export function parseTable(text: string, sep = ","): string[][] {
  const rows: string[][] = [];
  let row: string[] = [], cell = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; } else if (c === '"') quoted = false; else cell += c;
    } else if (c === '"' && cell === "") quoted = true;
    else if (c === sep) { row.push(cell); cell = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(cell); rows.push(row); row = []; cell = "";
    } else cell += c;
  }
  if (cell !== "" || row.length) { row.push(cell); rows.push(row); }
  return rows;
}

const ROWS = 500;

function useSide(id: number, path: string, side: "old" | "new", head: string) {
  return useQuery({ queryKey: ["task-file", id, path, side, head], queryFn: () => api("GET", `/api/tasks/${id}/file?path=${encodeURIComponent(path)}&side=${side}`) });
}

function Table({ text, before, sep }: { text: string; before: string | null; sep: string }) {
  const rows = parseTable(text, sep);
  // A row the file had before is plain; a row it did not have is marked as added.
  const had = before === null ? null : new Set(parseTable(before, sep).map((r) => r.join("\u0000")));
  const [head, ...body] = rows;
  if (!head) return <div className="dim small">The file is empty.</div>;
  return (
    <div className="preview-table">
      <table>
        <thead><tr>{head.map((h, i) => <th key={i}>{h}</th>)}</tr></thead>
        <tbody>{body.slice(0, ROWS).map((r, i) => <tr key={i} className={had && !had.has(r.join("\u0000")) ? "add" : undefined}>{r.map((c, j) => <td key={j}>{c}</td>)}</tr>)}</tbody>
      </table>
      {body.length > ROWS ? <div className="dim small">{`The first ${ROWS} of ${body.length} rows.`}</div> : null}
    </div>
  );
}

export function FilePreview({ id, path, head }: { id: number; path: string; head: string }) {
  const kind = previewOf(path);
  const now = useSide(id, path, "new", head);
  const was = useSide(id, path, "old", head);
  if (now.isPending || was.isPending) return <div id="preview" className="preview dim small" aria-busy="true">Reading the file…</div>;
  if (now.error) return <div id="preview" className="preview bad small">{(now.error as Error).message}</div>;
  const n: any = now.data, o: any = was.data;
  const gone = n.kind === "missing";
  const fresh = o?.kind === "missing";
  const note = gone ? "This file is removed by the task's work; as it was:" : fresh ? "A new file." : null;
  const shown = gone ? o : n;
  let body: React.ReactNode;
  if (shown.kind === "too_large") body = <div className="dim small">{`Too large to show here (over ${Math.round(shown.max / 1048576)} MB): see the diff.`}</div>;
  else if (shown.kind === "binary") body = <div className="dim small">Not a text file: see the diff.</div>;
  else if (kind === "image") {
    const img = (x: any, label: string) => x?.kind === "image" ? <figure><img src={`data:${x.type};base64,${x.data}`} alt={`${path}, ${label}`} /><figcaption className="dim small">{label}</figcaption></figure> : null;
    body = <div className="preview-images">{gone ? img(o, "as it was") : <>{fresh ? null : img(o, "before")}{img(n, fresh ? "new" : "after")}</>}</div>;
  } else if (kind === "table") body = <Table text={shown.text ?? ""} before={gone || fresh || o?.kind !== "text" ? null : o.text} sep={/\.tsv$/i.test(path) ? "\t" : ","} />;
  else body = <div className="say md-say preview-md"><Markdown text={shown.text ?? ""} /></div>;
  return (
    <div id="preview" className="preview" data-preview={kind ?? ""}>
      {note ? <div className="dim small">{note}</div> : null}
      {shown.cut ? <div className="dim small">Only the first megabyte is shown.</div> : null}
      {body}
    </div>
  );
}
