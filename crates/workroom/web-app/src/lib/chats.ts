// Quick chats: tasks of the project Workroom keeps for itself (`/api/state`'s chats_project), not one of the person's.
// Where the page names a task's project, a chat is named as what it is.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { api } from "./api";
import { newTask } from "../views/NewTask";
import { toast } from "../shell/toast";

export const CHAT_WORDS = "Quick chat";
export const isChatProject = (st: any, id: number) => st?.chats_project != null && st.chats_project === id;
// The name of a task's project, or "Quick chat" for a chat.
export const placeName = (st: any, id: number) => (isChatProject(st, id) ? CHAT_WORDS : st?.projects?.find((p: any) => p.id === id)?.name ?? "");

// Carry a chat into a new task: the New task dialog opens on the person's projects with what was said in the chat.
export async function carryChat(id: number) {
  let c: any;
  try { c = await api("GET", `/api/tasks/${id}/carry`); } catch (e) { toast((e as Error).message, true); return; }
  newTask(undefined, { from: id, title: c.title, prompt: c.prompt, kind: c.kind ?? "" });
}
