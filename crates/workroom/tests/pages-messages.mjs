// Messages between agents on the page: two items of one project, one stand-in agent messages the other, and both
// items' Messages tab show it (in, out, state, a link to the other item); a question starts the other agent, and its
// conversation shows that turn as started by the message, with a link back; a chain of agents answering each other is
// held, shows in the item's head, the side column and Needs you, opens its item on Messages from there (and only that
// item), and is released from the item's tab and dropped from Needs you (after a Keep it), each checked in the API;
// the setting's words in Settings; the agent's messages choice where the API has it; and a phone's width with nothing
// pushed out sideways.
//   node pages-messages.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep } from "./kitpage.mjs";

const w = await startWorkroom("pages-messages");
const { b, ok, get, post } = w;
const pid = w.project.id;
const box = (id) => get(`/api/tasks/${id}/messages`);
async function waitFor(fn, what, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(200);
  }
}
const idle = async (id) => (await get(`/api/tasks/${id}`)).task.state === "idle";
async function turn(id, text) {
  const before = (await get(`/api/tasks/${id}`)).turns.length;
  await post(`/api/tasks/${id}/prompt`, { text });
  await waitFor(async () => { const v = await get(`/api/tasks/${id}`); return v.task.state === "idle" && v.turns.length > before; }, `item ${id}'s turn`);
}
async function started(title) {
  const id = (await post("/api/tasks", { project_id: pid, title, prompt: "say ready" })).id;
  await post(`/api/tasks/${id}/start`);
  await waitFor(() => idle(id), `${title} to start`);
  return id;
}
async function openTab(id) {
  await b.goto(`${w.url}#task-${id}`);
  await b.wait(`#t-key[data-id="${id}"]`, 20000);
  await b.click('#tabs [data-tab="messages"]');
  await b.wait("#pane-messages #msg-list, #pane-messages #msg-peers", 20000);
}
const rowState = (id) => b.evaluate(`document.querySelector('#pane-messages li[data-message="${id}"]')?.dataset.state ?? ''`);
// Presses the button of the confirm dialog that says these words.
async function answer(words) {
  await b.until(`[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].some((e) => e.innerText.trim() === ${JSON.stringify(words)})`, `the ${words} button`);
  await b.evaluate(`[...document.querySelectorAll('[data-slot=alert-dialog-content] button')].find((e) => e.innerText.trim() === ${JSON.stringify(words)}).click()`);
  await sleep(300);
}
async function pick(css, words) {
  await b.click(`${css} button`);
  await b.until(`[...document.querySelectorAll('[data-slot=command-item]')].some((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)})`, `${words} in the menu`);
  await b.evaluate(`[...document.querySelectorAll('[data-slot=command-item]')].find((e) => e.innerText.split('\\n')[0].trim() === ${JSON.stringify(words)}).click()`);
  await sleep(200);
}
const heldFor = async (id, not = 0) => (await box(id)).messages.find((m) => m.state === "held" && m.dir === "in" && m.id !== not) ?? null;

