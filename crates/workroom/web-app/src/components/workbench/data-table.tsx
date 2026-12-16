// @wb-kit name=wb-data-table title="Data table" deps=lucide-react ui=table,input kit=wb-log,wb-empty-state,wb-load-state kind=data states=loading,empty,error
import { useMemo, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, ArrowUpDown, Search } from "lucide-react";
import { Input } from "@/components/ui/input";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { cn } from "@/lib/utils";
import { EmptyState } from "./empty-state";
import { ErrorState, LoadingRows } from "./load-state";
import { logAction } from "./log";

export type Column<T> = {
  key: keyof T & string; label: string; sort?: boolean; mono?: boolean; align?: "left" | "right";
  /** Hide below md so a phone keeps the columns that matter. */
  wide?: boolean; render?: (row: T) => ReactNode;
};

/** Quiet rows, mono for ids and times, sortable headers that announce their order (aria-sort), one filter box
 *  (Vercel deployments, Linear lists). Sort and filter are logged as `table.sort` and `table.filter`. */
export function DataTable<T extends { id: string }>({ name = "table", title, rows, columns, filterOn, onOpen, actions, loading, error, onRetry }: {
  name?: string; title?: ReactNode; rows: T[]; columns: Column<T>[]; filterOn?: (keyof T & string)[];
  onOpen?: (row: T) => void; actions?: ReactNode;
  /** Rows are on their way: skeleton rows in place of the table. */
  loading?: boolean;
  /** Rows could not be fetched: what went wrong, in words; with onRetry, a Try again button. */
  error?: ReactNode; onRetry?: () => void;
}) {
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<{ key: string; dir: "ascending" | "descending" } | null>(null);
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
  const toggle = (key: string) => {
    const dir = sort?.key === key && sort.dir === "ascending" ? "descending" : "ascending";
    logAction("table.sort", { table: name, key, dir });
    setSort({ key, dir });
  };
  return (
    <section className="wb-enter wb-lift overflow-hidden rounded-2xl bg-card">
      <div className="flex flex-wrap items-center gap-3 px-5 pb-3 pt-4">
        {title && <h2 className="text-balance mr-auto font-display text-2xl font-bold tracking-tight">{title}</h2>}
        <label className="relative min-w-0 flex-1 sm:w-64 sm:flex-none">
          <span className="sr-only">Filter</span>
          <Search className="absolute left-3 top-2.5 size-4 text-muted-foreground" />
          <Input
            value={q} placeholder="Filter" className="h-9 rounded-full pl-9"
            onChange={(e) => setQ(e.target.value)}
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
                  className={cn("h-9 text-xs uppercase tracking-wide", c.align === "right" && "text-right", c.wide && "hidden md:table-cell")}
                >
                  {c.sort ? (
                    <button type="button" onClick={() => toggle(c.key)} className="inline-flex items-center gap-1 rounded hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                      {c.label}
                      {sort?.key !== c.key ? <ArrowUpDown className="size-3 opacity-50" /> : sort.dir === "ascending" ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />}
                    </button>
                  ) : c.label}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {shown.map((r) => (
              <TableRow
                key={r.id}
                tabIndex={onOpen ? 0 : undefined}
                onClick={onOpen && (() => { logAction("table.open", { table: name, id: r.id }); onOpen(r); })}
                onKeyDown={onOpen && ((e) => { if (e.key === "Enter") { logAction("table.open", { table: name, id: r.id }); onOpen(r); } })}
                className={cn(onOpen && "cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring")}
              >
                {columns.map((c) => (
                  <TableCell key={c.key} className={cn(c.mono && "font-mono text-xs text-muted-foreground", c.align === "right" && "wb-num text-right", c.wide && "hidden md:table-cell")}>
                    {c.render ? c.render(r) : String(r[c.key] ?? "")}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      <p className="border-t px-5 py-2 font-mono text-[11px] text-muted-foreground">{loading || error ? "…" : `${shown.length} of ${rows.length}`}</p>
    </section>
  );
}
