// The reply box of work on a local-model account (Claude Code pointed at a model server of the person's own): its model
// menu offers the account's one model, never Claude Code's own list (Opus, Sonnet, Haiku), which the program reports
// when it is asked with no server and which would change nothing there. For a quick chat chosen to run on the account
// in the New quick chat dialog, and for a task on it that has not run yet (whose menu is what the account said when
// Workroom asked it).
//   node pages-local-models.mjs WORKROOM [PICTURE-FOLDER]
import http from "node:http";
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-local-models");
const { b, ok, get, post, choose } = w;
// A stand-in for a model server such as llama.cpp's: its list of models, and an answer to each message.
const server = http.createServer((req, res) => {
  req.resume();
  req.on("end", () => {
    const body = req.url === "/v1/models" ? { object: "list", data: [{ id: "qwen-4" }] }
      : { id: "msg", type: "message", role: "assistant", model: "qwen-4", content: [{ type: "text", text: "pong" }], stop_reason: "end_turn", stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } };
    res.writeHead(200, { "content-type": "application/json" }); res.end(JSON.stringify(body));
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const CLAUDE_OWN = /\b(Opus|Sonnet|Haiku)\b/;
// The reply box's model menu, opened as a finger opens it, read and closed again.
const modelMenu = async () => {
  await b.tap("#cm-model"); await b.wait("#cm-menu[data-menu=model]", 10000);
  const text = await b.text("#cm-menu");
  await b.tap("#cm-model"); await b.gone("#cm-menu", 5000);
  return text;
};

let error;
try {
  await post("/api/accounts", { id: "local", kind: "claude", label: "Qwen 4 on this machine", base_url: `http://127.0.0.1:${server.address().port}`, model: "qwen-4" });
  await post("/api/settings", { key: "agent.kinds", value: "local" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash }); // the account changed it
  // Workroom asks each agent what it offers when it starts, and again when an account is added.
  await waitFor(async () => (await get("/api/state")).agent_reports?.local?.probed, "the account's offer", 60000);
  // The page read the settings before the account came: it reads them again.
  await b.reload(); await w.open("overview");

  // A quick chat on the account, chosen as a person chooses it.
  await b.click("#chat-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.type("#task-prompt", "say hello from the chat");
  await b.click("#task-kind button"); await choose("Qwen 4 on this machine");
  await b.click("#task-create");
  await b.until("document.querySelector('#t-key')?.textContent === 'Quick chat' && !!document.querySelector('#cm-model')", "the chat to open", 20000);
  const chat = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  await waitFor(async () => { const v = await get(`/api/tasks/${chat}`); return v.task.state !== "working" && JSON.parse(v.task.agent_report || "{}").models; }, "the chat's turn", 60000);
  const inChat = await modelMenu();
  ok((await get(`/api/tasks/${chat}`)).task.kind === "local" && /qwen-4/.test(inChat) && !CLAUDE_OWN.test(inChat),
    "a quick chat run on a local-model account offers that account's one model in its reply box, none of Claude Code's own", inChat);

  // A task on the account that has not run yet: its menu is what the account said when it was asked.
  const t = await post("/api/tasks", { project_id: w.project.id, title: "Not started", prompt: "say hi", kind: "local" });
  await b.evaluate(`location.hash = 'task-${t.id}'`);
  await b.until(`document.querySelector('#t-key')?.dataset.id === '${t.id}' && !!document.querySelector('#cm-model')`, "the task to open", 20000);
  await b.settle();
  const fresh = await modelMenu();
  ok(/qwen-4/.test(fresh) && !CLAUDE_OWN.test(fresh), "a task on the account that has not run offers the same one model, as the account said when it was asked", fresh);
} catch (e) {
  error = e;
}
server.close();
await w.done(error);
