// The task's links to other tasks, in any project (docs/links.md): what it blocks, what blocks it, what it relates to
// or uses. Each other task opens from its line; a link is taken away with its ×; a new one is made with two menus.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link2, ListChecks } from "lucide-react";
import { act, api } from "../lib/api";
import { Choose, type Option } from "../lib/Choose";
import { isChatProject, placeName } from "../lib/chats";
import { queryClient } from "../lib/query";
import { go } from "../lib/route";
import { useLiveReread } from "../lib/soon";

// From this task's side, in the words the page shows.
export const LINK_WORDS: Record<string, [string, string]> = {
  blocked_by: ["Waits on", "This task cannot go on until that one has ended"],
  blocks: ["Blocks", "That task waits until this one has ended"],
  relates: ["Related to", "Only says the two belong together"],
  uses: ["Uses", "This task uses what that one makes"],
  used_by: ["Used by", "That task uses what this one makes"],
};
const AS_OPTIONS: Option[] = Object.entries(LINK_WORDS).map(([v, [l, help]]) => [v, l, help]);

const linksKey = (id: number) => ["task-links", id];
const again = (id: number) => {
  void queryClient.invalidateQueries({ queryKey: ["task-links"] });
  void queryClient.invalidateQueries({ queryKey: linksKey(id) });
};

export function Links({ taskId, st }: { taskId: number; st: any }) {
  const q = useQuery<{ links: any[]; blocked: boolean }>({ queryKey: linksKey(taskId), queryFn: () => api("GET", `/api/tasks/${taskId}/links`) });
  // A task linked or ended anywhere changes what this list says.
  useLiveReread([linksKey(taskId)], (e) => e.kind === "state", { ms: 400, mode: "throttle" });
  const [as, setAs] = useState("blocked_by");
  const [other, setOther] = useState("");
  const [busy, setBusy] = useState(false);
  const links = q.data?.links ?? [];
  const linked = new Set(links.map((l) => `${l.as}:${l.task.id}`));
  const candidates: Option[] = (st?.tasks ?? [])
    .filter((t: any) => t.id !== taskId && t.state !== "discarded" && !isChatProject(st, t.project_id))
    .sort((a: any, b: any) => (b.state_ts ?? 0) - (a.state_ts ?? 0))
    .map((t: any): Option => [String(t.id), t.title, placeName(st, t.project_id)]);
  const otherNow = candidates.some(([v]) => v === other) ? other : "";
  const add = async () => {
    if (!otherNow || busy) return;
    setBusy(true);
    const r = await act(() => api("POST", `/api/tasks/${taskId}/links`, { task: Number(otherNow), as }), null);
    setBusy(false);
    if (r) { setOther(""); again(taskId); }
  };
  const remove = async (id: number) => {
    if (await act(() => api("POST", `/api/links/${id}/remove`), null)) again(taskId);
  };
  return (
    <>
      <h4 className="sec">{`Links${links.length ? ` · ${links.length}` : ""}`}</h4>
      <div id="d-links" className="flex flex-col gap-1 text-[13px]">
        {links.length ? links.map((l) => (
          <div key={l.id} className="flex min-w-0 items-center gap-2" data-link={l.id} data-as={l.as}>
            <span className={`flex-none ${l.as === "blocked_by" && !l.task.ended ? "text-wb-s-amber" : "text-muted-foreground"}`}>{LINK_WORDS[l.as]?.[0] ?? l.as}</span>
            <button type="button" className="link min-w-0 flex-1 truncate text-left" data-task={l.task.id} title={`${l.task.title} · ${l.task.project ?? ""}`}
              onClick={() => go(`task-${l.task.id}`)}>{l.task.title}</button>
            {l.task.ended ? <span className="flex-none text-xs text-muted-foreground">ended</span> : null}
            <button type="button" className="link-remove flex-none rounded px-1 text-muted-foreground hover:text-destructive" aria-label={`Take away the link to ${l.task.title}`}
              title="Take this link away" onClick={() => void remove(l.id)}>×</button>
          </div>
        )) : <div className="dim small">{q.isPending ? "…" : "No links. Link a task in any project that this one waits on, blocks or uses."}</div>}
        {candidates.length ? (
          <div id="link-new" className="mt-1 flex flex-wrap items-center gap-2">
            <Choose id="link-as" name="link-as" label="This task" icon={Link2} value={as} onChange={setAs} options={AS_OPTIONS} />
            <Choose id="link-task" name="link-task" label="Task" icon={ListChecks} value={otherNow} onChange={setOther} search
              options={[["", "Pick a task", "Any task in any project"], ...candidates.filter(([v]) => !linked.has(`${as}:${v}`))]} />
            <button id="link-add" type="button" disabled={!otherNow || busy} onClick={() => void add()}>Link</button>
          </div>
        ) : null}
      </div>
    </>
  );
}
