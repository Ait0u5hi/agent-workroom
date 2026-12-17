import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { CircleAlert, CircleCheck } from "lucide-react";

// What the program says back: one short line in a strip at the bottom of the window (#toast, a row of the frame), which
// pushes the page up instead of covering it. A note goes after 4 seconds (longer while the pointer or focus is on it); a
// refusal or an error stays, whole, until it is closed or replaced, since it says what to do next. An action
// ({ label, run }) adds one button, such as Open, Undo or Try again. Each one slides in (unless motion is reduced) and is
// read out by a screen reader: a note politely, a refusal at once.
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
const NOTE_MS = 4000;

// The strip's element is the page's own (its place in the frame is set in page.css); this fills it and shows it. Who
// hides it (its close button, the time running out, a test putting it away) only hides it: the next one shows again.
export function Toast({ el }: { el: HTMLElement }) {
  const t = useShown();
  const [held, setHeld] = useState(false);
  useLayoutEffect(() => {
    if (!t) return;
    // Held only by the pointer on it now, or by focus in a strip that was showing: a strip put away with focus on its
    // × hears no focusout in some browsers, and that focus would otherwise keep every later note on screen.
    setHeld(el.matches(":hover") || (!el.hidden && el.contains(document.activeElement)));
    el.className = t.bad ? "bad" : "";
    el.hidden = false;
    // Each new one comes in afresh, also when it replaces one already showing.
    void el.offsetWidth;
    el.classList.add("in");
  }, [el, t]);
  // Hovered or focused, a note waits; it goes 4 seconds after the pointer and focus leave it.
  useEffect(() => {
    const on = () => setHeld(true), off = () => setHeld(el.matches(":hover") || el.contains(document.activeElement));
    const offSoon = () => setTimeout(off);
    el.addEventListener("pointerenter", on); el.addEventListener("pointerleave", off);
    el.addEventListener("focusin", on); el.addEventListener("focusout", offSoon);
    return () => { el.removeEventListener("pointerenter", on); el.removeEventListener("pointerleave", off); el.removeEventListener("focusin", on); el.removeEventListener("focusout", offSoon); };
  }, [el]);
  useEffect(() => {
    if (!t || t.bad || held) return;
    const timer = setTimeout(() => (el.hidden = true), NOTE_MS);
    return () => clearTimeout(timer);
  }, [el, t, held]);
  // What a screen reader says: one live region that is always there (the strip itself is hidden between toasts, and a
  // region that appears with its words already in it is often not read).
  const said = useRef<HTMLDivElement | null>(null);
  if (!said.current && typeof document !== "undefined") {
    said.current = document.createElement("div");
    said.current.id = "toast-say";
    document.body.append(said.current);
  }
  if (!t) return said.current ? createPortal(<Say t={null} />, said.current) : null;
  const Ico = t.bad ? CircleAlert : CircleCheck;
  return (
    <>
      <Ico className="t-ico" aria-hidden="true" />
      <span id="toast-text" title={t.bad ? "" : t.text}>{t.text}</span>
      <button id="toast-act" type="button" hidden={!t.action} onClick={() => { el.hidden = true; t.action?.run(); }}>{t.action?.label ?? ""}</button>
      <button id="toast-close" className="x" type="button" aria-label="Close" onClick={() => (el.hidden = true)}>×</button>
      {said.current ? createPortal(<Say t={t} />, said.current) : null}
    </>
  );
}
function Say({ t }: { t: Shown | null }) {
  return (
    <>
      <div className="sr-only" role="status" aria-live="polite" aria-atomic="true">{t && !t.bad ? t.text : ""}</div>
      <div className="sr-only" role="alert" aria-live="assertive" aria-atomic="true">{t?.bad ? t.text : ""}</div>
    </>
  );
}
