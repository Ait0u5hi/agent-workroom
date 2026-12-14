// The page's React program: the whole page. It owns the live connection to Workroom and draws every part of the page
// into the places index.html keeps for them (the top bar, the left column, the views, a task, the dialogs, the setup
// steps).
import { setNonce } from "get-nonce";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { live, type LiveEvent } from "./live";
import { getAppState, loadState, reloadSoon, setAppState } from "./lib/appState";
import { getConsent, loadConsent, showConsent } from "./lib/consent";
import { queryClient } from "./lib/query";
import { getRoute } from "./lib/route";
import { setTheme, themeChoice } from "./lib/theme";
import { markReady, Shell } from "./shell/Shell";
import { toast } from "./shell/toast";
import { startViewport } from "./shell/viewport";
import { openSetup, setupDone } from "./views/Setup";
import "./page.css";
import "./ui.css";

// Components that add a <style> element (a menu's scroll lock) mark it with this response's nonce, so the page's
// rules apply it; style="…" attributes stay refused.
const nonce = document.querySelector<HTMLMetaElement>('meta[name="csp-nonce"]')?.content;
if (nonce && nonce !== "__CSP_NONCE__") setNonce(nonce);

setTheme(themeChoice());
startViewport();

const host = document.createElement("div");
host.id = "ui-root";
host.hidden = true;
document.body.append(host);
createRoot(host).render(<QueryClientProvider client={queryClient}><Shell /></QueryClientProvider>);

// What the live connection says that changes the page's state. The open task follows the connection itself.
function onEvent(e: LiveEvent) {
  // What an agent offers, asked when Workroom starts: the menus of a task that has no report of its own fill now.
  const st = getAppState();
  if (e.kind === "agent_offer" && e.data?.agent && st) setAppState({ ...st, agent_reports: { ...(st.agent_reports ?? {}), [e.data.agent]: e.data.report } });
  if (["state", "ask", "answer", "check"].includes(e.kind)) reloadSoon();
  else if (["tool", "say"].includes(e.kind) && ["cockpit", "needs"].includes(getRoute().view)) reloadSoon();
}

async function boot() {
  // A consent that cannot be read stops no one from seeing their tasks: an agent's start asks for it again anyway.
  await loadConsent(false).catch((e) => toast(`"Before you start" could not be read: ${e.message}`, true));
  let last = 0;
  try { last = (await loadState()).last_event ?? 0; }
  catch (e) { toast(`The program did not answer: ${(e as Error).message}`, true); }
  markReady();
  // A first run (no project yet, setup not done or skipped in this browser) opens the setup steps.
  const st = getAppState();
  const consent = getConsent();
  if (st && !st.projects.length && !setupDone()) openSetup();
  else if (consent && !consent.accepted) showConsent();
  // When the connection drops, the page asks for the state again before it reconnects from the last event it has.
  live.listen({ event: onEvent, gap: () => loadState() });
  live.start(last);
}
void boot();
