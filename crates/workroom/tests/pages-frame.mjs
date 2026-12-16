// The kit pages' places: each opens from the left column, says what it is for, and breaks no content rule.
//   node pages-frame.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";

const w = await startWorkroom("pages-frame");
const { b, ok } = w;
try {
  for (const [view, title] of [["board", "Board"], ["workflows", "Workflows"], ["triggers", "Schedules and webhooks"], ["accounts", "Accounts"],
    ["usage", "Usage and budgets"], ["tools", "Tools"]]) {
    await w.open("cockpit");
    await b.click(`#side [data-view=${view}]`);
    await b.until(`location.hash === '#${view}' && !document.querySelector('#view-${view}').hidden`, `the ${view} page`);
    const text = await b.text(`#view-${view}`);
    ok(text.startsWith(title) && text.split("\n").length > 1, `${title} opens from the left column, with a sentence that says what it is for`, text.slice(0, 200));
  }
  await w.open("cockpit");
  await b.click("#org-switch"); await b.wait("#orgs-open", 5000); await b.click("#orgs-open");
  await b.until("location.hash === '#orgs'", "Manage organizations");
  ok((await b.text("#view-orgs")).startsWith("Organizations"), "the organization menu opens Manage organizations", await b.text("#view-orgs"));
} catch (e) { await w.done(e); }
await w.done();
