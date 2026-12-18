// Dictation, as a person uses it: the microphone beside New task's prompt, the reply box of a task, a team chat's box
// and a board card's message; each press starts listening, what is being heard shows above the button, the words heard
// go into the box after what is there, and a second press stops. Sending a message stops it too, and nothing heard
// after is added. Where the browser can turn speech into text on the computer it is asked to; where it can only send
// the sound to its maker's service, the person is asked once in that browser; where it must first fetch its speech
// pack, the person starts that; where it has no engine, or the browser keeps the microphone, the panel says so.
// A headless browser has no microphone and no speech engine that hears anything, so a stand-in speech engine takes
// the place of the browser's own, as the stand-in agent takes the place of a real one: the test says what it heard.
// (The plain-http page, where the browser keeps the microphone from the page, is checked in pages-plain-http.mjs.)
//   node pages-dictation.mjs WORKROOM [PICTURE-FOLDER]
import { FITS, startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-dictation");
const { b, ok, get, post } = w;
const pid = w.project.id;
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");

// The stand-in for the browser's speech engine. What it can do is set in localStorage["fake-speech"]: local (on this
// computer), service (only its maker's service), download (on this computer once its pack is fetched) or none.
await b.onLoad(`(() => {
  const mode = () => localStorage.getItem('fake-speech') || 'local';
  if (mode() === 'none') {
    for (const k of ['SpeechRecognition', 'webkitSpeechRecognition']) Object.defineProperty(window, k, { value: undefined, configurable: true });
    return;
  }
  window.__speech = { started: [], live: null, installed: 0 };
  class Fake {
    constructor() { this.lang = ''; this.continuous = false; this.interimResults = false; this.processLocally = false; this.onresult = this.onerror = this.onend = null; }
    start() { window.__speech.started.push({ lang: this.lang, continuous: this.continuous, interim: this.interimResults, local: this.processLocally }); window.__speech.live = this; }
    // What the person says: words still being heard, or words the engine is sure of.
    hear(text, final) {
      const res = [{ transcript: text }]; res.isFinal = final;
      const results = [res];
      this.onresult?.({ resultIndex: 0, results });
    }
    fail(error) { this.onerror?.({ error }); this.end(); }
    end() { if (window.__speech.live !== this) return; window.__speech.live = null; this.onend?.(); }
    stop() { setTimeout(() => this.end(), 20); }
    abort() { this.end(); }
    static async available(o) {
      window.__speech.asked = o;
      const m = mode();
      return m === 'local' ? 'available' : m === 'download' ? (window.__speech.installed ? 'available' : 'downloadable') : 'unavailable';
    }
    static async install() { window.__speech.installed++; return true; }
  }
  Object.defineProperty(window, 'SpeechRecognition', { value: Fake, configurable: true });
  Object.defineProperty(window, 'webkitSpeechRecognition', { value: Fake, configurable: true });
})()`);
const hear = (text, final = true) => b.evaluate(`window.__speech.live?.hear(${JSON.stringify(text)}, ${final})`);
const live = () => b.evaluate("!!window.__speech?.live");
const panel = () => b.evaluate("document.querySelector('[data-mic-panel]')?.dataset.micPanel ?? ''");
const pressed = (css) => b.evaluate(`document.querySelector(${JSON.stringify(css)})?.getAttribute('aria-pressed')`);
const lastStart = () => b.evaluate("JSON.stringify(window.__speech.started.at(-1) ?? null)").then(JSON.parse);
// The stand-in is put in as a page loads, so a change of what it can do loads the page again.
const mode = async (m) => {
  await b.evaluate(`localStorage.setItem('fake-speech', ${JSON.stringify(m)})`);
  await b.send("Page.reload", {});
  await b.until("document.readyState === 'complete' && !!document.querySelector('#project-add')", "the page to load again", 60000);
};
const replyText = () => b.evaluate("document.querySelector('#followup')?.innerText.trim() ?? ''");

try {
  // ------------------------------------------------------------------------------------------- New task, on the computer
  await mode("local");
  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  ok(await b.evaluate("!!document.querySelector('#task-mic') && /Dictate/.test(document.querySelector('#task-mic').getAttribute('aria-label'))"),
    "New task has a microphone beside Attach files, named for what it does", await b.evaluate("document.querySelector('#task-mic')?.outerHTML ?? 'none'"));
  await b.click("#task-mic");
  await b.until("!!window.__speech.live", "listening to start", 5000).catch(() => {});
  const first = await lastStart();
  ok(await live() && first?.local === true && first.continuous === true && first.interim === true && !!first.lang,
    "pressed, it listens, asking the browser to turn speech into text on this computer, for as long as the person speaks", JSON.stringify(first));
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'listening'", "the listening panel", 5000).catch(() => {});
  ok(await panel() === "listening" && await pressed("#task-mic") === "true" && /on this computer/.test(await b.text("[data-mic-panel]")),
    "while it listens the button is pressed, and a panel above it says it listens on this computer", await b.text("[data-mic-panel]"));
  await hear("say fix the", false);
  await b.until("/say fix the/.test(document.querySelector('[data-mic-hearing]')?.innerText ?? '')", "the words being heard", 5000).catch(() => {});
  ok(/say fix the/.test(await b.text("[data-mic-hearing]")) && await b.evaluate("document.querySelector('#task-prompt').value") === "",
    "words still being heard show in the panel, not yet in the box", await b.text("[data-mic-hearing]"));
  await hear("say fix the login page");
  await b.until("document.querySelector('#task-prompt').value === 'say fix the login page'", "the words in the box", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#task-prompt').value") === "say fix the login page",
    "words the engine is sure of go into the prompt", await b.evaluate("document.querySelector('#task-prompt').value"));
  await w.shot("dictation-new-task-listening.png");
  await b.click("#task-mic");
  await b.until("!window.__speech.live && !document.querySelector('[data-mic-panel]')", "listening to stop", 5000).catch(() => {});
  ok(!(await live()) && await pressed("#task-mic") === "false" && await panel() === "",
    "pressed again, it stops, and the panel goes", `${await live()} ${await pressed("#task-mic")} ${await panel()}`);
  // Typed words and spoken words go together: what is said next follows what is there, after a space.
  await b.evaluate("(() => { const t = document.querySelector('#task-prompt'); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()");
  await b.send("Input.insertText", { text: " now" });
  await b.click("#task-mic");
  await b.until("!!window.__speech.live", "listening again", 5000);
  await hear("and add a test");
  await b.click("#task-mic");
  await b.until("!window.__speech.live", "listening to stop", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#task-prompt').value") === "say fix the login page now and add a test",
    "what is said next joins what is in the box, typed words included, after a space", await b.evaluate("document.querySelector('#task-prompt').value"));
  await b.type("#task-title", "Dictated task");
  await b.click("#task-create");
  await b.until("document.querySelector('#task-dialog').hidden && !!document.querySelector('#act-start')", "the new task's page", 20000);
  const t = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  ok((await get(`/api/tasks/${t}`)).task.prompt === "say fix the login page now and add a test", "the task is made with the dictated prompt", JSON.stringify((await get(`/api/tasks/${t}`)).task.prompt));

  // ------------------------------------------------------------------------------------------------- the reply box
  await b.click("#act-start");
  await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state === "idle" && says(v).length && v; }, "the first turn", 60000);
  await b.wait("#cm-mic", 10000);
  await b.click("#cm-mic");
  await b.until("!!window.__speech.live", "listening in the reply box", 5000);
  await hear("say spoken reply");
  await b.until("/say spoken reply/.test(document.querySelector('#followup')?.innerText ?? '')", "the words in the reply box", 5000).catch(() => {});
  ok(await replyText() === "say spoken reply" && await pressed("#cm-mic") === "true",
    "the task's reply box has the microphone too, and the words heard go into it", await replyText());
  await w.shot("dictation-reply-listening.png");
  // Send while it listens: it stops, and words heard after are not added to the emptied box.
  await b.click("#followup-send");
  await b.until("!window.__speech.live", "sending to stop listening", 5000).catch(() => {});
  ok(!(await live()) && await pressed("#cm-mic") === "false", "sending the message stops listening", String(await live()));
  await hear("late words");
  const replied = await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return says(v).includes("spoken reply") && v; }, "the agent's answer to the dictated message", 60000);
  ok(says(replied).includes("spoken reply") && !/late words/.test(await replyText()),
    "the dictated message reaches the agent, and nothing heard after the send is put in the box", `${says(replied).join(" | ")} || ${await replyText()}`);

  // ------------------------------------------------------------------------------------------------- a board card
  await w.open("board");
  await b.wait(`[data-card="${t}"] a[href="#task-${t}"]`, 20000);
  await b.click(`[data-card="${t}"] a[href="#task-${t}"]`);
  await b.wait("#cp-mic", 10000);
  await b.click("#cp-mic");
  await b.until("!!window.__speech.live", "listening in the card", 5000);
  await hear("one more thing");
  await b.click("#cp-mic");
  await b.until("!window.__speech.live", "the card's mic to stop", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#cp-text').value") === "one more thing", "a board card's message box has the microphone, and the words heard go into it",
    await b.evaluate("document.querySelector('#cp-text').value"));
  await b.key("Escape");

  // ------------------------------------------------------------------------------------------------- a team chat
  await post("/api/orgs/default/agents", { name: "Planner", kind: "claude", about: "Breaks a goal into steps", instructions: "plan" });
  await post("/api/orgs/default/agents", { name: "Writer", kind: "claude", about: "Drafts the words", instructions: "write" });
  await post("/api/rooms", { name: "Dictated room", agents: ["planner", "writer"] });
  const room = (await get("/api/rooms")).rooms[0].id;
  await b.goto(`${w.url}#team/${room}`);
  await b.wait("#room-mic", 15000);
  await b.click("#room-mic");
  await b.until("!!window.__speech.live", "listening in the team chat", 5000);
  await hear("say hello team");
  await b.click("#room-mic");
  await b.until("!window.__speech.live", "the room's mic to stop", 5000).catch(() => {});
  ok(await b.evaluate("document.querySelector('#room-text').value") === "say hello team", "a team chat's box has the microphone, and the words heard go into it",
    await b.evaluate("document.querySelector('#room-text').value"));
  await b.click("#room-send");
  const answered = await waitFor(async () => { const v = await get(`/api/rooms/${room}`); return v.lines.some((l) => l.who === "agent" && l.text === "hello team") && v; }, "the team's answer", 60000);
  ok(answered.lines.some((l) => l.who === "person" || /say hello team/.test(l.text)), "the dictated message is sent to the team", JSON.stringify(answered.lines.map((l) => [l.who, l.text])));

  // ------------------------------------------------------------------- the browser can only use its maker's service
  await mode("service");
  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  const before = await b.evaluate("window.__speech.started.length");
  await b.click("#task-mic");
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'service'", "the question about the service", 5000).catch(() => {});
  ok(await panel() === "service" && !(await live()) && await b.evaluate("window.__speech.started.length") === before && /speech service/.test(await b.text("[data-mic-panel]")),
    "where the browser cannot hear on the computer, it asks before sending the voice to the browser's service, and listens to nothing yet", await b.text("[data-mic-panel]"));
  await w.shot("dictation-ask-service.png");
  await b.click("[data-mic-allow]");
  await b.until("!!window.__speech.live", "listening through the service", 5000).catch(() => {});
  ok(await live() && (await lastStart()).local === false && /speech service/.test(await b.text("[data-mic-panel]")),
    "said yes, it listens through the browser's service, and the panel says so", await b.text("[data-mic-panel]"));
  await b.click("#task-mic");
  await b.until("!window.__speech.live", "stop", 5000).catch(() => {});
  await b.click("#task-mic");
  await b.until("!!window.__speech.live", "listening without asking again", 5000).catch(() => {});
  ok(await live(), "it asks once in each browser: the next press listens at once");
  await b.click("#task-mic");
  await b.until("!window.__speech.live", "stop", 5000).catch(() => {});

  // -------------------------------------------------------------------------- the speech pack is fetched first
  await mode("download");
  await b.evaluate("localStorage.removeItem('workroom.dictation.service')");
  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.click("#task-mic");
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'download'", "the offer to fetch the pack", 5000).catch(() => {});
  ok(await panel() === "download" && !(await live()), "where the browser can hear on the computer once it fetches its speech pack, it offers that first", await b.text("[data-mic-panel]"));
  await b.click("[data-mic-fetch]");
  await b.until("!!window.__speech.live", "listening after the fetch", 5000).catch(() => {});
  ok(await b.evaluate("window.__speech.installed") === 1 && await live() && (await lastStart()).local === true,
    "Fetch it has the browser fetch the pack, then it listens on this computer", JSON.stringify(await lastStart()));

  // ------------------------------------------------------------------------------- the microphone is refused
  await b.evaluate("window.__speech.live.fail('not-allowed')");
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'trouble'", "the refusal", 5000).catch(() => {});
  ok(await panel() === "trouble" && /Allow it for this site/.test(await b.text("[data-mic-panel]")) && await pressed("#task-mic") === "false",
    "when the browser keeps the microphone from the page, the panel says how to allow it", await b.text("[data-mic-panel]"));
  await b.key("Escape");

  // ------------------------------------------------------------------------------------------- no engine at all
  await mode("none");
  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.click("#task-mic");
  await b.until("document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'none'", "the panel", 5000).catch(() => {});
  ok(await panel() === "none" && /Chrome, Edge and Safari/.test(await b.text("[data-mic-panel]")),
    "in a browser with no speech engine, the microphone says so and names browsers that have one", await b.text("[data-mic-panel]"));
  await b.key("Escape");

  // ------------------------------------------------------------------------------------------------- on a phone
  await mode("local");
  await b.viewport(390, 844);
  await b.goto(`${w.url}#task-${t}`);
  await b.wait("#cm-mic", 15000);
  await b.click("#cm-mic");
  await b.until("!!window.__speech.live && document.querySelector('[data-mic-panel]')?.dataset.micPanel === 'listening'", "listening on a phone", 5000).catch(() => {});
  const inView = await b.evaluate(`(() => { const r = document.querySelector('[data-mic-panel]').getBoundingClientRect(); const m = document.querySelector('#cm-mic').getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.top >= 0 && m.width >= 32 && m.right <= innerWidth; })()`);
  ok(inView && await b.evaluate(FITS), "on a phone the microphone is in the reply box's bar, and its panel stays on the screen", String(inView));
  await w.shot("dictation-phone.png");
  await b.click("#cm-mic");
  await b.viewport();
} catch (e) {
  await w.done(e);
}
await w.done();
