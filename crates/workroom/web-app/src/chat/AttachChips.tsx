// Files and pictures held for a message until it is sent, for every box that writes to an agent but the task's reply
// box (which keeps them in its composer): New task, a team chat and the board's card panel. A paste, a drop, the file
// chooser and a screenshot all come here; each is read as attach.ts says, and what cannot go is said in a toast. A
// held picture shows as itself, and opens larger when pressed.
import { useState, type ClipboardEvent, type DragEvent } from "react";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { newId } from "@/components/workbench/id";
import { toast } from "../shell/toast";
import { chipLetters, filesIn, MAX_ATTACH, readAttachment, wireOf, type Picked } from "./attach";
import { takeScreenshot } from "./screenshot";

export type Held = { key: string; p: Picked };

export function useHeld(what = "A message") {
  const [files, setFiles] = useState<Held[]>([]);
  const take = async (list: File[]) => {
    for (const file of list) {
      let p: Picked;
      try { p = await readAttachment(file); } catch (e) { toast((e as Error).message, true); continue; }
      // The key is made here, not in the updater: StrictMode runs an updater twice.
      const key = newId();
      setFiles((now) => {
        if (now.length >= MAX_ATTACH) { toast(`${what} takes at most ${MAX_ATTACH} files and pictures.`, true); return now; }
        return [...now, { key, p }];
      });
    }
  };
  return {
    files,
    take,
    remove: (key: string) => setFiles((now) => now.filter((f) => f.key !== key)),
    clear: () => setFiles([]),
    // What the prompt routes take.
    wire: () => files.map((f) => wireOf(f.p)),
    // A paste that holds files (a screenshot, a copied picture) attaches them; one of words alone is left to the box.
    onPaste: (e: ClipboardEvent) => { const list = filesIn(e.clipboardData); if (!list.length) return; e.preventDefault(); void take(list); },
    onDragOver: (e: DragEvent) => { if ([...e.dataTransfer.types].includes("Files")) { e.preventDefault(); e.dataTransfer.dropEffect = "copy"; } },
    onDrop: (e: DragEvent) => { const list = filesIn(e.dataTransfer); if (!list.length) return; e.preventDefault(); void take(list); },
    screenshot: async () => {
      try { const shot = await takeScreenshot(); if (shot) await take([shot]); } catch (e) { toast((e as Error).message, true); }
    },
  };
}

// A held picture, small; pressed, it opens as large as the window allows, to check what goes before it is sent.
export function Thumb({ url, name }: { url: string; name: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="cm-thumb" aria-label={`Look at ${name}`} title={`${name}: press to see it larger`} onClick={() => setOpen(true)}>
        <img src={url} alt="" />
      </button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="cm-preview w-auto max-w-[min(92vw,1200px)] sm:max-w-[min(92vw,1200px)]">
          <DialogTitle className="truncate pr-8">{name}</DialogTitle>
          <DialogDescription className="sr-only">The picture as it goes with the message</DialogDescription>
          <img src={url} alt={name} className="max-h-[78vh] max-w-full rounded-md object-contain" />
        </DialogContent>
      </Dialog>
    </>
  );
}

// The held files as chips, each with its × to take it off again.
export function Chips({ id, files, onRemove, off }: { id: string; files: Held[]; onRemove: (key: string) => void; off: string }) {
  return (
    <div id={id} className="cm-chips" hidden={!files.length}>
      {files.map(({ key, p }) => (
        <span key={key} className={p.url ? "cm-chip pic" : "cm-chip"} title={p.name}>
          {p.url ? <Thumb url={p.url} name={p.name} /> : <span className="ic">{chipLetters(p.name)}</span>}
          <span className="nm">{p.name}</span>
          <button type="button" aria-label={`Take ${p.name} off ${off}`} onClick={() => onRemove(key)}>×</button>
        </span>
      ))}
    </div>
  );
}
