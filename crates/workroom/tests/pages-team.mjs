// Team chats on the page: a new one is made from the left column with two agents of the organization; a message to
// everyone is answered by each agent in turn, and the answers show as Markdown; an @ chip asks one agent; Stop ends a
// round; the agents' own chats are the room's, not quick chats; the room is in the address. Then the room on a
// desktop and a phone, light and dark: readable, and nothing pushed out sideways.
//   node pages-team.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, sleep, waitFor } from "./kitpage.mjs";

const w = await startWorkroom("pages-team");
const { b, ok, get, post } = w;
const room = (id) => get(`/api/rooms/${id}`);
const settled = (v) => v.answering === null && v.next.length === 0 && v.lines.length && v.lines.at(-1).who === "workroom";
// Contrast of the room's title against the room: WCAG's ratio of their luminances.
const CONTRAST = `(() => {
  const rgb = (c) => { const x = document.createElement('canvas').getContext('2d'); x.fillStyle = c; x.fillRect(0, 0, 1, 1); return [...x.getImageData(0, 0, 1, 1).data].slice(0, 3); };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const p = document.querySelector('#room');
  const t = p.querySelector('#room-title');
  const [a, z] = [lum(rgb(getComputedStyle(t).color)), lum(rgb(getComputedStyle(p).backgroundColor))].sort((x, y) => y - x);
  return Math.round(((a + 0.05) / (z + 0.05)) * 10) / 10;
})()`;

// The ids used more than once on the page: a test, a label's for= and a link's # find only the first.
const TWICE = `JSON.stringify((() => { const n = {}; for (const e of document.querySelectorAll('[id]')) n[e.id] = (n[e.id] ?? 0) + 1; return Object.keys(n).filter((k) => n[k] > 1); })())`;

