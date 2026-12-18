// Adding a folder of everyday files, not code (issue 253): a folder in Dropbox is named as synced before git starts
// tracking it, a large video is named, and the first commit leaves out what the system and office programs leave
// beside the files (.DS_Store, a Word lock file).
//   node pages-folders.mjs WORKROOM [PICTURE-FOLDER]
import { git, startWorkroom } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-folders");
const { b, ok } = w;

try {
  const notes = `${w.base}/Dropbox/field-notes`;
  fs.mkdirSync(notes, { recursive: true });
  fs.writeFileSync(`${notes}/chapter-one.md`, "It rained.\n");
  fs.writeFileSync(`${notes}/.DS_Store`, "x");
  fs.writeFileSync(`${notes}/~$chapter-two.docx`, "x");
  fs.writeFileSync(`${notes}/chapter-two.docx`, "x");
  const video = fs.openSync(`${notes}/interview.mov`, "w"); fs.ftruncateSync(video, 60 << 20); fs.closeSync(video);

  await w.open("tasks");
  await b.type("#project-path", notes); await b.click("#project-add");
  await b.wait("#project-check:not([hidden]) [data-check=sync]", 10000);
  const sync = await b.text("#pc-body [data-check=sync]");
  ok(/kept in sync by Dropbox/.test(sync) && /\.git/.test(sync), "before git starts tracking it, a folder in Dropbox is said to be synced, .git with it", sync);
  ok(/interview\.mov \(60 MB\)/.test(await b.text("#pc-body [data-check='large files']")), "a large video is named, with its size", await b.text("#pc-body"));
  ok(/^3 files/.test(await b.text("#pc-body [data-check=files] td")) && /\.DS_Store/.test(await b.text("#pc-body [data-check=files]")),
    "the first commit's count leaves out the system's and office programs' leftovers, and says so", await b.text("#pc-body [data-check=files]"));
  await w.shot("add-project-synced.png");
  ok(await b.text("#pc-add") === "Start tracking and add", "it can still be added: a risk to know, not a fault", await b.text("#pc-add"));
  await b.click("#pc-add");
  await b.until("document.querySelector('#project-check').hidden", "the project to be added", 20000);
  const tracked = git(notes, "ls-files").trim().split("\n");
  ok(JSON.stringify(tracked) === JSON.stringify(["chapter-one.md", "chapter-two.docx", "interview.mov"]), "the first commit leaves .DS_Store and the Word lock file out", tracked.join(", "));
} catch (e) { await w.done(e); }
await w.done();
