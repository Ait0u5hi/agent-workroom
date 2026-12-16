// The design kit says what happened with sonner's toast(). Workroom has one place for that already, the strip at the
// bottom of the frame (shell/toast.tsx), which a phone keeps above its keyboard and the page's checks read. This module
// stands in for the "sonner" package (vite.config.ts and tsconfig.json point the name here), so the kit's toasts are
// the strip's too: one way for the page to speak, and no second stylesheet that the page's rules would refuse.
import { toast as say } from "../shell/toast";

type Action = { label: string; onClick: () => void };
type Options = { description?: string; action?: Action };
let n = 0;
function show(bad: boolean) {
  return (message: string, opts: Options = {}) => {
    const text = opts.description ? `${message}. ${opts.description}` : message;
    say(text, bad, opts.action ? { label: opts.action.label, run: opts.action.onClick } : null);
    return ++n;
  };
}
export const toast = Object.assign(show(false), { success: show(false), info: show(false), message: show(false), warning: show(true), error: show(true) });
