// @wb-kit name=wb-notify title="Notify (logged toasts)" deps=sonner ui=sonner kit=wb-log
// One call for every confirmation: a sonner toast plus a logAction line, so what the person saw is also in the
// action log. Pass `undo` to give the toast an Undo button; pressing it logs `<name>.undo` and runs the callback.
import { toast } from "sonner";
import { logAction, type ActionDetail } from "./log";

export type Tone = "info" | "success" | "error";

export function notify(name: string, message: string, opts: { tone?: Tone; body?: string; undo?: () => void; detail?: ActionDetail } = {}) {
  const { tone = "success", body, undo, detail = {} } = opts;
  logAction(name, { ...detail, toast: message });
  const show = tone === "error" ? toast.error : tone === "info" ? toast : toast.success;
  return show(message, {
    description: body,
    action: undo ? { label: "Undo", onClick: () => { logAction(`${name}.undo`, detail); undo(); } } : undefined,
  });
}
