// The microphone beside every box the person writes to an agent in (New task, the reply box, a team chat, a board
// card): press it, speak, and the words are written into the box, to read over and send. Press it again to stop.
// While it listens, a small panel above it shows what is being heard and where (on this computer, or the browser's
// speech service). Where it cannot listen, the same panel says why and what to do. dictation.ts does the listening.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Mic, Square } from "lucide-react";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { allowService, install, listen, serviceAllowed, wayOf, type Listening, type Way } from "./dictation";

// The button's look where the box is the kit's: a round icon button, quiet until pressed.
export const MIC_ROUND = "inline-flex size-9 shrink-0 items-center justify-center rounded-full text-muted-foreground transition-colors duration-(--wb-dur-micro) hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50";

type Panel = null | "listening" | "insecure" | "none" | "service" | "download" | "fetching" | { trouble: string };

// The panel leaves the box's words in sight: `side` and `align` place it, above a box at the foot of the page or below
// one at the top of a form, and `clear` names the box (an ancestor of the button, or an element by its selector) that
// a panel above is lifted clear of.
export function MicButton({ id, onWords, className, disabled, side = "top", align = "end", clear }: {
  id: string; onWords: (text: string) => void; className?: string; disabled?: boolean; side?: "top" | "bottom"; align?: "start" | "end"; clear?: string;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [offset, setOffset] = useState(6);
  const [panel, setPanel] = useState<Panel>(null);
  const [hearing, setHearing] = useState("");
  const [way, setWay] = useState<Way | null>(null);
  const job = useRef<Listening | null>(null);
  const words = useRef(onWords); words.current = onWords;
  // Leaving the box (a dialog closed, another task opened) stops listening, and drops what was not yet sure.
  useEffect(() => () => job.current?.abort(), []);

  const start = (w: Way) => {
    setWay(w);
    setPanel("listening");
    job.current = listen(w, {
      onWords: (t) => { if (t.trim()) words.current(t); },
      onHearing: setHearing,
      onEnd: (why) => { job.current = null; setPanel(why ? { trouble: why } : null); },
    });
  };
  const press = async () => {
    const at = trigger.current, box = clear && at ? at.closest(clear) ?? document.querySelector(clear) : null;
    setOffset(at && box && side === "top" ? Math.max(6, at.getBoundingClientRect().top - box.getBoundingClientRect().top + 6) : 6);
    if (job.current) { job.current.finish(); return; }
    if (panel) { setPanel(null); return; }
    const w = await wayOf();
    if (w === "local" || (w === "service" && serviceAllowed())) start(w);
    else setPanel(w);
  };
  const fetchPack = async () => {
    setPanel("fetching");
    if (await install()) start("local");
    else setPanel({ trouble: "The browser could not fetch its speech pack. Try again later, or use its speech service." });
  };
  const listening = panel === "listening";
  const where = way === "local" ? "on this computer" : "by your browser's speech service";
  return (
    <Popover open={panel !== null} onOpenChange={(open, d) => { if (!open && !listening && panel !== "fetching" && d.reason !== "trigger-press") setPanel(null); }}>
      <PopoverTrigger ref={trigger} id={id} type="button" disabled={disabled} data-mic={listening ? "on" : "off"} aria-pressed={listening}
        aria-label={listening ? "Stop dictating" : "Dictate: speak instead of typing"} title={listening ? "Stop dictating" : "Dictate: speak instead of typing"}
        onClick={(e) => { e.preventDefault(); void press(); }}
        className={cn("wb-press", className, listening && "text-destructive")}>
        {listening ? <Square className="size-3.5 fill-current" aria-hidden="true" /> : <Mic className="size-4" aria-hidden="true" />}
      </PopoverTrigger>
      <PopoverContent side={side} align={align} sideOffset={offset} initialFocus={!listening} finalFocus={false} data-mic-panel={typeof panel === "object" && panel ? "trouble" : panel ?? ""}
        className="wb-float w-80 max-w-[calc(100vw-2rem)] rounded-2xl p-3">
        {listening ? (
          <div role="status" aria-live="polite" className="flex flex-col gap-1.5">
            <p className="m-0 flex items-center gap-2 text-sm font-medium">
              <span className="wb-live size-2 shrink-0 rounded-full bg-destructive" aria-hidden="true" />Listening
              <span className="font-mono text-[11px] font-normal text-muted-foreground">{where}</span>
            </p>
            <p data-mic-hearing="" className="m-0 min-h-5 text-sm text-muted-foreground italic">{hearing || "Speak now. Your words go into the box as they are heard."}</p>
            <p className="m-0 text-[11px] text-muted-foreground">Press the microphone again to stop, then read it over and send.</p>
          </div>
        ) : panel === "insecure" ? (
          <Words title="The microphone needs a secure address">
            Browsers give the microphone only to a page at an https address, or at this computer's own address (localhost).
            This page is at <span className="font-mono">{location.host}</span> over plain http. Workroom serves https
            itself: on the computer it runs on, run <span className="font-mono">workroom config set https.serve on</span> and
            start it again, then open <span className="font-mono">/https</span> here to trust it once.
          </Words>
        ) : panel === "none" ? (
          <Words title="This browser cannot turn speech into text">
            It has no speech engine a page can use. Chrome, Edge and Safari have one.
          </Words>
        ) : panel === "service" ? (
          <Words title="Use your browser's speech service?"
            actions={<>
              <Button size="sm" variant="ghost" className="rounded-full" onClick={() => setPanel(null)}>Not now</Button>
              <Button size="sm" data-mic-allow="" className="wb-press rounded-full" onClick={() => { allowService(); start("service"); }}>Use it in this browser</Button>
            </>}>
            This browser cannot turn speech into text on this computer, so it would send the sound of your voice to its
            maker's speech service (Google's, in Chrome) while you dictate. Workroom itself sends it nowhere. You are asked
            once in each browser.
          </Words>
        ) : panel === "download" || panel === "fetching" ? (
          <Words title="Turn speech into text on this computer?"
            actions={<>
              <Button size="sm" variant="ghost" className="rounded-full" disabled={panel === "fetching"} onClick={() => setPanel(serviceAllowed() ? null : "service")}>Not now</Button>
              <Button size="sm" data-mic-fetch="" className="wb-press rounded-full" disabled={panel === "fetching"} onClick={() => void fetchPack()}>{panel === "fetching" ? "Fetching…" : "Fetch it"}</Button>
            </>}>
            Your browser can do it here, without sending your voice anywhere, once it fetches its speech pack for this
            language. It fetches it once.
          </Words>
        ) : panel ? (
          <Words title="Dictation stopped">{panel.trouble}</Words>
        ) : null}
      </PopoverContent>
    </Popover>
  );
}

function Words({ title, children, actions }: { title: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex flex-col gap-2">
      <p className="m-0 text-sm font-medium text-balance">{title}</p>
      <p className="m-0 text-xs leading-relaxed text-muted-foreground">{children}</p>
      {actions ? <div className="flex justify-end gap-2">{actions}</div> : null}
    </div>
  );
}
