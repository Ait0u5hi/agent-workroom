// Small helpers for the page's words: plurals, task states, the check. Dates and times, short ones too, are in time.ts,
// figures in figures.ts.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { getAppState } from "./appState";
import { restEnds } from "./time";

export const capital = (x: unknown) => String(x ?? "").replace(/^./, (c) => c.toUpperCase());
export const lower1 = (s: unknown) => String(s ?? "").replace(/^./, (c) => c.toLowerCase());
export const quoted = (s: unknown) => `“${String(s ?? "").length > 60 ? `${String(s).slice(0, 60)}…` : (s ?? "")}”`;
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
export const short = (sha?: string | null) => (sha ?? "").slice(0, 10);
export const seconds = (ms?: number | null) => `${Math.round((ms ?? 0) / 100) / 10} s`;
export const ordinal = (n: number) => ["first", "second", "third", "fourth", "fifth"][n - 1] ?? `${n}th`;
export const kTokens = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(n % 1e6 ? 1 : 0)}M` : n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));

// A path inside a session's work copy is shown from the work copy's top: the long folder name in front of it is the
// sandbox's and says nothing to a reader.
export function local(text: unknown): string {
  const home = getAppState()?.home;
  if (typeof text !== "string") return (text as string) ?? "";
  if (!home) return text;
  return text.replaceAll(new RegExp(`${home.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}/sessions/s\\d+/work/?`, "g"), "");
}
// Who speaks for an agent: the name the server gives (`speaker`: the named agent, else its account's label or its
// program's name), never a word of the page's own. `reviewer` is the role of a session in which an earlier version ran
// a review: its messages are still in the task.
export const agentName = (role?: string, speaker?: string | null) => (role === "reviewer" ? "Reviewer" : speaker?.trim() || "The agent");

// Where a task stands. A task whose agent asks something waits on the person, whatever its state says; a turn that
// failed leaves the task waiting too, with nothing new to finish.
// A quick chat that answered is not waiting on the person as a task's work is.
export const CHAT_IDLE: [string, string] = ["answered", ""];
// The last turn, stopped by the person before it ended: not an answer.
export const STOPPED: [string, string] = ["stopped", "warn"];
// The states Workroom keeps for a task, as the server stores and sends them (TaskState in task_state.rs, whose test
// reads this line), and each in the page's words. A task is ready for the person when its turn has ended (idle).
export const TASK_STATES = ["new", "working", "idle", "merged", "discarded"] as const;
export type TaskState = (typeof TASK_STATES)[number];
export const READY_STATE: TaskState = "idle";
export const STATE_WORDS: Record<TaskState, [string, string]> = { new: ["not started", ""], working: ["agent working", "info"], idle: ["ready for you", "warn"], merged: ["finished", "ok"], discarded: ["discarded", ""] };
// A turn its account's usage limit cut is not a failure: the account rests and Workroom starts the turn again by itself
// at `resumes_at`. Nothing waits on the person meanwhile.
export const isResting = (t: any) => t.state === "idle" && !!t.resumes_at;
export const turnFailed = (t: any) => t.state === "idle" && t.last_turn?.state === "failed" && !t.resumes_at;
export const restWords = (t: any) => `resting until ${restEnds(t.resumes_at)}`;
// A turn cut before it ended, its work so far kept: by a restart of Workroom (`interrupted`, the server's recover.rs)
// or by a Stop (`stopped`). The item waits for a follow-up to go on, not as one whose turn ended, and a Finish would
// take half-done work.
export const turnCut = (t: any): "interrupted" | "stopped" | null =>
  t?.state === "idle" && !t.resumes_at && ["interrupted", "stopped"].includes(t.last_turn?.state) ? t.last_turn.state : null;
export const INTERRUPTED: [string, string] = ["interrupted by a restart", "warn"];
export const cutWords = (t: any) => (turnCut(t) === "interrupted" ? "Interrupted by a restart of Workroom: send a follow-up to go on."
  : "Stopped by you: send a follow-up to go on.");
export const CUT_FINISH = "The last turn did not finish: Finish would merge its work as it was cut.";
// What a task's own workflow says of it now (the `flow` column, as the state sends it): empty on the built-in one.
export function flowOf(t: any): { waiting?: string; why?: string } {
  if (t?.flow && typeof t.flow === "object") return t.flow;
  try { return typeof t?.flow === "string" && t.flow ? JSON.parse(t.flow) ?? {} : {}; } catch { return {}; }
}
// An item that came from outside and waits to be let in: nothing of it runs until the person has read it.
export const isHeld = (t: any) => t.state === "new" && flowOf(t).waiting === "held";
// An item whose own workflow ended in a final step of the done kind, its work neither merged nor discarded: what is left
// is the person's Finish, which merges it (docs/workflows.md: no step merges). With no change on its branch there is
// nothing to finish (`endedDone`). `ended_in` is what the program sends, in the state's tasks and in a task's own view.
const endedDone = (t: any) => t?.state === "idle" && !t.chat && t.ended_in?.category === "done";
export const finishLeft = (t: any) => endedDone(t) && t.ended_in.changed !== false;
export const doneNothingLeft = (t: any) => endedDone(t) && t.ended_in.changed === false;
export const finishWords = (t: any, base?: string) =>
  `Done in its workflow${t?.ended_in?.name ? ` (${t.ended_in.name})` : ""}: finish it to merge its work into ${base || "the base branch"}.`;
// Finish, in the words of a person who does not use git: the task's work is added to the base in the project folder.
// The git words (a merge of the task's branch) are in its title, for whoever wants them.
export const finishLabel = (base: string) => `Finish: add to ${base}`;
export const finishTitle = (base: string) => `Adds the task's work to ${base} in your project folder. In git words: merges the task's branch into ${base}; you are asked first.`;
export function stageOf(t: any) {
  if (t.pending > 0) return "asks";
  if (isHeld(t)) return "held";
  // An item the workflow could not take on (its step's agent did not start) or that asks the person waits on them,
  // even before its first turn; not once it is merged or discarded, whose flow may still say it waited (the server's
  // own status asks the same: open and waiting).
  if (t.state !== "working" && !["merged", "discarded"].includes(t.state) && ["flagged", "asked"].includes(flowOf(t).waiting ?? "")) return "yours";
  if (t.state === "new") return "new";
  if (t.state === "working") return "running";
  if (isResting(t)) return "resting";
  if (turnFailed(t)) return "failed";
  // A quick chat that answered waits on nothing: it is read when the person comes back to it.
  if (t.chat && t.state === "idle") return "chat";
  if (finishLeft(t)) return "finish";
  // Done in its workflow with nothing on its branch: nothing waits on the person.
  if (doneNothingLeft(t)) return "ended";
  if (t.state === "idle") return "yours";
  if (t.state === "merged") return "finished";
  return "other";
}
export function failWords(turn: any) {
  const why = String(turn?.outcome ?? "").split("; ")[0];
  return why ? `The agent's last turn failed: ${why}.` : "The agent's last turn failed.";
}

export const CHECK_WORDS: Record<string, [string, string]> = { running: ["check running", "info"], passed: ["check passed", "ok"], failed: ["check failed", "bad"], error: ["check could not run", "warn"] };
