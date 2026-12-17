// Where a task stands and how its check went, as the short pills its head, the details and the lists show.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { CHAT_IDLE, CHECK_WORDS, STOPPED, isHeld, isResting, restWords, STATE_WORDS, turnFailed, type TaskState } from "../lib/words";

export function StatePill({ task, id }: { task: any; id?: string }) {
  if (task.pending > 0) return <span id={id} className="pill bad">needs your answer</span>;
  if (isResting(task)) return <span id={id} className="pill info" title="Its account reached its usage limit; Workroom starts the cut turn again by itself then">{restWords(task)}</span>;
  if (turnFailed(task)) return <span id={id} className="pill bad" title={task.last_turn.outcome ?? ""}>turn failed</span>;
  if (isHeld(task)) return <span id={id} className="pill warn">waits to be let in</span>;
  // A turn the person stopped did not answer: it was cut off, and says so.
  const [word, cls] = task.state === "idle" && task.last_turn?.state === "stopped" ? STOPPED
    : task.chat && task.state === "idle" ? CHAT_IDLE : STATE_WORDS[task.state as TaskState] ?? [task.state, ""];
  return <span id={id} className={`pill ${cls} ${task.state === "working" ? "live" : ""}`}>{word}</span>;
}
export function CheckPill({ c, title }: { c: any; title?: string }) {
  if (!c) return null;
  const [text, cls] = CHECK_WORDS[c.state] ?? [`check: ${c.state}`, ""];
  return <span className={`pill ${c.current || c.state === "running" ? cls : ""}`} title={title ?? (c.current ? "on the commit the task is at" : "on an earlier commit")}>{c.current || c.state === "running" ? text : `${text} (earlier commit)`}</span>;
}
