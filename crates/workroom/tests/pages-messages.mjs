// Messages between agents on the page: two items of one project, one stand-in agent messages the other, and both
// items' Messages tab show it (in, out, state, a link to the other item); a question starts the other agent, and its
// conversation shows that turn as started by the message, with a link back; a chain of agents answering each other is
// held, shows in the item's head, the side column and Needs you, opens its item on Messages from there (and only that
// item), and is released from the item's tab and dropped from Needs you (after a Keep it), each checked in the API;
// an ACP agent's question asked with Workroom's ask_user, answered on the question card with one tap; a no with words to an
// ACP agent that stops on it, its words sent next and its dropped calls shown as not run; a task an
// agent proposed, dismissed and started from Needs you; the setting's words in Settings; the agent's messages choice where the API has it; and a phone's width with nothing
// pushed out sideways.
//   node pages-messages.mjs WORKROOM [PICTURE-FOLDER]
import path from "node:path";
import { startWorkroom, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-messages");
const { b, ok, get, post, answer, pick } = w;
const pid = w.project.id;
const box = (id) => get(`/api/tasks/${id}/messages`);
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
  await b.evaluate(`location.hash = 'task-${sec}'`);
  await b.until("/Sent a message to item/.test(document.querySelector('#stream')?.innerText ?? '')", "the sender's conversation", 10000).catch(() => {});
  ok(/Sent a message to item/.test(await b.text("#stream")), "the sender's conversation says it sent a message, in words");

  // ---------------------------------------------------------------------------------------------- held, then released
  await turn(sec, `wr send_message {"to": ${qa}, "text": "bounce", "needs_reply": true}`);
  const held = await waitFor(() => heldFor(qa), "a held message");
  await waitFor(async () => (await idle(sec)) && (await idle(qa)), "both to rest");
  await openTab(qa);
  await b.wait(`#msg-held li[data-message="${held.id}"]`, 10000);
  row = await b.text(`#msg-held li[data-message="${held.id}"]`);
  // Why, in the person's words: what the agents did and what the person can do, not the sender's own words.
  ok(/held for you/.test(row) && /messages in a row went from agent to agent.*held for you: let it go or drop it/.test(row) && !/held: |the person lets/.test(row) && await b.evaluate("!!document.querySelector('#msg-held .msg-release') && !!document.querySelector('#msg-held .msg-drop')"),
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
  ok(/message held/.test(card) && /bounce/.test(card) && /held for you: let it go or drop it/.test(card) && !/held: /.test(card), "Needs you lists the held message with its words and why, in the person's words", card);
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
  await post("/api/orgs/default/agents", { name: "Careful reviewer", kind: "claude" });
  const listed = (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "careful-reviewer");
  await w.open("agents");
  await b.click('[data-agent="careful-reviewer"] .ag-open'); await b.wait("#ag-form #ag-own", 5000);
  ok(listed && "messages" in listed, "the API gives each agent its messages word");
  await pick("#ag-messages", "Is messaged only");
  await b.click("#ag-save");
  await waitFor(async () => (await get("/api/orgs/default/agents")).agents.find((a) => a.id === "careful-reviewer")?.messages === "receive", "the agent's messages to be saved");
  ok(true, "the agent's messages choice is saved through the API");

  // ---------------------------------------------------------------------------------------------- an ACP agent asks
  // An ACP agent has no question tool of its own: it asks with Workroom's ask_user, and the person answers it on the
  // same card as Claude Code's question, with one tap, while the agent's turn waits (#214).
  await post("/api/accounts", { id: "asker", label: "Asking agent", kind: "acp", program: path.join(import.meta.dirname, "fake_acp.py"), args: "acp --mcp-http", egress: "", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const asker = (await post("/api/tasks", { project_id: pid, title: "Pick a base", kind: "asker", prompt: 'wr ask_user {"question": "Which base?", "options": ["main", "next"]}\nsay going on' })).id;
  await post(`/api/tasks/${asker}/start`);
  await b.goto(`${w.url}#task-${asker}`);
  await b.wait(".question .q-option[data-label='next']", 30000);
  ok(/Which base\?/.test(await b.text(".question")), "the ACP agent's question shows on the question card, with its options", await b.text(".question"));
  await b.click(".question .q-option[data-label='next']");
  await waitFor(async () => (await get(`/api/tasks/${asker}`)).events.some((e) => e.kind === "say" && /going on/.test(e.data?.text ?? "")), "the agent to go on after the answer");
  const said = (await get(`/api/tasks/${asker}`)).events.filter((e) => e.kind === "say").map((e) => e.data.text).join("\n");
  ok(/ask_user said: The person answered: next/.test(said), "one tap on an option answers the ACP agent, in the same turn", said);
  await b.until("!document.querySelector('.question')", "the card to go once answered", 10000);
  ok(true, "the question card goes once it is answered");

  // ---------------------------------------------------------------------------------------------- a no with words
  // ACP carries no words with a refusal. "Say no, and why" says so on the card; the words go as the person's next
  // message, and an agent that stops on the no (as Antigravity CLI does, dropping the calls it had lined up) is not
  // shown as a failed turn: the dropped calls read "not run", not "failed".
  const stopper = (await post("/api/tasks", { project_id: pid, title: "Stop on no", kind: "asker", prompt: "stoponno\nbash echo first\nread a.txt\nread b.txt" })).id;
  await post(`/api/tasks/${stopper}/start`);
  await b.goto(`${w.url}#task-${stopper}`);
  await b.click(".ask-card.perm .perm-deny-note", 30000);
  await b.wait(".ask-card.perm .perm-why-later", 5000);
  ok(/Your words go to it as your next message/.test(await b.text(".ask-card.perm .perm-why-later")),
    "Say no, and why tells the person that this agent hears only the no now, and their words next", await b.text(".ask-card.perm"));
  await b.type(".ask-card.perm .perm-why", "hold on, I am updating the project");
  await b.click(".ask-card.perm .perm-deny-send");
  await waitFor(async () => { const v = await get(`/api/tasks/${stopper}`); return v.task.state === "idle" && v.events.filter((e) => e.kind === "prompt").length >= 2 && v.turns.every((t) => t.state !== "running"); },
    "the words to go to the agent as the next message, and its turn to end", 60000);
  const sent = (await get(`/api/tasks/${stopper}`)).events.filter((e) => e.kind === "prompt").map((e) => e.data);
  ok(sent[1]?.by === "person" && sent[1]?.text === "About the request I said no to (echo first): hold on, I am updating the project",
    "the words with the no went to the agent as the person's next message, naming the request", JSON.stringify(sent[1]));
  await b.until("[...document.querySelectorAll('.event')].some((e) => /stopped after you said no/.test(e.textContent))", "the line that says the agent stopped on the no", 10000);
  const conv = await b.evaluate("document.querySelector('#pane-conversation, .conversation, main')?.textContent ?? document.body.textContent");
  ok(!/The turn failed/.test(conv) && (await b.evaluate("document.querySelectorAll('.step[data-state=stopped]').length")) === 2
    && (await b.evaluate("document.querySelectorAll('.step[data-state=failed]').length")) === 0,
    "the turn that stopped on the no is not shown as failed, and the two calls it dropped read not run", conv.slice(0, 800));

  // ---------------------------------------------------------------------------------------------- a proposed task
  // An agent proposes follow-up tasks; they wait in Needs you, and nothing is made until the person presses Start (#256).
  const tasksBefore = (await get("/api/state")).tasks.length;
  await turn(sec, 'wr propose_task {"title": "Mark the session cookie Secure", "prompt": "say marking the cookie"}\nwr propose_task {"title": "Rotate the old keys", "prompt": "say rotating"}');
  const props = (await get("/api/state")).proposals;
  ok(props.length === 2 && (await get("/api/state")).tasks.length === tasksBefore, "the proposals wait for the person, and no task is made", JSON.stringify(props));
  await w.open("needs");
  const pcard = `#needs-list .proposal[data-proposal="${props[0].id}"]`;
  await b.wait(pcard, 10000);
  const pwords = await b.text(pcard);
  ok(/Mark the session cookie Secure/.test(pwords) && /Security pass/.test(pwords) && /say marking the cookie/.test(pwords) && /proposed task/.test(pwords),
    "Needs you shows each proposal with its title, the item it came from and what the agent would be told", pwords);
  await b.click(`#needs-list .proposal[data-proposal="${props[1].id}"] .proposal-dismiss`);
  await b.until(`!document.querySelector('#needs-list .proposal[data-proposal="${props[1].id}"]')`, "the dismissed proposal to go", 10000);
  await b.click(`${pcard} .proposal-start`);
  await b.until("/^#task-\\d+$/.test(location.hash)", "the started task to open", 15000);
  const made = (await get("/api/state")).tasks.find((t) => t.title === "Mark the session cookie Secure");
  await waitFor(() => idle(made.id), "the started task's turn");
  const madeSaid = (await get(`/api/tasks/${made.id}`)).events.filter((e) => e.kind === "say").map((e) => e.data.text).join("\n");
  ok(made && made.project_id === pid && /marking the cookie/.test(madeSaid) && (await get("/api/state")).proposals.length === 0,
    "Start makes the proposed task in its project and starts its agent; Dismiss makes none", JSON.stringify(made));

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
