// Every place of the page at many window widths, as a narrow window, a phone, a tablet, a laptop with the browser zoomed
// in or out, and a wide screen show it: no words, controls or pictures drawn on top of each other, and nothing off the
// side (overlap.mjs). The pages hold rows of every kind first (accounts of each way with long names, agents, a
// workflow, tasks, a budget, a tool), so a column that a long name or a second badge would push over is there to see.
//   node pages-layout.mjs WORKROOM [PICTURE-FOLDER]     a picture of each place at each width goes to the folder
//   LAYOUT_ONLY="accounts,task 700,1024" node pages-layout.mjs WORKROOM    only those places (task: the task's page) and widths
import fs from "node:fs";
import path from "node:path";
import { startWorkroom, FITS, sleep } from "./kitpage.mjs";
import { OVERLAPS } from "./overlap.mjs";

const w = await startWorkroom("pages-layout");
const { b, ok, get, post } = w;

// [CSS width, height, what a person has there]. A browser zoomed to Z% shows a window W px wide as W / (Z / 100) CSS
// px: 1280 px at 125% is 1024, 1440 at 80% is 1800. The widths between 641 (the left column shows) and 1100 are where
// the column takes most of what the page has, so they come close together.
const SIZES = [
  [320, 640, "a small phone"], [390, 844, "a phone"], [600, 900, "a phone on its side"], [641, 900, "the narrowest window with the left column"],
  [700, 900, "a narrow window"], [768, 1000, "a tablet"], [820, 1000, "a narrow window"], [900, 1000, "half a laptop screen"],
  [1024, 900, "1280 px zoomed to 125%"], [1100, 900, "a small laptop"], [1180, 900, "a laptop"], [1280, 900, "a laptop"],
  [1440, 900, "a wide laptop"], [1571, 900, "1257 px zoomed to 80%"], [1920, 1080, "a wide screen"],
  [900, 1000, "half a laptop screen, the left column closed (Ctrl+B)", "closed"], [1180, 900, "a laptop, the left column closed (Ctrl+B)", "closed"],
];
// The left column opens and closes with Ctrl+B (or Cmd+B), as the shadcn sidebar does.
const toggleSide = () => b.evaluate("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', ctrlKey: true, bubbles: true }))");
// Every view the page has, as its router lists them, so a new place is checked from the day it is added.
const VIEWS = JSON.parse(/const VIEWS = (\[[^\]]*\])/.exec(fs.readFileSync(path.join(import.meta.dirname, "../web-app/src/lib/route.ts"), "utf8"))[1].replace(/\s+/g, " "));

try {
  // ---------------------------------------------------------------------------------------- rows of every kind
  await post("/api/accounts", { id: "second-plan", kind: "claude", label: "Second Claude plan for the weekend projects", login_dir: "~/logins/second-plan-weekend" });
  await post("/api/accounts", { id: "qwen-here", kind: "claude", label: "Qwen 4 on this machine", base_url: "http://127.0.0.1:8019", model: "qwen4-35b-a3b-ud-q4-k-xl", context_tokens: 131072, offer: true });
  await post("/api/accounts", { id: "api-key", kind: "claude", label: "Claude API key", api: "anthropic" });
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  for (const [name, about] of [["Planner", "Splits a goal into steps a person can check"], ["Careful reviewer with a long name", "Reads every change twice"], ["Writer", ""]]) {
    await post("/api/orgs/default/agents", { name, kind: "claude", about, ...(name === "Planner" ? { account: "qwen-here" } : {}) });
  }
  await post("/api/orgs/default/workflows", { text: [
    "schema: 1", "id: letters", "name: Letters to the neighbours", "start: todo", "", "steps:",
    "  - id: todo", "    name: To do", "    category: backlog",
    "  - id: drafting", "    name: Drafting", "    category: active",
    "  - id: sent", "    name: Sent", "    category: done", "",
  ].join("\n") });
  await post("/api/orgs/default/goals", { name: "Front-end design for the spring release", about: "One design system across every page" });
  await post("/api/budgets", { id: "each-item", scope: "item", measure: "turns", limit: "5", period: "day" });
  await post("/api/mcp", { id: "docs", command: "/bin/cat", args: ["--a-long-argument-that-goes-on", "and-on"] });
  // Offering an account and adding a tool change what "Before you start" says: it is read again.
  await post("/api/consent", { hash: (await get("/api/consent")).hash });
  const done = await post("/api/tasks", { project_id: w.project.id, title: "Write the spring letter to the neighbours about the garden and the fence", prompt: "md I drafted **three** paragraphs." });
  await post(`/api/tasks/${done.id}/start`);
  const busy = await post("/api/tasks", { project_id: w.project.id, title: "Keep the agent busy for a while", prompt: "sleep 600" });
  await post(`/api/tasks/${busy.id}/start`);
  for (let i = 0; i < 200; i++) { const v = await get(`/api/tasks/${done.id}`); if (v.turns?.length && v.turns[0].state !== "running") break; await sleep(100); }

  // ------------------------------------------------------------------------------------------- every place
  const [onlyViews, onlyWidths] = (process.env.LAYOUT_ONLY ?? "").split(" ").map((x) => (x ? x.split(",") : null));
  const places = [...VIEWS, `task-${done.id}`].filter((v) => !onlyViews || onlyViews.includes(v.replace(/-\d+$/, "")));
  const sizes = SIZES.filter(([width]) => !onlyWidths || onlyWidths.includes(String(width)));
  const found = new Map();
  for (const [width, height, what, side] of sizes) {
    await b.viewport(width, height, width < 641);
    if (side === "closed") { await toggleSide(); await b.until("document.querySelector('[data-slot=sidebar][data-state]')?.dataset.state === 'collapsed'", "the left column to close"); }
    for (const view of places) {
      await b.evaluate(`location.hash = ${JSON.stringify(view)}`);
      await b.until(`location.hash === '#${view}'`, view);
      await b.settle(); await sleep(150); await b.settle();
      // The whole of the scrolling part, a window's height at a time.
      const problems = new Set();
      const scroller = `(document.querySelector('#main') ?? document.scrollingElement)`;
      const steps = await b.evaluate(`Math.min(12, Math.ceil(${scroller}.scrollHeight / Math.max(1, ${scroller}.clientHeight)))`);
      for (let s = 0; s < steps; s++) {
        await b.evaluate(`${scroller}.scrollTop = ${s} * ${scroller}.clientHeight`);
        await sleep(60);
        for (const p of await b.evaluate(OVERLAPS)) problems.add(p);
      }
      await b.evaluate(`${scroller}.scrollTop = 0`); await b.settle();
      if (!(await b.evaluate(FITS))) problems.add("the page is wider than the window");
      if (problems.size) found.set(`${view} at ${width} px (${what})`, [...problems]);
      await w.shot(`${width}${side ? `-${side}` : ""}-${view}.png`);
    }
    if (side === "closed") await toggleSide();
  }
  for (const [where, problems] of found) ok(false, `nothing overlaps on ${where}`, problems.slice(0, 8).join(" | ") + (problems.length > 8 ? ` | and ${problems.length - 8} more` : ""));
  ok(found.size === 0, `nothing overlaps or runs off the side on ${places.length} places at ${sizes.length} sizes, ${Math.min(...sizes.map((x) => x[0]))} to ${Math.max(...sizes.map((x) => x[0]))} px wide`);
} catch (e) { await w.done(e); }
await w.done();
