// @wb-kit name=wb-data-table title="Data table" deps=lucide-react ui=table,input,button,select kit=wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useId, useMemo, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, ArrowUpDown, ChevronLeft, ChevronRight, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

export type Column<T> = {
  key: keyof T & string; label: string; sort?: boolean; mono?: boolean; align?: "left" | "right";
  /** Hide below md so a phone keeps the columns that matter. */
  wide?: boolean;
  /** A column of sentences: it wraps and keeps at least 16rem, so it is not squeezed to a word per line. */
  prose?: boolean;
  render?: (row: T) => ReactNode;
};

const sizeKey = (name: string) => `wb-table-size:${name}`;
const savedSize = (name: string, fallback: number, sizes: number[]) => {
  try {
    const n = Number(localStorage.getItem(sizeKey(name)));
    return sizes.includes(n) ? n : fallback;
  } catch { return fallback; }
};

/** Quiet rows, mono for ids and times, sortable headers that announce their order (aria-sort), one filter box
 *  (Vercel deployments, Linear lists). Pages of `pageSize` rows (default 25, Elastic EUI) under the table, as Carbon and
 *  Stripe do: the range with its total, Rows per page (remembered per table name; hidden on a phone), Page N of M,
 *  Previous and Next. The arrows hide while every row fits on one page, and Rows per page until there are more rows
 *  than its smallest choice; a new filter or sort goes back to page 1.
 *  Sort, filter, paging and page size are logged as `table.sort`, `table.filter`, `table.page`, `table.pagesize`. */
