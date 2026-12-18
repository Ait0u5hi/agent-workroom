// Finish, wherever the page offers it (Review & finish, the task's buttons, Needs you, a board card's panel): the
// merge of the task's branch into its project's base branch, asked first in the page's own confirm, naming the branch,
// the commit, the base branch and how many commits and files it brings. And the words for an item whose own workflow
// has ended in a final step with its work not merged yet: Finish is what is left, and it is the person's.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, type ReactNode } from "react";
import { GitMerge } from "lucide-react";
import { useConfirm } from "@/components/workbench/confirm";
import { Pill } from "@/components/app/pill";
import { act, api } from "../lib/api";
import { toast } from "../shell/toast";
import { doneNothingLeft, finishLeft, plural, short } from "../lib/words";
import { StatePill } from "./pills";

// What the confirm says a Finish does, from the task's diff: the branch at the commit read, into the base branch.
export function finishAsk(diff: any, base: string): { title: string; body: string; yes: string } {
  const files = diff?.files?.length ?? 0;
  const commits = typeof diff?.commits === "number" ? `${plural(diff.commits, "commit")}, ` : "";
  return {
    title: `Add this task's work to ${base}?`,
    body: `The task's work as you read it (${diff?.branch || "its branch"} at ${short(diff?.head).slice(0, 7)}) goes into ${base} in the project folder: ${plural(files, "file")} changed. `
      + `In git words: ${commits}a merge of the branch with a merge commit on ${base}. Workroom does not take it back; git can revert it.`
      // Edited in the work copy by hand since the agent's last turn: not in any commit, so not in the finish.
      + (diff?.uncommitted ? ` ${plural(diff.uncommitted, "file")} in its work copy ${diff.uncommitted === 1 ? "is" : "are"} not committed and ${diff.uncommitted === 1 ? "is" : "are"} not part of this: `
        + "send a follow-up first (the end of the agent's turn commits them), or they stay behind in the work copy." : "")
      // The project's own command after Finish runs once the work is in: named here, before anything happens.
      + (diff?.after_finish ? ` Then Workroom runs this project's command for after Finish in the project folder, outside the sandbox: ${diff.after_finish}` : ""),
    yes: `Add to ${base}`,
  };
}

// The Finish of one task: `[dialog, finish]`; render the dialog, call `finish(id, base, head?)`. `head` is the commit
// the person read; without it the diff's own head is merged, as the confirm names it. True when merged.
export function useFinish(): [ReactNode, (id: number, base: string, head?: string | null) => Promise<boolean>] {
  const [dialog, confirm] = useConfirm();
  const finish = useCallback(async (id: number, base: string, head?: string | null) => {
    let diff: any;
    try { diff = await api("GET", `/api/tasks/${id}/diff`); } catch (e) { toast((e as Error).message, true); return false; }
    // What is named in the confirm is what is merged: the commit read, else the one the diff shows now.
    const at = head || diff?.head;
    if (!at) { toast("The task has no work to merge yet.", true); return false; }
    if (!(await confirm({ name: "task-finish", ...finishAsk({ ...diff, head: at }, base), no: "Not yet" }))) return false;
    return !!(await act(() => api("POST", `/api/tasks/${id}/merge`, { head: at }), `Added to ${base}.`));
  }, [confirm]);
  return [dialog, finish];
}

// The pill of a task's state, saying "done: finish to merge" for an item whose workflow ended with its work unmerged.
export function TaskStatePill({ task, id, base }: { task: any; id?: string; base?: string }) {
  if (!task.pending && finishLeft(task)) {
    return <span id={id} className="pill ok" data-finish-left title={`Its workflow ended in ${task.ended_in?.name || "a final step"}; Finish merges its work into ${base || "the base branch"}`}>done: finish to merge</span>;
  }
  if (!task.pending && doneNothingLeft(task)) {
    return <span id={id} className="pill" title={`Its workflow ended in ${task.ended_in?.name || "a final step"}; its branch has no change to merge`}>done in its workflow</span>;
  }
  return <StatePill id={id} task={task} />;
}

// The same on the board's cards and panel, beside the kit's state badges.
export function FinishBadge({ className }: { className?: string }) {
  return <Pill tone="green" icon={GitMerge} className={className} data-finish-left>Finish to merge</Pill>;
}
