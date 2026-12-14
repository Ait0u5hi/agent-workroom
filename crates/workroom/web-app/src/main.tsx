// The page's React program. It owns the live connection to Workroom and the page's shell (the top bar, the left column,
// a phone's tab bar and More sheet, the toast, and which view shows), and draws the parts of the page that have moved
// to React so far (the task view, with its reply box). The rest of the page (app.js) reaches it through window.Workroom.
import { setNonce } from "get-nonce";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { live } from "./live";
import { setAppState } from "./lib/appState";
import { queryClient } from "./lib/query";
import { go } from "./lib/route";
import { markReady, openTask, Shell } from "./shell/Shell";
import { toast } from "./shell/toast";
import { startViewport } from "./shell/viewport";
import { turnNotifyOn } from "./shell/notify";
import { checkRecord, useVerified } from "./shell/record";
import { choiceLabel, CHOICE_WORDS, RULE_WORDS, SECTIONS, sectionOf, SETTING_WORDS } from "./lib/settingWords";
import "./ui.css";

// Components that add a <style> element (a menu's scroll lock) mark it with this response's nonce, so the page's
// rules apply it; style="…" attributes stay refused.
const nonce = document.querySelector<HTMLMetaElement>('meta[name="csp-nonce"]')?.content;
if (nonce && nonce !== "__CSP_NONCE__") setNonce(nonce);

startViewport();
const Workroom = {
  live, toast, go, ready: markReady, setState: setAppState, turnNotifyOn,
  // The settings' and rules' words, which Settings and setup (app.js) still read.
  words: { SECTIONS, SETTING_WORDS, choiceLabel, sectionOf, CHOICE_WORDS, RULE_WORDS },
  task: { open: openTask, refresh: () => queryClient.invalidateQueries({ queryKey: ["task"] }) },
  record: { check: checkRecord, verified: () => queryClient.getQueryData<ReturnType<typeof useVerified>["data"]>(["verify"]) ?? null },
};
declare global { interface Window { Workroom?: typeof Workroom } }
window.Workroom = Workroom;

const host = document.createElement("div");
host.id = "ui-root";
host.hidden = true;
document.body.append(host);
createRoot(host).render(<QueryClientProvider client={queryClient}><Shell /></QueryClientProvider>);