export function DataTable<T extends { id: string }>({ name = "table", title, rows, columns, filterOn, onOpen, actions, loading, error, onRetry, pageSize = 25, pageSizes = [10, 25, 50, 100] }: {
  name?: string; title?: ReactNode; rows: T[]; columns: Column<T>[]; filterOn?: (keyof T & string)[];
  onOpen?: (row: T) => void; actions?: ReactNode;
  /** Rows per page to start with (a size the reader picked before wins); `false` shows every row. */
  pageSize?: number | false;
  /** The Rows per page choices. */
  pageSizes?: number[];
  /** Rows are on their way: skeleton rows in place of the table. */
  loading?: boolean;
  /** Rows could not be fetched: what went wrong, in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
}) {
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<{ key: string; dir: "ascending" | "descending" } | null>(null);
  const [page, setPage] = useState(0);
  const sizeLabel = useId();
  const [size, setSize] = useState(() => (pageSize === false ? 0 : savedSize(name, pageSize, pageSizes)));
  const keys = filterOn ?? columns.map((c) => c.key);
  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    const hit = needle ? rows.filter((r) => keys.some((k) => String(r[k] ?? "").toLowerCase().includes(needle))) : rows;
    if (!sort) return hit;
    const k = sort.key as keyof T, s = sort.dir === "ascending" ? 1 : -1;
    return [...hit].sort((a, b) => {
      const x = a[k], y = b[k];
      return (typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), undefined, { numeric: true })) * s;
    });
  }, [rows, q, sort, keys]);
  const pages = size ? Math.max(1, Math.ceil(shown.length / size)) : 1;
  // Rows shrank under the reader (a refresh, a deletion): show the last page that still exists.
  const at = Math.min(page, pages - 1);
  const visible = size ? shown.slice(at * size, at * size + size) : shown;
  const toggle = (key: string) => {
    const dir = sort?.key === key && sort.dir === "ascending" ? "descending" : "ascending";
    logAction("table.sort", { table: name, key, dir });
    setSort({ key, dir });
    setPage(0);
  };
  const turn = (to: number) => {
    logAction("table.page", { table: name, page: to + 1, of: pages });
    setPage(to);
  };
  const resize = (v: string | null) => {
    const n = Number(v);
    if (!n || n === size) return;
    logAction("table.pagesize", { table: name, size: n });
    try { localStorage.setItem(sizeKey(name), String(n)); } catch { /* private mode: keep it for this visit */ }
    // Keep the first row in view at the new size.
    setPage(Math.floor((at * size) / n));
    setSize(n);
  };
  const first = at * size + 1;
  const last = size ? Math.min(shown.length, (at + 1) * size) : shown.length;
  const paged = size > 0 && shown.length > Math.min(size, ...pageSizes);
  return (
    <section className="wb-enter wb-lift overflow-hidden rounded-2xl bg-card">
      <div className="flex flex-wrap items-center gap-3 px-5 pb-3 pt-4">
        {title && <h2 className="text-balance mr-auto font-display text-2xl font-bold tracking-tight">{title}</h2>}
        <label className="relative min-w-0 flex-1 sm:w-64 sm:flex-none">
          <span className="sr-only">Filter</span>
          <Search className="absolute left-3 top-2.5 size-4 text-muted-foreground" />
          <Input
            value={q} placeholder="Filter" className="h-9 rounded-full pl-9"
            onChange={(e) => { setQ(e.target.value); setPage(0); }}
            onBlur={() => q && logAction("table.filter", { table: name, q, rows: shown.length })}
          />
        </label>
        {actions}
      </div>
      {error ? (
        <ErrorState name={name} body={error} onRetry={onRetry} />
      ) : loading ? (
        <LoadingRows label={`Loading ${typeof title === "string" ? title.toLowerCase() : "rows"}`} />
      ) : shown.length === 0 ? (
        <EmptyState title={q ? "No matches" : "Nothing yet"} body={q ? `Nothing matches “${q}”. Clear the filter to see all ${rows.length}.` : "Rows appear here as work happens."} />
      ) : (
        <Table>
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              {columns.map((c) => (
                <TableHead
                  key={c.key}
                  aria-sort={sort?.key === c.key ? sort.dir : c.sort ? "none" : undefined}
                  className={cn("h-9 text-xs font-medium text-muted-foreground", c.align === "right" && "text-right", c.wide && "hidden md:table-cell")}
                >
                  {c.sort ? (
                    <button type="button" onClick={() => toggle(c.key)} className="inline-flex min-h-6 items-center gap-1 rounded hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                      {c.label}
                      {sort?.key !== c.key ? <ArrowUpDown className="size-3 opacity-50" /> : sort.dir === "ascending" ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />}
                    </button>
                  ) : c.label}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {visible.map((r) => (
              <TableRow
                key={r.id}
                tabIndex={onOpen ? 0 : undefined}
                onClick={onOpen && (() => { logAction("table.open", { table: name, id: r.id }); onOpen(r); })}
                onKeyDown={onOpen && ((e) => { if (e.key === "Enter") { logAction("table.open", { table: name, id: r.id }); onOpen(r); } })}
                className={cn(onOpen && "cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring")}
              >
                {columns.map((c) => (
                  <TableCell key={c.key} className={cn(c.mono && "font-mono text-xs text-muted-foreground", c.align === "right" && "wb-num text-right", c.wide && "hidden md:table-cell", c.prose && "min-w-64 whitespace-normal")}>
                    {c.render ? c.render(r) : String(r[c.key] ?? "")}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      <footer className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t px-5 py-2 text-xs tabular-nums text-muted-foreground">
        <p aria-live="polite" className="mr-auto">
          {loading || error ? "…" : pages > 1
            ? `${first}–${last} of ${shown.length}${shown.length < rows.length ? ` · filtered from ${rows.length}` : ""}`
            : `${shown.length} of ${rows.length}`}
        </p>
        {paged && !loading && !error && (
          <>
            <div className="hidden items-center gap-2 sm:flex">
              <span id={sizeLabel}>Rows per page</span>
              <Select value={String(size)} onValueChange={resize}>
                <SelectTrigger id={`${sizeLabel}-v`} size="sm" className="h-7 w-[4.5rem] text-xs" aria-labelledby={`${sizeLabel} ${sizeLabel}-v`}><SelectValue /></SelectTrigger>
                <SelectContent>{pageSizes.map((n) => <SelectItem key={n} value={String(n)}>{n}</SelectItem>)}</SelectContent>
              </Select>
            </div>
            {pages > 1 && (
              <nav aria-label={`${typeof title === "string" ? title : "Table"} pages`} className="flex items-center gap-1">
                <span className="mr-1">Page {at + 1} of {pages}</span>
                <Button variant="ghost" size="icon" className="size-8" aria-label="Previous page" disabled={at === 0} onClick={() => turn(at - 1)}>
                  <ChevronLeft className="size-4" />
                </Button>
                <Button variant="ghost" size="icon" className="size-8" aria-label="Next page" disabled={at >= pages - 1} onClick={() => turn(at + 1)}>
                  <ChevronRight className="size-4" />
                </Button>
              </nav>
            )}
          </>
        )}
      </footer>
    </section>
  );
}