try {
  // A model server on this machine, as on a machine with only a local model. The planner runs as it, and reaches
  // that server alone, not what Claude Code's own login reaches.
  await post("/api/accounts", { id: "qwen-here", kind: "claude", label: "Qwen on this machine", base_url: "http://127.0.0.1:8019", model: "qwen", offer: true });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  for (const [name, about] of [["Planner", "Breaks a goal into steps"], ["Writer", "Drafts the words"], ["Checker", "Reads for mistakes"]]) {
    await post("/api/orgs/default/agents", { name, kind: "claude", about, instructions: `${name.toLowerCase()}-rule`, ...(name === "Planner" ? { account: "qwen-here" } : {}) });
  }

  // ----------------------------------------------------------------------------------------------- the empty page
  await w.open("team");
  ok(/Team chats/.test(await b.text("#view-team")) && /No team chat yet/.test(await b.text("#view-team")),
    "the page opens with its title, and says how to start when there is no team chat", (await b.text("#view-team")).slice(0, 300));
  ok(/Talk with several agents/.test(await b.text("#team-chats")), "the left column offers team chats");
  ok(await b.evaluate(TWICE) === "[]" && await b.evaluate(`!!document.querySelector('#team-new') && !!document.querySelector('#team-new-empty')`),
    "the head's and the empty page's New team chat each have an id of their own, and no id is used twice", await b.evaluate(TWICE));
  await b.click("#team-new-empty");
  await b.wait("#team-form", 10000);
  await b.key("Escape");
  await b.gone("#team-form", 5000);
  ok(true, "the empty page's New team chat opens the form, and Escape closes it");

  // ------------------------------------------------------------------------------------- a new one, from the column
  await b.click("#team-new-side");
  await b.wait("#team-form", 10000);
  await b.wait("#team-agents [data-pick=planner]", 15000);
  await b.click("#team-agents [data-pick=planner]");
  await b.click("#team-make");
  await b.wait("#team-why", 5000);
  ok(/at least 2 agents/.test(await b.text("#team-why")) && (await get("/api/rooms")).rooms.length === 0,
    "with one agent picked, Make it says what is missing and makes nothing", await b.text("#team-why"));
  await b.click("#team-agents [data-pick=writer]");
  ok(await b.evaluate(`document.querySelector('#team-agents [data-pick=writer]').getAttribute('aria-pressed') === 'true'`)
    && /2 of 6/.test(await b.text("#team-form")), "picked agents are marked, and the count says how many of six", await b.text("#team-form"));
  await b.type("#team-name", "Spring newsletter");
  await b.click("#team-make");
  await b.wait("#room #room-title", 15000);
  const listed = (await get("/api/rooms")).rooms;
  const id = listed[0]?.id;
  ok(listed.length === 1 && listed[0].name === "Spring newsletter" && listed[0].agents.map((a) => a.id).join() === "planner,writer",
    "Make it makes the team chat with the agents in the order picked", JSON.stringify(listed));
  ok((await b.evaluate("location.hash")) === `#team/${id}` && (await b.text("#room-title")) === "Spring newsletter",
    "the new team chat opens, and its address names it", await b.evaluate("location.hash"));
  ok(/Planner/.test(await b.text("#room-agents")) && /@writer/.test(await b.text("#room-agents")) && /Nothing said yet/.test(await b.text("#room-lines")),
    "the room shows its agents with their handles, and that nothing is said yet", await b.text("#room-agents"));
  await b.until(`!!document.querySelector('#team-chats [data-room="${id}"]')`, "the room in the column", 10000).catch(() => {});
  ok(await b.evaluate(`!!document.querySelector('#team-chats [data-room="${id}"]')`), "the left column lists it under Team chats");

  // ---------------------------------------------------------------------------------- a message to everyone, then one
  await b.click("#room-send");
  ok(/Write something first/.test(await b.text("#room-say")), "Send with nothing written says what is missing");
  await b.type("#room-text", "md Here is **my** plan.");
  await b.click("#room-send");
  const first = await waitFor(async () => { const v = await room(id); return settled(v) ? v : null; }, "both agents to answer");
  ok(first.lines.filter((l) => l.who === "agent").map((l) => l.name).join() === "Planner,Writer",
    "a message to everyone is answered by each agent, in the order picked", JSON.stringify(first.lines.map((l) => [l.who, l.name, l.text])));
  await b.until(`document.querySelectorAll('#room-lines [data-line=agent]').length === 2 && /Settled/.test(document.querySelector('#room-lines').innerText)`, "the answers on the page", 15000).catch(() => {});
  ok(await b.evaluate(`[...document.querySelectorAll('#room-lines [data-line=agent] strong')].map((e) => e.innerText).join() === 'my,my'`),
    "the answers show in the room, as Markdown", await b.text("#room-lines"));
  ok(/Settled: nobody else was asked/.test(await b.text("#room-lines")) && /Nobody is answering/.test(await b.text("#room-status")),
    "the room says when the round has settled", await b.text("#room-status"));
  ok(await b.evaluate(`document.querySelector('#room-text').value === ''`), "the message box is emptied after sending");

  await b.click("#room-say [data-mention=writer]");
  ok(await b.evaluate(`document.querySelector('#room-text').value === '@writer '`), "an @ chip puts the agent's handle in the message", await b.evaluate(`document.querySelector('#room-text').value`));
  await b.type("#room-text", "@writer\nsay only the writer answers");
  await b.click("#room-send");
  const second = await waitFor(async () => { const v = await room(id); return v.lines.length > first.lines.length + 2 && settled(v) ? v : null; }, "the writer to answer");
  const newer = second.lines.slice(first.lines.length).filter((l) => l.who === "agent");
  ok(newer.length === 1 && newer[0].name === "Writer" && newer[0].text === "only the writer answers",
    "a message that @mentions one agent is answered by that agent alone", JSON.stringify(newer));

  // ------------------------------------------------------------------------------------------------------- Stop
  await b.type("#room-text", "sleep 30");
  await b.click("#room-send");
  await b.wait("#room-stop", 15000);
  await b.until(`/Planner/.test(document.querySelector('#room-status')?.innerText ?? '') && /is answering/.test(document.querySelector('#room-status')?.innerText ?? '')`, "the status", 15000).catch(() => {});
  ok(/Planner is answering; then Writer/.test(await b.text("#room-status")), "while one answers, the room says who answers now and who is next", await b.text("#room-status"));
  await w.shot?.("team-answering.png");
  await b.click("#room-stop");
  const stopped = await waitFor(async () => { const v = await room(id); return v.answering === null && v.lines.at(-1)?.text === "Stopped by you." ? v : null; }, "the stop");
  await b.until(`!document.querySelector('#room-stop')`, "Stop to go", 10000).catch(() => {});
  ok(stopped.next.length === 0 && !(await b.evaluate(`!!document.querySelector('#room-stop')`)) && /Stopped by you/.test(await b.text("#room-lines")),
    "Stop ends the round: nobody else is asked, and the room says so", await b.text("#room-status"));

  // ------------------------------------------------------------------------------- an agent that waits on the person
  // An agent whose turn waits on a request (here, to run a command) waits for the person: the room says so, not that it
  // answers, and shows the request with the agent's own chat's answers, so it is answered without leaving the room.
  await b.type("#room-text", "@planner\nbash touch asked-and-allowed.txt");
  await b.click("#room-send");
  await waitFor(async () => (await room(id)).agents.find((a) => a.id === "planner")?.waits_for_person, "the planner to ask");
  await b.until(`!!document.querySelector('#room-asks [data-asks=planner] .perm-allow')`, "the request in the room", 15000).catch(() => {});
  const status = await b.text("#room-status");
  ok(/Planner waits for you/.test(status) && !/is answering/.test(status), "an agent that waits on a request waits for you; the room does not say it is answering", status);
  const asks = await b.evaluate(`document.querySelector('#room-asks')?.innerText ?? ''`);
  ok(/Planner waits for you/.test(asks) && /wants to run a command/.test(asks) && /touch asked-and-allowed.txt/.test(asks),
    "the request is in the room, with what would run", asks);
  // Where it runs and what it reaches are the asking agent's own: its scratch folder in the team chat (a team chat has
  // no project), and, as Claude Code's command sandbox takes the network from its commands, no network for the
  // command, beside its account's places (the local server), not those of Claude Code's own login.
  const planner = (await room(id)).agents.find((a) => a.id === "planner").task;
  const pv = await get(`/api/tasks/${planner}`);
  ok(JSON.stringify(pv.network) === JSON.stringify(["127.0.0.1:8019"]) && JSON.stringify(pv.commands_network) === "[]",
    "the planner's chat runs as the local server and reaches it alone; its commands reach nothing", JSON.stringify([pv.network, pv.commands_network]));
  ok(/in its own scratch folder in this team chat, not in a project/.test(asks) && /with no network \(only the agent itself reaches 127\.0\.0\.1:8019\)/.test(asks)
    && !/copy of the project/.test(asks) && !/api\.anthropic\.com/.test(asks) && !/this chat's own/.test(asks),
    "the request says the command runs in the agent's scratch folder in the team chat with no network, and what the agent itself reaches", asks);
  ok(await b.evaluate(`(() => { const a = document.querySelector('#room-asks [data-asks=planner] .perm-allow')?.getBoundingClientRect(), l = document.querySelector('#room-lines').getBoundingClientRect(); return !!a && a.top >= l.top && a.bottom <= l.bottom + 1; })()`),
    "the room scrolls the request into view");
  await w.shot?.("team-asks.png");
  await b.click("#room-asks [data-asks=planner] .perm-allow");
  const allowed = await waitFor(async () => { const v = await room(id); return settled(v) && v.lines.some((l) => l.who === "agent" && /ran: touch asked-and-allowed.txt/.test(l.text)) ? v : null; }, "the planner to answer after Allow");
  await b.until(`!document.querySelector('#room-asks') && /Nobody is answering/.test(document.querySelector('#room-status').innerText)`, "the request to go", 15000).catch(() => {});
  ok(!allowed.agents.some((a) => a.waits_for_person) && !(await b.evaluate(`!!document.querySelector('#room-asks')`)) && /Nobody is answering/.test(await b.text("#room-status")),
    "Allow in the room answers the request: the agent goes on, and the request leaves the room", await b.text("#room-status"));

  // A request to start work on a plan is the same card in the room as in the agent's own chat: what it asks in words,
  // Start work and Keep planning, and no "always allow".
  await b.type("#room-text", "@planner\nplannone");
  await b.click("#room-send");
  await waitFor(async () => (await room(id)).agents.find((a) => a.id === "planner")?.waits_for_person, "the planner to ask to start");
  await b.until(`!!document.querySelector('#room-asks [data-asks=planner] .plan-start')`, "the plan card in the room", 15000).catch(() => {});
  const planCard = await b.evaluate(`document.querySelector('#room-asks [data-asks=planner] .plan')?.innerText ?? ''`);
  ok(/wants to start work on this plan/.test(planCard) && /No plan text was sent/.test(planCard) && !/ExitPlanMode/.test(planCard)
    && await b.evaluate(`!document.querySelector('#room-asks [data-asks=planner] .perm-more')`),
    "a request to start work on a plan is shown in the room as the plan card, not as a tool's permission", planCard);
  await b.click("#room-asks [data-asks=planner] .plan-start");
  await waitFor(async () => { const v = await room(id); return settled(v) && v.lines.some((l) => l.who === "agent" && /the plan was approved/.test(l.text)) ? v : null; }, "the planner to go on after Start work");

  // ----------------------------------------------------------------------------- the agents' chats are the room's
  const st = await get("/api/state");
  const chats = st.tasks.filter((t) => t.room === String(id)).map((t) => t.id);
  ok(chats.length === 2 && await b.evaluate(`![...document.querySelectorAll('#chats a, #chats [data-task]')].some((e) => ${JSON.stringify(chats)}.some((c) => (e.getAttribute('href') ?? e.dataset.task ?? '').includes(String(c))))`),
    "the agents' own chats are not listed with the quick chats", JSON.stringify(chats));
  await b.click(`#room-agents [data-agent=writer] a`);
  const writer = stopped.agents.find((a) => a.id === "writer").task;
  await b.wait(`#t-key[data-id="${writer}"]`, 20000);
  ok((await b.evaluate("location.hash")) === `#task-${writer}`, "an agent's chip opens that agent's own chat", await b.evaluate("location.hash"));
  await b.goto(`${w.url}#team/${id}`);
  await b.reload();
  await b.wait("#room #room-title", 15000);
  ok((await b.text("#room-title")) === "Spring newsletter" && (await b.evaluate(`document.querySelectorAll('#room-lines [data-line=agent]').length`)) >= 3,
    "a reload opens the same room with what was said");

  // ---------------------------------------------------------------------------------- a laptop's window, desktop
  // On a laptop's window (1366 by 768) a room with more said than fits is the whole height left under the page's head,
  // as on a phone: what was said scrolls on its own and the box and Send stay docked at the bottom, in view without
  // scrolling the page.
  await b.viewport(1366, 768, false);
  await b.goto(`${w.url}#team/${id}`);
  await b.reload();
  await b.wait("#room #room-title", 15000);
  await sleep(600);
  const dock = await b.evaluate(`(() => {
    const box = document.querySelector('#room-text').getBoundingClientRect(), send = document.querySelector('#room-send').getBoundingClientRect();
    const lines = document.querySelector('#room-lines'), main = document.querySelector('#main'), last = [...lines.querySelectorAll('li')].at(-1).getBoundingClientRect();
    return { list: !!document.querySelector('#rooms-list'), box: Math.round(box.bottom), send: Math.round(send.bottom), window: innerHeight,
      page: main.scrollHeight - main.clientHeight, lines: [lines.clientHeight, lines.scrollHeight], last: Math.round(last.bottom), linesEnd: Math.round(lines.getBoundingClientRect().bottom) };
  })()`);
  ok(dock.list && dock.box <= dock.window && dock.send <= dock.window, "desktop 1366x768: the message box and Send are in view, with the list of team chats beside the room", JSON.stringify(dock));
  ok(dock.page <= 1 && dock.lines[1] > dock.lines[0], "desktop 1366x768: the page does not scroll; what was said scrolls on its own", JSON.stringify(dock));
  ok(dock.last <= dock.linesEnd + 1, "desktop 1366x768: the last thing said is in view", JSON.stringify(dock));
  await w.shot?.("team-laptop.png");
  await b.viewport();

  // ------------------------------------------------------------------------------ desktop and phone, light and dark
  // The phone is an iPhone 13's window in Safari (390 by 664): the room, its box and the tab bar must all fit in it.
  for (const [size, wd, ht] of [["desktop", 1440, 900], ["phone", 390, 664]]) {
    for (const theme of ["light", "dark"]) {
      if (size === "phone") await b.viewport(wd, ht); else await b.viewport();
      await b.evaluate(`localStorage.setItem('workroom.theme', '${theme}')`);
      await b.goto(`${w.url}#team/${id}`);
      await b.reload();
      await b.wait("#room #room-title", 15000);
      await sleep(600);
      const dark = await b.evaluate("document.documentElement.classList.contains('dark')");
      ok(dark === (theme === "dark"), `${size} ${theme}: the page is in the ${theme} look`);
      const ratio = await b.evaluate(CONTRAST);
      ok(ratio >= 7, `${size} ${theme}: the room's title reads against the room (contrast ${ratio}:1)`, String(ratio));
      ok(await b.evaluate(`[...document.querySelectorAll('#room *')].every((e) => e.getBoundingClientRect().right <= innerWidth + 1)`),
        `${size} ${theme}: nothing in the room is pushed out sideways`);
      ok(await b.evaluate(`document.scrollingElement.scrollWidth <= innerWidth + 1`), `${size} ${theme}: the page does not scroll sideways`);
      ok(await b.evaluate(TWICE) === "[]", `${size} ${theme}: no id is used twice on the page`, await b.evaluate(TWICE));
      const listShown = await b.evaluate(`!!document.querySelector('#rooms-list')`);
      ok(size === "phone" ? !listShown : listShown, size === "phone" ? "phone: the open room takes the whole width, without the list beside it" : "desktop: the list of team chats stands beside the room");
      if (size === "phone") ok(await b.evaluate(`document.querySelector('#room-back')?.getAttribute('href') === '#team'`), "phone: the room has a way back to all team chats");
      if (size === "phone") {
        // As a task does: the room fills the frame above the tab bar, what was said scrolls on its own, and the box is
        // docked under it, in view without scrolling the page.
        const fit = await b.evaluate(`(() => {
          const box = document.querySelector('#room-say').getBoundingClientRect(), tab = document.querySelector('#tabbar').getBoundingClientRect();
          const lines = document.querySelector('#room-lines'), main = document.querySelector('#main'), last = [...lines.querySelectorAll('li')].at(-1).getBoundingClientRect();
          return { box: [Math.round(box.top), Math.round(box.bottom)], tab: Math.round(tab.top), tabShown: tab.height > 0, window: innerHeight,
            page: main.scrollHeight - main.clientHeight, lines: [lines.clientHeight, lines.scrollHeight], last: Math.round(last.bottom), linesEnd: Math.round(lines.getBoundingClientRect().bottom) };
        })()`);
        ok(fit.tabShown && fit.box[0] >= 0 && fit.box[1] <= fit.tab + 1, `phone ${theme}: the message box is in view, above the tab bar`, JSON.stringify(fit));
        ok(fit.page <= 1 && fit.lines[1] > fit.lines[0], `phone ${theme}: the page does not scroll; what was said scrolls on its own`, JSON.stringify(fit));
        ok(fit.last <= fit.linesEnd + 1, `phone ${theme}: the last thing said is in view`, JSON.stringify(fit));
      }
      const send = await b.evaluate(`(() => { const r = document.querySelector('#room-send').getBoundingClientRect(); return [r.width, r.height]; })()`);
      ok(send[1] >= 36, `${size} ${theme}: Send is big enough to press`, JSON.stringify(send));
      await w.shot?.(`team-${size}-${theme}.png`);
    }
  }
  await b.viewport();
} catch (e) { await w.done(e); }
await w.done();
