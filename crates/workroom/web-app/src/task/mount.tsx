// The task view as a part of the page that app.js still frames: app.js shows #task and says which task is open.
import { createRoot, type Root } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { queryClient } from "../lib/query";
import { TaskView, type Tab } from "./TaskView";

let root: Root | null = null;
let shown: number | null = null;
let asked = 0;
// A tab can be asked for (a Needs-you card opens a task on its Changes tab); each ask is new, even for the same tab.
export function openTask(frame: HTMLElement, id: number, tab?: Tab) {
  if (!root) root = createRoot(frame);
  shown = id;
  const want = tab ? { tab, n: ++asked } : undefined;
  root.render(<QueryClientProvider client={queryClient}><TaskView key={id} id={id} frame={frame} want={want} /></QueryClientProvider>);
}
export function closeTask() {
  if (shown === null || !root) return;
  shown = null;
  root.render(null);
}
export const openTaskId = () => shown;
export const refreshTask = () => queryClient.invalidateQueries({ queryKey: ["task"] });
