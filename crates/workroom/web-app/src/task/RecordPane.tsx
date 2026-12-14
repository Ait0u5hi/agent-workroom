// The task's Record tab: the record's entries for this task (or all of them), and whether the record checks out.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { RecordTable, VerifyBanner } from "../views/Record";

export function RecordPane({ id }: { id: number }) {
  const [all, setAll] = useState(false);
  const q = useQuery({
    queryKey: ["task", id, "record", all],
    queryFn: () => Promise.all([api("GET", all ? "/api/record?limit=1000" : `/api/record?task=${id}&limit=400`), api("GET", "/api/record/verify")])
      .catch((e) => [{ entries: [], total: 0 }, { ok: false, problems: [{ problem: e.message }] }]),
  });
  const [rec, ver] = (q.data as any[]) ?? [null, null];
  return (
    <section id="pane-record">
      <div id="record-verify">{ver ? <VerifyBanner ver={ver} id="verify-banner" /> : null}</div>
      <label className="small dim"><input id="record-all" type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> show every entry, not this task's alone</label>
      <div id="record-body">{rec ? <RecordTable entries={rec.entries} /> : null}</div>
    </section>
  );
}
