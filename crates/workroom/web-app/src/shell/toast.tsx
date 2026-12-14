import { useEffect, useLayoutEffect, useSyncExternalStore } from "react";

// What the program says back: one short line in a strip at the bottom of the window (#toast, a row of the frame), which
// pushes the page up instead of covering it. It goes after 4 seconds; a refusal or an error stays, whole, until it is
// closed or replaced, since it says what to do next. An action ({ label, run }) adds one link, such as Open.
export type ToastAction = { label: string; run: () => void } | null;
type Shown = { n: number; text: string; bad: boolean; action: ToastAction };
let shown: Shown | null = null;
let n = 0;
const fns = new Set<() => void>();
export function toast(text: string, bad = false, action: ToastAction = null) {
  shown = { n: ++n, text, bad, action };
  for (const fn of fns) fn();
}
const useShown = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => shown);

// The strip's element is the page's own (its place in the frame is set in style.css); this fills it and shows it. Who
// hides it (its close button, the time running out, a test putting it away) only hides it: the next one shows again.
export function Toast({ el }: { el: HTMLElement }) {
  const t = useShown();
  useLayoutEffect(() => {
    if (!t) return;
    el.className = t.bad ? "bad" : "";
    el.setAttribute("role", t.bad ? "alert" : "status");
    el.hidden = false;
  }, [el, t]);
  useEffect(() => {
    if (!t || t.bad) return;
    const timer = setTimeout(() => (el.hidden = true), 4000);
    return () => clearTimeout(timer);
  }, [el, t]);
  if (!t) return null;
  return (
    <>
      <span id="toast-text" title={t.bad ? "" : t.text}>{t.text}</span>
      <button id="toast-act" className="link" type="button" hidden={!t.action} onClick={() => { el.hidden = true; t.action?.run(); }}>{t.action?.label ?? ""}</button>
      <button id="toast-close" className="x" type="button" aria-label="Close" onClick={() => (el.hidden = true)}>×</button>
    </>
  );
}
