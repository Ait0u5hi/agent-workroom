import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { CircleAlert, CircleCheck } from "lucide-react";
import { getRoute, useRoute } from "../lib/route";
import { toastPlaced } from "./viewport";

// What the program says back: one short line in a strip at the bottom of the window (#toast, a row of the frame), which
// pushes the page up instead of covering it. A note goes after 4 seconds, a refusal or an error, which says what to do
// next, after 15; either waits while the pointer or focus is on it. It is about the view it was said in: going to
// another view puts it away, however soon the person goes, unless the action that said it moves the page there itself
// and says so (`carry`: Discard, then the Overview). An action
// ({ label, run }) adds one button, such as Open, Undo or Try again. Each one slides in (unless motion is reduced) and is
// read out by a screen reader: a note politely, a refusal at once.
//
// A note that says something is under way ("The agent is starting in its sandbox.") is a progress note: it goes as a
// note does, and also as soon as what it reports is over (`settle`).
type ToastAction = { label: string; run: () => void } | null;
// `where`: the view it was said in, which it is about (`carry` makes it the next one).
type Shown = { n: number; text: string; bad: boolean; action: ToastAction; at: number; progress: boolean; gone: boolean; where: string | null };
let shown: Shown | null = null;
let n = 0;
const fns = new Set<() => void>();
const say = (next: Shown) => { shown = next; for (const fn of fns) fn(); return next.n; };
const whereOf = (r: ReturnType<typeof getRoute>) => (r.view === "task" ? `task-${r.task}` : r.view);
/** Show a note, or a refusal with `bad`. Its number is returned. */
export function toast(text: string, bad = false, action: ToastAction = null): number {
  return say({ n: ++n, text, bad, action, at: Date.now(), progress: false, gone: false, where: whereOf(getRoute()) });
}
/** Show a progress note: what is under way. Its number is what `settle` takes. */
export function progress(text: string): number {
  return say({ n: ++n, text, bad: false, action: null, at: Date.now(), progress: true, gone: false, where: whereOf(getRoute()) });
}
/** The note shown now is about the view the page goes to next, by the action that said it (Discard, then the
 *  Overview): it stays there. Called just before that action moves the page. */
export function carry() {
  if (shown) shown = { ...shown, where: null };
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
const BAD_MS = 15000;

// The strip's element is the page's own (its place in the frame is set in page.css); this fills it and shows it. Who
// hides it (its close button, the time running out, a test putting it away) only hides it: the next one shows again.
export function Toast({ el }: { el: HTMLElement }) {
  const t = useShown();
  const [held, setHeld] = useState(false);
  // Dialogs and sheets end where the strip begins (--toast-room), so it is never under one.
  useLayoutEffect(() => toastPlaced(el), [el]);
  // Where the pointer rested when this note came in, and whether the person has pointed at it since.
  const rest = useRef(pointer);
  const pointed = useRef(false);
  useLayoutEffect(() => {
    if (!t) return;
    if (t.gone) { el.hidden = true; return; }
    // Held only by focus in a strip that was showing, or by a pointer that moves on it: a strip put away with focus on
    // its × hears no focusout in some browsers, a phone keeps :hover on the last place tapped, and a strip that comes in
    // under a pointer at rest is not pointed at, any of which would otherwise keep every later note on screen.
    rest.current = pointer;
    pointed.current = false;
    setHeld(!el.hidden && el.contains(document.activeElement));
    el.className = t.bad ? "bad" : "";
    el.hidden = false;
    // Each new one comes in afresh, also when it replaces one already showing.
    void el.offsetWidth;
    el.classList.add("in");
  }, [el, t]);
  // Hovered or focused, a note waits; it goes 4 seconds after the pointer and focus leave it.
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
    if (!t || t.gone || held) return;
    const timer = setTimeout(() => (el.hidden = true), t.bad ? BAD_MS : NOTE_MS);
    return () => clearTimeout(timer);
  }, [el, t, held]);
  // Another view: what was said about the one left is put away. A note carried there is about it from now on.
  const where = whereOf(useRoute());
  const was = useRef(where);
  useEffect(() => {
    if (was.current === where) return;
    was.current = where;
    if (!shown) return;
    if (shown.where === null) shown = { ...shown, where };
    else if (shown.where !== where) { el.hidden = true; setHeld(false); }
  }, [el, where]);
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
