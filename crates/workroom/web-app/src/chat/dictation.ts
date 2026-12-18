// Dictation: the person speaks and the words are written into the box they would type in. The words come from the
// browser's own speech engine (the Web Speech API). Where the browser can turn speech into text on this computer, it is
// asked to (processLocally); where it can only send the sound to its maker's speech service, the person is asked once,
// in this browser, before it does. Browsers give the microphone only to a secure page (https, or this computer's own
// address), so on a plain-http address the button says so and how to get one.

// The parts of the Web Speech API used here. TypeScript's own DOM types leave out the prefixed constructor and the
// newer on-device calls, so they are written out.
type Alt = { transcript: string };
type Result = { isFinal: boolean; length: number; [i: number]: Alt };
export type HeardEvent = { resultIndex: number; results: { length: number; [i: number]: Result } };
export type Recognition = {
  lang: string; continuous: boolean; interimResults: boolean; processLocally?: boolean;
  onresult: ((e: HeardEvent) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void; stop(): void; abort(): void;
};
type Options = { langs: string[]; processLocally: boolean };
export type Engine = {
  new(): Recognition;
  available?: (o: Options) => Promise<"available" | "downloadable" | "downloading" | "unavailable">;
  install?: (o: Options) => Promise<boolean>;
};

// How dictation can run in this browser now:
// local     the browser turns speech into text on this computer;
// download  it can, once it has fetched its language pack (the person starts that);
// service   it can only send the sound to its maker's speech service (asked once in this browser);
// insecure  the page is not a secure one, so the browser keeps the microphone from it;
// none      the browser has no speech engine a page can use.
export type Way = "local" | "download" | "service" | "insecure" | "none";

export function engine(): Engine | null {
  const w = window as unknown as { SpeechRecognition?: Engine; webkitSpeechRecognition?: Engine };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export const language = () => navigator.language || "en-US";

export async function wayOf(): Promise<Way> {
  if (!window.isSecureContext) return "insecure";
  const e = engine();
  if (!e) return "none";
  if (!e.available) return "service";
  try {
    const a = await e.available({ langs: [language()], processLocally: true });
    return a === "available" ? "local" : a === "unavailable" ? "service" : "download";
  } catch {
    return "service";
  }
}

// The person said yes, in this browser, to the browser's speech service hearing what they say.
const SERVICE_OK = "workroom.dictation.service";
export const serviceAllowed = () => { try { return localStorage.getItem(SERVICE_OK) === "yes"; } catch { return false; } };
export const allowService = () => { try { localStorage.setItem(SERVICE_OK, "yes"); } catch { /* private mode: asked again next time */ } };

// The language pack for speech on this computer, fetched by the browser. It needs the person's click.
export async function install(): Promise<boolean> {
  const e = engine();
  if (!e?.install) return false;
  try { return await e.install({ langs: [language()], processLocally: true }); } catch { return false; }
}

// Words heard, joined to what the box holds: a space between, unless the box ends in one or is empty.
export function joinSpoken(box: string, heard: string): string {
  const said = heard.trim();
  if (!said) return box;
  if (!box) return said;
  return /\s$/.test(box) ? `${box}${said}` : `${box} ${said}`;
}

// What an error of the engine means for the person, or null for one that needs no word (the person stopped it).
export function trouble(error: string, way: Way): string | null {
  switch (error) {
    case "aborted": return null;
    case "no-speech": return "Heard nothing. Press the microphone and speak.";
    case "audio-capture": return "No microphone was found. Plug one in, or pick one in your system's sound settings.";
    case "not-allowed": return "The browser kept the microphone from this page. Allow it for this site in the address bar, then press the microphone again.";
    case "service-not-allowed": return way === "local" ? "The browser refused to turn speech into text on this computer." : "The browser refused its speech service to this page.";
    case "network": return "The browser's speech service could not be reached. Check the network, or use a browser that turns speech into text on this computer.";
    case "language-not-supported": return `The browser cannot turn ${language()} speech into text.`;
    default: return `Dictation stopped: ${error}.`;
  }
}

// One dictation at a time on the page: starting another, or sending a message, ends the one running, and what it was
// still hearing is dropped (a message sent is not added to afterwards).
let running: { abort(): void } | null = null;
export function stopDictation() { const r = running; running = null; r?.abort(); }

export type Listening = { finish(): void; abort(): void };

// Starts listening. Each piece the engine is sure of goes to `onWords`; what it is still hearing goes to `onHearing`;
// `onEnd` is told when it stops, with the trouble that stopped it, if any. `finish` is the person pressing the button
// again: the engine is let finish the last words. `abort` drops them.
export function listen(way: Way, on: { onWords(t: string): void; onHearing(t: string): void; onEnd(trouble: string | null): void }): Listening {
  stopDictation();
  const E = engine();
  if (!E) { on.onEnd(trouble("audio-capture", way)); return { finish() {}, abort() {} }; }
  const r = new E();
  r.lang = language();
  r.continuous = true;
  r.interimResults = true;
  if (way === "local") r.processLocally = true;
  let ended = false, why: string | null = null;
  const end = () => { if (ended) return; ended = true; if (running === me) running = null; on.onHearing(""); on.onEnd(why); };
  r.onresult = (e) => {
    if (ended) return;
    let hearing = "";
    for (let i = e.resultIndex; i < e.results.length; i++) {
      const res = e.results[i];
      if (res.isFinal) on.onWords(res[0]?.transcript ?? "");
      else hearing += res[0]?.transcript ?? "";
    }
    on.onHearing(hearing);
  };
  r.onerror = (e) => { why = trouble(e.error, way); };
  r.onend = end;
  const me = {
    finish: () => { try { r.stop(); } catch { end(); } },
    abort: () => { try { r.abort(); } catch { /* ended */ } end(); },
  };
  running = me;
  try { r.start(); } catch (e) { why = `Dictation could not start: ${(e as Error).message}`; end(); }
  return me;
}
