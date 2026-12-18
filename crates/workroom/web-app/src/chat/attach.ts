// Files attached to a message, read as Workroom's prompt routes take them: one place for the reply box and New task.
// A picture a model reads goes as a picture, made no larger than models read; a text file goes as its words; any
// other file (a PDF, a spreadsheet, an archive) goes as its bytes, and the server saves it in the agent's work copy,
// under .workroom/attachments, and tells the agent where. The limits are the server's (engine/composer.rs).
export type Picked = { name: string; text?: string; type?: string; data?: string; url?: string; size: number; task?: number };

// At most this many files and pictures go with one message.
export const MAX_ATTACH = 6;
export const MAX_TEXT = 200 * 1024;
export const MAX_DOC = 1024 * 1024;
const MAX_IMAGE_B64 = 1_400_000;
const IMAGE = /^image\/(png|jpeg|gif|webp)$/;

// What the + menu says goes with a message.
export const attachWords = (images: boolean) => (images
  ? "Pictures and text go with the message; other files are saved in the work copy for the agent"
  : "Text goes with the message, other files are saved in the work copy; this agent does not take images");

async function shrink(file: File): Promise<string> {
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(1, 1568 / Math.max(bitmap.width, bitmap.height));
    if (scale === 1 && file.size < 900_000) return await dataUrl(file);
    const c = document.createElement("canvas");
    c.width = Math.round(bitmap.width * scale); c.height = Math.round(bitmap.height * scale);
    c.getContext("2d")!.drawImage(bitmap, 0, 0, c.width, c.height);
    return c.toDataURL("image/jpeg", 0.85);
  } finally {
    bitmap.close();
  }
}
const dataUrl = (file: Blob) => new Promise<string>((ok, bad) => { const r = new FileReader(); r.onload = () => ok(String(r.result)); r.onerror = () => bad(r.error); r.readAsDataURL(file); });

// Words, when the file is UTF-8 text with no NUL in it; else null.
async function words(file: File): Promise<string | null> {
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
    return text.includes("\0") ? null : text;
  } catch { return null; }
}

// Read a file the person attached. It throws, with the words to show, what cannot go.
export async function readAttachment(file: File, images: boolean): Promise<Picked> {
  const name = file.name || (IMAGE.test(file.type) ? "pasted-image.png" : "attachment");
  if (IMAGE.test(file.type)) {
    if (!images) throw new Error("This agent does not take images. Describe it in words, or attach a text file.");
    const url = await shrink(file);
    const data = url.split(",")[1] ?? "";
    if (data.length > MAX_IMAGE_B64) throw new Error(`${name} is too large, even made smaller.`);
    return { name, type: url.slice(5, url.indexOf(";")), data, url, size: data.length * 0.75 };
  }
  if (file.size > MAX_DOC) throw new Error(`${name} is larger than 1 MB. Put it in the project and point at it with @.`);
  const text = file.size <= MAX_TEXT ? await words(file) : null;
  if (text != null) return { name, text, size: file.size };
  // Neither words nor a picture this agent reads: its bytes, for the server to save in the work copy.
  const url = await dataUrl(file);
  return { name, type: file.type || "application/octet-stream", data: url.slice(url.indexOf(",") + 1), size: file.size };
}

// One attachment as the prompt routes take it.
export function wireOf(p: Picked): Record<string, unknown> {
  if (p.task != null) return { name: p.name, task: p.task };
  return p.text != null ? { name: p.name, text: p.text } : { name: p.name, type: p.type, data: p.data };
}

// The files a paste or a drop holds; none when it holds words alone.
export function filesIn(dt: DataTransfer | null | undefined): File[] {
  if (!dt) return [];
  return dt.files?.length ? [...dt.files] : [...(dt.items ?? [])].filter((i) => i.kind === "file").map((i) => i.getAsFile()).filter((f): f is File => !!f);
}

// The few letters a chip shows for a file that is not shown as its picture.
export const chipLetters = (name: string) => (name.split(".").pop() ?? "").slice(0, 3);
