// The kit pages' places: each opens from the left column, says what it is for, and breaks no content rule.
//   node pages-frame.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-frame");
const { b, ok } = w;
try {
  for (const [view, title] of [["board", "Board"], ["workflows", "Workflows"], ["triggers", "Schedules and webhooks"], ["accounts", "Accounts"],
    ["usage", "Usage and budgets"], ["tools", "Tools"]]) {
    await w.open("overview");
    await b.click(`#side [data-view=${view}]`);
    await b.until(`location.hash === '#${view}' && !document.querySelector('#view-${view}').hidden`, `the ${view} page`);
    const text = await b.text(`#view-${view}`);
    ok(text.startsWith(title) && text.split("\n").length > 1, `${title} opens from the left column, with a sentence that says what it is for`, text.slice(0, 200));
  }
  // The Overview was called the Cockpit: it is called the Overview wherever the page names it, and a link kept from
  // before (#cockpit) opens it under its new address.
  await w.open("overview");
  const named = await b.evaluate(`[...document.querySelectorAll("#side [data-view=overview], #view-overview h1")].map((e) => e.textContent.trim())`);
  ok(named.length === 2 && named.every((t) => t === "Overview") && !/cockpit/i.test(await b.evaluate("document.body.innerText")),
    "the left column and the view's heading say Overview, and nothing on the page says Cockpit", JSON.stringify(named));
  await b.evaluate("location.hash = 'needs'"); await b.until("location.hash === '#needs'", "Needs you");
  await b.evaluate("location.hash = 'cockpit'");
  await b.until("location.hash === '#overview' && !document.querySelector('#view-overview').hidden", "the old #cockpit link to open the Overview");
  ok(true, "an old #cockpit link opens the Overview and the address reads #overview");
  await w.open("overview");
  await b.click("#org-switch"); await b.wait("#orgs-open", 5000); await b.click("#orgs-open");
  await b.until("location.hash === '#orgs'", "Manage organizations");
  ok((await b.text("#view-orgs")).startsWith("Organizations"), "the organization menu opens Manage organizations", await b.text("#view-orgs"));
} catch (e) { await w.done(e); }
await w.done();