try {
  const sec = await started("Security pass");
  const qa = await started("QA pass on the sign-in flow, every browser and the phone layout");

  // ---------------------------------------------------------------------------------------------- a note, both ways
  await turn(sec, `wr send_message {"to": ${qa}, "text": "The session cookie is not marked Secure.\\nPlease check it in your browser pass."}`);
  const note = (await box(qa)).messages.find((m) => m.dir === "in");
  ok(note?.state === "waiting" && note.from_task === sec, "the API holds the note, waiting for the recipient", JSON.stringify(note));
  await openTab(qa);
  await b.wait(`#pane-messages li[data-message="${note.id}"]`, 10000);
  let row = await b.text(`#pane-messages li[data-message="${note.id}"]`);
  ok(await b.evaluate(`document.querySelector('#pane-messages li[data-message="${note.id}"]').dataset.dir === 'in'`) && /From/.test(row) && /Security pass/.test(row)
    && /not marked Secure/.test(row) && /waiting/.test(row), "the recipient's Messages tab shows it received, from whom, its words and that it waits", row);
  ok(await b.evaluate(`!!document.querySelector('#pane-messages li[data-message="${note.id}"] a[href="#task-${sec}"]')`), "the sender's item is a link");
  ok(/Please check it/.test(row) && await b.evaluate(`getComputedStyle(document.querySelector('#pane-messages li[data-message="${note.id}"] p')).whiteSpace === 'pre-wrap'`),
    "its text keeps its lines and wraps", row);
  await openTab(sec);
  await b.wait(`#pane-messages li[data-message="${note.id}"]`, 10000);
  row = await b.text(`#pane-messages li[data-message="${note.id}"]`);
  ok(await b.evaluate(`document.querySelector('#pane-messages li[data-message="${note.id}"]').dataset.dir === 'out'`) && /To/.test(row) && /QA pass/.test(row)
    && await b.evaluate(`!!document.querySelector('#pane-messages li[data-message="${note.id}"] a[href="#task-${qa}"]')`), "the sender's tab shows it sent, with a link to the recipient", row);
  const peers = await b.text("#msg-peers");
  ok(await b.evaluate(`!!document.querySelector('#msg-peers li[data-peer="${qa}"] a[href="#task-${qa}"]')`) && /in your project/.test(peers) && /every other open item/.test(peers),
    "the items it can message are listed with their relation and the reach", peers);

  // ---------------------------------------------------------------------------------------------- a question wakes
  await openTab(qa);
  await turn(sec, `wr send_message {"to": ${qa}, "text": "say woken by a question", "needs_reply": true}`);
  const question = (await box(qa)).messages.find((m) => m.needs_reply && m.dir === "in");
  await waitFor(async () => (await box(qa)).messages.find((m) => m.id === question.id)?.state === "delivered", "the question to be given");
  await waitFor(() => idle(qa), "the woken turn to end");
  await b.until(`document.querySelector('#pane-messages li[data-message="${question.id}"]')?.dataset.state === 'delivered'`, "the row to say delivered", 10000);
  ok(/asks for an answer/.test(await b.text(`#pane-messages li[data-message="${question.id}"]`)) && await rowState(note.id) === "delivered",
    "live, without a reload, the question shows given and asking for an answer, and the note given with it", await b.text("#pane-messages"));
  await b.click('#tabs [data-tab="session"]');
  await b.wait(`#stream .event.wake a[href="#task-${sec}"]`, 20000);
  const wake = await b.text("#stream .event.wake");
  ok(/Started by (message #\d+|\d+ messages) from/.test(wake) && /item/.test(wake), "the conversation shows the turn the message started, with a link to the sender's item", wake);
  ok(/Sent a message to item/.test(await b.evaluate(`(() => { location.hash = 'task-${sec}'; return new Promise((r) => setTimeout(() => r(document.querySelector('#stream').innerText), 1500)); })()`)),
    "the sender's conversation says it sent a message, in words");

  // ---------------------------------------------------------------------------------------------- held, then released
  await turn(sec, `wr send_message {"to": ${qa}, "text": "bounce", "needs_reply": true}`);
  const held = await waitFor(() => heldFor(qa), "a held message");
  await waitFor(async () => (await idle(sec)) && (await idle(qa)), "both to rest");
  await openTab(qa);
  await b.wait(`#msg-held li[data-message="${held.id}"]`, 10000);
  row = await b.text(`#msg-held li[data-message="${held.id}"]`);
  ok(/held for you/.test(row) && /held: /.test(row) && await b.evaluate("!!document.querySelector('#msg-held .msg-release') && !!document.querySelector('#msg-held .msg-drop')"),
    "a held message shows why, with Release and Drop", row);
  ok(/message held/.test(await b.text("#t-held")) && (await b.text("#tab-messages-n")).trim() === "1", "the item's head and its tab say a message is held", await b.text("#t-held"));
  ok(/1 held/.test(await b.text(`#side [data-task="${qa}"]`)), "the side column marks the item", await b.text(`#side [data-task="${qa}"]`));
  await b.click(`#msg-held li[data-message="${held.id}"] .msg-release`);
  await waitFor(async () => (await box(qa)).messages.find((m) => m.id === held.id)?.state !== "held", "the release");
  const released = (await box(qa)).messages.find((m) => m.id === held.id);
  ok(["waiting", "delivered"].includes(released.state), "Release on the page lets it go in the API", JSON.stringify(released));
  const entries = (await get("/api/record")).entries;
  ok(entries.some((e) => e.action === "message.release" && e.detail.message === held.id && e.actor === "person"), "the release is in the record, as yours");

  // ---------------------------------------------------------------------------------------------- held again, dropped in Needs you
  const again = await waitFor(async () => (await heldFor(qa, held.id)) ?? (await heldFor(sec, held.id)), "the chain to be held again");
  await waitFor(async () => (await idle(sec)) && (await idle(qa)), "both to rest");
  await w.open("needs");
  await b.wait(`#needs-list .held-msg[data-message="${again.id}"]`, 10000);
  const card = await b.text(`#needs-list .held-msg[data-message="${again.id}"]`);
  ok(/message held/.test(card) && /bounce/.test(card) && /held: /.test(card), "Needs you lists the held message with its words and why", card);
  const st = await get("/api/state");
  ok((await b.text("#needs-count")).trim() === String(st.tasks.filter((t) => t.state === "idle").length + st.held_messages.length), "the side column's count takes the held message in", await b.text("#needs-count"));
  await w.shot("messages-needs.png");
  // Open its messages opens that item on its Messages tab, and only that one: an item or a quick chat opened after it
  // opens on its conversation.
  const onTab = () => b.evaluate("document.querySelector('#tabs button.on')?.dataset.tab ?? ''");
  await b.click(`#needs-list .held-msg[data-message="${again.id}"] .need-open-msgs`);
  await b.wait(`#t-key[data-id="${again.to_task}"]`, 20000);
  const first = await onTab();
  const other = again.to_task === qa ? sec : qa;
  await b.goto(`${w.url}#task-${other}`); await b.wait(`#t-key[data-id="${other}"]`, 20000);
  const later = await onTab();
  const quick = (await post("/api/chats", { title: "A quick one", prompt: "say Here it is." })).id;
  await b.goto(`${w.url}#task-${quick}`); await b.wait(`#t-key[data-id="${quick}"]`, 20000);
  await b.until("!document.querySelector('#tabs [data-tab=messages]')", "the chat's tabs", 10000);
  const chatTab = await onTab();
  const chatShown = await b.evaluate("!document.querySelector('#pane-session').hidden");
  ok(first === "messages" && later === "session" && chatTab === "session" && chatShown,
    "Open its messages opens its item on Messages, and an item or chat opened later on its conversation", JSON.stringify({ first, later, chatTab, chatShown }));
  await w.open("needs"); await b.wait(`#needs-list .held-msg[data-message="${again.id}"]`, 10000);
  await b.click(`#needs-list .held-msg[data-message="${again.id}"] .need-drop`);
  await answer("Keep it");
  ok((await box(again.to_task)).messages.find((m) => m.id === again.id).state === "held", "Drop asks first, and Keep it keeps it held");
  await b.click(`#needs-list .held-msg[data-message="${again.id}"] .need-drop`);
  await answer("Drop message");
  await waitFor(async () => (await box(again.to_task)).messages.find((m) => m.id === again.id)?.state === "dropped", "the drop");
  ok(true, "Drop from Needs you drops it in the API");
  await b.gone(`#needs-list .held-msg[data-message="${again.id}"]`, 10000);
  ok(true, "and its card goes");

  // ---------------------------------------------------------------------------------------------- the setting, the agent
  await b.click("#settings-open"); await b.wait('#settings .setting[data-key="messages.reach"]', 5000);
  const setting = await b.text('#settings .setting[data-key="messages.reach"]');
  ok(/Messages between agents/.test(setting) && /consent/.test(setting), "Settings names messages.reach in words, and says widening it asks again", setting);
  await b.click("#settings-close");
  await post("/api/agents", { name: "Careful reviewer", kind: "claude" });
  const listed = (await get("/api/agents")).agents.find((a) => a.id === "careful-reviewer");
  await w.open("agents");
  await b.click('[data-agent="careful-reviewer"] .ag-open'); await b.wait("#ag-form #ag-own", 5000);
  ok(listed && "messages" in listed, "the API gives each agent its messages word");
  await pick("#ag-messages", "Is messaged only");
  await b.click("#ag-save");
  await waitFor(async () => (await get("/api/agents")).agents.find((a) => a.id === "careful-reviewer")?.messages === "receive", "the agent's messages to be saved");
  ok(true, "the agent's messages choice is saved through the API");

  // ---------------------------------------------------------------------------------------------- a phone
  await b.viewport(390, 844);
  await openTab(qa);
  const over = await b.evaluate("Math.max(document.documentElement.scrollWidth - document.documentElement.clientWidth, document.querySelector('#pane-messages').scrollWidth - document.querySelector('#pane-messages').clientWidth)");
  ok(over <= 0, "on a phone, the Messages tab is not wider than the screen", `${over}px too wide`);
  await w.shot("messages-phone.png");
  await w.open("needs");
  const over2 = await b.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth");
  ok(over2 <= 0, "on a phone, Needs you is not wider than the screen", `${over2}px too wide`);
  await b.viewport();
} catch (e) {
  await w.done(e);
}
await w.done();
