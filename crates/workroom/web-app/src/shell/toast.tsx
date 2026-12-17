import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { CircleAlert, CircleCheck } from "lucide-react";
import { useRoute } from "../lib/route";

// What the program says back: one short line in a strip at the bottom of the window (#toast, a row of the frame), which
// pushes the page up instead of covering it. A note goes after 4 seconds (longer while the person points at it or has
// focus in it); a refusal or an error stays, whole, until it is closed or replaced, since it says what to do next. An
// action ({ label, run }) adds one button, such as Open, Undo or Try again. Each one slides in (unless motion is reduced)
// and is read out by a screen reader: a note politely, a refusal at once.
//
// A note that says something is under way ("The agent is starting in its sandbox.") is a progress note: it goes as a
// note does, and also as soon as what it reports is over (`settle`) and when the person goes to another page, where it
// would report something that is no longer before them.
type ToastAction = { label: string; run: () => void } | null;
type Shown = { n: number; text: string; bad: boolean; action: ToastAction; progress: boolean; gone: boolean };
let shown: Shown | null = null;
let n = 0;
const fns = new Set<() => void>();
const say = (next: Shown) => { shown = next; for (const fn of fns) fn(); return next.n; };
/** Show a note, or a refusal with `bad`. Its number is returned. */
export function toast(text: string, bad = false, action: ToastAction = null): number {
  return say({ n: ++n, text, bad, action, progress: false, gone: false });
}
/** Show a progress note: what is under way. Its number is what `settle` takes. */
export function progress(text: string): number {
  return say({ n: ++n, text, bad: false, action: null, progress: true, gone: false });
}
/** What progress note `id` reported is over: it goes, if it is still the one shown. */
export function settle(id: number) {
  if (shown && shown.n === id && shown.progress && !shown.gone) say({ ...shown, gone: true });
}
// Where the pointer was last seen to move, by the whole page: a strip that slides in under a pointer at rest (the
// strip pushes the page up, so it often lands where the button just pressed was) is not one the person points at.
let pointer = { x: NaN, y: NaN };
if (typeof window !== "undefined") window.addEventListener("pointermove", (e) => { pointer = { x: e.clientX, y: e.clientY }; }, { capture: true, passive: true });
const useShown = () => useSyncExternalStore((fn) => { fns.add(fn); return () => fns.delete(fn); }, () => shown);
const NOTE_MS = 4000;

// The strip's element is the page's own (its place in the frame is set in page.css); this fills it and shows it. Who
// hides it (its close button, the time running out, a test putting it away) only hides it: the next one shows again.
export function Toast({ el }: { el: HTMLElement }) {
  const t = useShown();
  const route = useRoute();
  const [held, setHeld] = useState(false);
  // Where the pointer rested when this note came in, and whether the person has pointed at it since.
  const rest = useRef(pointer);
  const pointed = useRef(false);
  useLayoutEffect(() => {
    if (!t) return;
    if (t.gone) { el.hidden = true; return; }
    // Held only by focus in a strip that was showing (a strip put away with focus on its × hears no focusout in some
    // browsers, and that focus would otherwise keep every later note on screen), or once the person points at it.
    rest.current = pointer;
    pointed.current = false;
    setHeld(!el.hidden && el.contains(document.activeElement));
    el.className = t.bad ? "bad" : "";
    el.hidden = false;
    // Each new one comes in afresh, also when it replaces one already showing.
    void el.offsetWidth;
    el.classList.add("in");
  }, [el, t]);
  // Another page: a progress note there would report what is no longer before the person.
  const first = useRef(true);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    if (shown?.progress) settle(shown.n);
  }, [route]);
  // Pointed at or focused, a note waits; it goes 4 seconds after the pointer and focus leave it. Pointing is a pointer
  // that moves on the strip: the strip coming in under a pointer at rest is not.
  useEffect(() => {
    const move = (e: PointerEvent) => {
      if (pointed.current || (e.clientX === rest.current.x && e.clientY === rest.current.y)) return;
      pointed.current = true; setHeld(true);
    };
    const off = () => { pointed.current = false; setHeld(el.contains(document.activeElement)); };
    const focusOn = () => setHeld(true), focusOff = () => setTimeout(() => setHeld(pointed.current || el.contains(document.activeElement)));
    el.addEventListener("pointermove", move); el.addEventListener("pointerleave", off);
    el.addEventListener("focusin", focusOn); el.addEventListener("focusout", focusOff);
    return () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerleave", off); el.removeEventListener("focusin", focusOn); el.removeEventListener("focusout", focusOff); };
  }, [el]);
  useEffect(() => {
    if (!t || t.bad || t.gone || held) return;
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
