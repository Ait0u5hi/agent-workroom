import { useEffect } from "react";
import { go } from "../lib/route";
import { READY_STATE, finishLeft } from "../lib/words";
import { toast } from "./toast";

// The tab's title counts the requests and questions that wait on the person, so a page in another tab still says so.
// With notifications on, each new one, and each task that becomes ready for the person, is a browser notification
// too, unless that task is open in a page they are looking at. What was there when the page loaded is not announced.
const TITLE = "Workroom";
const NOTIFY_KEY = "workroom.notify";
const seen: { asks: Set<number> | null; states: Map<number, string> | null } = { asks: null, states: null };

// The tab's icon: the logo, with an amber dot while something waits on the person, a green one while agents work. The
// icon is a picture, which cannot read the page's colours, so they are read from the theme's roles when it is drawn.
let faviconDot: string | null | undefined;
const role = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
function favicon(dot: "--wb-s-amber" | "--wb-s-green" | null) {
  if (dot === faviconDot) return;
  faviconDot = dot;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="${role("--primary")}" stroke-width="2.2" stroke-linecap="round"><path d="M12 3v4M12 17v4M3 12h4M17 12h4"/><circle cx="12" cy="12" r="4"/>${dot ? `<circle cx="19" cy="5" r="5" fill="${role(dot)}" stroke="none"/>` : ""}</svg>`;
  const link = document.getElementById("favicon") as HTMLLinkElement | null;
  if (link) link.href = `data:image/svg+xml,${encodeURIComponent(svg)}`;
}
export const notifyOn = () => typeof Notification !== "undefined" && Notification.permission === "granted" && localStorage.getItem(NOTIFY_KEY) === "on";
function notify(text: string, body: string, taskId: number, tag: string, openId: number | null) {
  if (!notifyOn() || (!document.hidden && openId === taskId)) return;
  try {
    const n = new Notification(text, { body, tag });
    n.onclick = () => { window.focus(); go(`task-${taskId}`); n.close?.(); };
  } catch { /* the browser said no */ }
}
export async function turnNotifyOn() {
  const answer = Notification.permission === "granted" ? "granted" : await Notification.requestPermission();
  if (answer === "granted") localStorage.setItem(NOTIFY_KEY, "on");
  else toast("This browser blocks notifications from this page. Allow them in its site settings.", true);
}
export function turnNotifyOff() { try { localStorage.setItem(NOTIFY_KEY, "off"); } catch { /* private mode */ } }
// Notifications are turned on and off in Settings. The first time an agent waits on the person, the page offers them
// once, in this browser, if the browser has not been asked yet.
function offerNotify() {
  if (typeof Notification === "undefined" || Notification.permission !== "default") return;
  try { if (localStorage.getItem(NOTIFY_KEY) || localStorage.getItem(`${NOTIFY_KEY}.offered`)) return; localStorage.setItem(`${NOTIFY_KEY}.offered`, "1"); } catch { return; }
  toast("An agent waits on you. Get a browser notification when this page is not in view?", false, { label: "Turn on", run: () => turnNotifyOn().catch((e) => toast(e.message, true)) });
}

export function useNoticeWaiting(st: any, openId: number | null) { // eslint-disable-line @typescript-eslint/no-explicit-any
  useEffect(() => {
    if (!st) return;
    const waiting: any[] = st.waiting ?? []; // eslint-disable-line @typescript-eslint/no-explicit-any
    const running = (st.tasks ?? []).filter((t: any) => t.state === "working").length; // eslint-disable-line @typescript-eslint/no-explicit-any
    document.title = `${waiting.length ? `(${waiting.length}) ` : ""}${running ? `${running} running · ` : ""}${TITLE}`;
    favicon(waiting.length ? "--wb-s-amber" : running ? "--wb-s-green" : null);
    const asks = new Set<number>(waiting.map((w) => w.permission_id));
    const states = new Map<number, string>((st.tasks ?? []).map((t: any) => [t.id, t.state])); // eslint-disable-line @typescript-eslint/no-explicit-any
    if (seen.asks && seen.states) {
      for (const w of waiting) {
        if (seen.asks.has(w.permission_id)) continue;
        const what = w.tool === "AskUserQuestion" ? "asks you a question" : w.tool === "ExitPlanMode" ? "wants to start work on its plan" : `asks to use ${w.tool}`;
        notify(`${w.title} ${what}`, w.what, w.task_id, `ask-${w.permission_id}`, openId);
      }
      for (const [id, state] of states) {
        const was = seen.states.get(id);
        if (was && was !== state && state === READY_STATE && !waiting.some((w) => w.task_id === id)) {
          const t = st.tasks.find((x: any) => x.id === id); // eslint-disable-line @typescript-eslint/no-explicit-any
          // Its workflow ended in a final step: what is left is the person's Finish, not another look at a turn.
          if (finishLeft(t)) notify(`${t.title} is done in its workflow`, "Finish it to merge its work.", id, `ready-${id}`, openId);
          else notify(`${t?.title ?? "A task"} is ready for you`, "Open it to see what the agent did.", id, `ready-${id}`, openId);
        }
      }
      if (waiting.some((w) => !seen.asks!.has(w.permission_id))) offerNotify();
    }
    seen.asks = asks; seen.states = states;
  }, [st]); // eslint-disable-line react-hooks/exhaustive-deps
}
