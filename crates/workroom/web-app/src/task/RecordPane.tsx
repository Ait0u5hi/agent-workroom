// The task's Record tab: the record's entries for this task (or all of them), and whether the record checks out. The
// table itself is still drawn by the page's record view (app.js) until that view moves to React.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { page } from "../lib/page";

export function RecordPane({ id }: { id: number }) {
  const [all, setAll] = useState(false);
  const q = useQuery({
    queryKey: ["task", id, "record", all],
    queryFn: () => Promise.all([api("GET", all ? "/api/record?limit=1000" : `/api/record?task=${id}&limit=400`), api("GET", "/api/record/verify")])
      .catch((e) => [{ entries: [], total: 0 }, { ok: false, problems: [{ problem: e.message }] }]),
  });
  const [rec, ver] = (q.data as any[]) ?? [null, null];
  const verify = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => { verify.current?.replaceChildren(...(ver ? [page().verifyBanner(ver, "verify-banner")] : [])); }, [ver]);
  useEffect(() => { body.current?.replaceChildren(...(rec ? [page().recordTable(rec.entries)] : [])); }, [rec]);
  return (
    <section id="pane-record">
      <div id="record-verify" ref={verify} />
      <label className="small dim"><input id="record-all" type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> show every entry, not this task's alone</label>
      <div id="record-body" ref={body} />
    </section>
  );
}
