// Attachments in New task (issue 250), as a person adds them: a file picked through Attach files, a picture pasted into
// the prompt and a file dropped on the form, each shown as a chip that can be taken off again. The task keeps them
// with its prompt until it starts, and its first message goes with them: the picture and the text file in the
// message, the PDF saved in the agent's work copy, whose path the agent is told. The reply box takes such a file too.
//   node pages-attach.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom, waitFor } from "./kitpage.mjs";
import fs from "node:fs";

const w = await startWorkroom("pages-attach");
const { b, ok, get } = w;
const chip = (where, name) => `[...document.querySelectorAll(${JSON.stringify(`${where} .cm-chip`)})].some((e) => e.innerText.includes(${JSON.stringify(name)}))`;
const says = (v) => v.events.filter((e) => e.kind === "say").map((e) => e.data.text ?? "");

try {
  const pdf = Buffer.concat([Buffer.from("%PDF-1.7\n"), Buffer.from([0, 1, 2, 0xff]), Buffer.from(" not text\n%%EOF\n")]);
  fs.writeFileSync(`${w.base}/report.pdf`, pdf);
  fs.writeFileSync(`${w.base}/notes.txt`, "remember the fern\n");

  await w.open("overview");
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.type("#task-prompt", "attached\nblocks");
  await b.type("#task-title", "Read the report");

  // Attach files opens the browser's file chooser; both files picked there are chips.
  await b.send("Page.setInterceptFileChooserDialog", { enabled: true });
  const chooser = b.next("Page.fileChooserOpened");
  await b.tap("#task-attach");
  const { backendNodeId, mode } = await chooser;
  await b.send("DOM.setFileInputFiles", { files: [`${w.base}/report.pdf`, `${w.base}/notes.txt`], backendNodeId });
  await b.send("Page.setInterceptFileChooserDialog", { enabled: false });
  await b.until(`${chip("#task-chips", "report.pdf")} && ${chip("#task-chips", "notes.txt")}`, "the picked files' chips", 5000).catch(() => {});
  ok(mode === "selectMultiple" && await b.evaluate(chip("#task-chips", "report.pdf")) && await b.evaluate(chip("#task-chips", "notes.txt")),
    "Attach files in New task opens the file chooser, and a PDF and a text file picked there are chips", `${mode} ${await b.text("#task-chips")}`);

  // A picture pasted into the prompt is attached, and adds no words — even when crypto.randomUUID is unavailable
  // (plain-HTTP non-localhost origins).
  await b.evaluate(`(async () => {
    const desc = Object.getOwnPropertyDescriptor(Crypto.prototype, 'randomUUID');
    Object.defineProperty(Crypto.prototype, 'randomUUID', { value: undefined, configurable: true });
    try {
      const c = document.createElement('canvas'); c.width = 4; c.height = 4; c.getContext('2d').fillRect(0, 0, 4, 4);
      const png = await new Promise((r) => c.toBlob(r, 'image/png'));
      const dt = new DataTransfer(); dt.items.add(new File([png], 'pasted-picture.png', { type: 'image/png' }));
      const t = document.querySelector('#task-prompt'); t.focus();
      t.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
      await new Promise((r) => setTimeout(r, 150));
    } finally {
      if (desc) Object.defineProperty(Crypto.prototype, 'randomUUID', desc);
    }
  })()`);
  await b.until(chip("#task-chips", "pasted-picture.png"), "the pasted picture's chip", 5000).catch(() => {});
  ok(await b.evaluate("[...document.querySelectorAll('#task-chips .cm-chip')].some((e) => e.innerText.includes('pasted-picture.png') && !!e.querySelector('img'))")
    && await b.evaluate("document.querySelector('#task-prompt').value") === "attached\nblocks",
    "a picture pasted into the prompt is attached without crypto.randomUUID, shown as the picture, and adds no words", await b.text("#task-chips"));

  // A file dropped on the form is attached too; its × takes it off again.
  await b.evaluate(`(() => {
    const dt = new DataTransfer(); dt.items.add(new File(['name,kind\\nfern,plant\\n'], 'dropped.csv', { type: 'text/csv' }));
    const at = document.querySelector('#task-prompt');
    at.dispatchEvent(new DragEvent('dragover', { dataTransfer: dt, bubbles: true, cancelable: true }));
    at.dispatchEvent(new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }));
  })()`);
  await b.until(chip("#task-chips", "dropped.csv"), "the dropped file's chip", 5000).catch(() => {});
  ok(await b.evaluate(chip("#task-chips", "dropped.csv")), "a file dropped on the New task form is attached", await b.text("#task-chips"));
  await b.click('#task-chips button[aria-label="Take dropped.csv off the prompt"]');
  ok(!(await b.evaluate(chip("#task-chips", "dropped.csv"))) && await b.evaluate("document.querySelectorAll('#task-chips .cm-chip').length") === 3,
    "an attachment is taken off the prompt with its ×", await b.text("#task-chips"));
  await w.shot("new-task-attachments.png");

  // Made: the task keeps them with its prompt, and its page shows them before it starts.
  await b.click("#task-create");
  await b.until("document.querySelector('#task-dialog').hidden && !!document.querySelector('#prompt-attachments')", "the new task's page", 20000);
  const t = Number(await b.evaluate("document.querySelector('#t-key').dataset.id"));
  const before = await b.text("#prompt-attachments");
  ok(/report\.pdf/.test(before) && /notes\.txt/.test(before) && /pasted-picture\.png/.test(before) && !/dropped\.csv/.test(before),
    "the task made has the attachments with its prompt, shown on its page before it starts", before);

  // Started: the first message shows them, and the agent is given each.
  await b.click("#act-start");
  const v = await waitFor(async () => { const v = await get(`/api/tasks/${t}`); return v.task.state === "idle" && says(v).some((x) => x.startsWith("text parts")) && v; }, "the first turn", 60000);
  await b.until("!!document.querySelector('#stream [data-kind=prompt] .sent-with')", "the first message's attachments", 10000).catch(() => {});
  const first = await b.text("#stream [data-kind=prompt] .sent-with");
  ok(/report\.pdf/.test(first) && /notes\.txt/.test(first) && /pasted-picture\.png/.test(first),
    "the started task's first message shows what was attached in New task", first);
  const title = await b.evaluate("[...document.querySelectorAll('#stream [data-kind=prompt] .sent-with .cm-chip')].find((e) => e.innerText.includes('report.pdf'))?.title ?? ''");
  ok(/saved in the work copy at \.workroom\/attachments\/report\.pdf/.test(title), "the saved file's chip says where it is in the work copy", title);
  const heard = says(v);
  const att = heard.find((x) => x.startsWith("attached:")) ?? "";
  const blocks = heard.find((x) => x.startsWith("text parts")) ?? "";
  ok(att.includes(`report.pdf at .workroom/attachments/report.pdf: ${pdf.length} bytes`) && att.includes("notes.txt in the message") && /images: image\/png/.test(blocks),
    "the agent is told the PDF's path in its working folder, where it is whole, with the text file in the message and the picture as a picture", `${att} | ${blocks}`);
} catch (e) { await w.done(e); }
await w.done();
