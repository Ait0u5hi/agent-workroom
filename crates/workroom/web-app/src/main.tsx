// The page's React program. It owns the live connection to Workroom, and draws the parts of the page that have moved
// to React so far (the task view, with its reply box). The rest of the page (app.js) reaches it through window.Workroom.
import { setNonce } from "get-nonce";
import { live } from "./live";
import { update as updateChat } from "./chat/Composer";
import { setAppState } from "./lib/appState";
import { closeTask, openTask, openTaskId, refreshTask } from "./task/mount";
import "./ui.css";

// Components that add a <style> element (a menu's scroll lock) mark it with this response's nonce, so the page's
// rules apply it; style="…" attributes stay refused.
const nonce = document.querySelector<HTMLMetaElement>('meta[name="csp-nonce"]')?.content;
if (nonce && nonce !== "__CSP_NONCE__") setNonce(nonce);

const Workroom = { live, chat: { update: updateChat }, setState: setAppState, task: { open: openTask, close: closeTask, id: openTaskId, refresh: refreshTask } };
declare global { interface Window { Workroom?: typeof Workroom } }
window.Workroom = Workroom;
