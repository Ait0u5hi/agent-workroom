// A program's own sign-in, update or install, run by Workroom in a terminal of its own (POST /api/accounts/ID/run),
// shown as it runs. The program prints a link and a code; the person opens the link in their own browser, and types
// back what the program asks for (a code to paste, a yes or no). Workroom only passes the lines on: the sign-in stays
// where the program keeps it.
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormDialog, TextInput } from "@/components/app/form";
import { act, api } from "@/lib/api";
import { checkAgain } from "@/lib/queries";

export type What = "sign_in" | "update" | "install";
export type RunView = {
  id: number; account: string; kind: string; what: What; command: string; running: boolean; exit_code: number | null;
  ok: boolean; stopped: string | null; links: string[]; output: string;
};

const DOING: Record<What, string> = { sign_in: "Sign in", update: "Update", install: "Install" };

/** Starts the run (or finds the one of the same account and work that is running), saying a refusal in its words. */
export const startRun = (account: string, what: What) =>
  act(() => api<RunView>("POST", `/api/accounts/${encodeURIComponent(account)}/run`, { what }));

export function ProgramRun({ run: first, name, onClose }: { run: RunView; name: string; onClose: () => void }) {
  const q = useQuery<RunView>({
    queryKey: ["program-run", first.id], queryFn: () => api("GET", `/api/program-runs/${first.id}`), initialData: first,
    refetchInterval: (s) => (s.state.data?.running === false ? false : 1000),
  });
  const r = q.data ?? first;
  const [line, setLine] = useState("");
  const out = useRef<HTMLPreElement>(null);
  // Once it ends, every program is asked again, so the account's row says what is true now.
  useEffect(() => { if (!r.running) void checkAgain(); }, [r.running]);
  useEffect(() => { out.current?.scrollTo({ top: out.current.scrollHeight }); }, [r.output]);
  const type = async () => {
    if (!r.running) return onClose();
    const text = line; setLine("");
    if (await act(() => api("POST", `/api/program-runs/${r.id}/input`, { text }))) void q.refetch();
  };
  const stop = async () => { if (await act(() => api("POST", `/api/program-runs/${r.id}/stop`))) void q.refetch(); };
  const state = r.running ? "Running…" : r.ok ? "Done." : r.stopped ? `Stopped: ${r.stopped}.` : `It ended with exit code ${r.exit_code ?? "unknown"}.`;
  return (
    <FormDialog id="program-run" open onOpenChange={(o) => !o && onClose()} wide cancel={null}
      title={`${DOING[r.what]}: ${name}`} submit={r.running ? "Send" : "Close"} onSubmit={() => void type()}
      description={<>Workroom runs <span className="font-mono">{r.command}</span> on this machine, as you would in a terminal.{r.what === "sign_in"
        ? " Open its link in your browser and sign in there. If it asks for a code or a yes or no, type it below. Workroom never sees your password." : ""}</>}
      extra={r.running ? <Button type="button" variant="ghost" id="program-run-stop" className="mr-auto h-10 rounded-full px-4" onClick={() => void stop()}><Square className="size-4" />Stop</Button> : null}>
      {r.links.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {r.links.slice(0, 3).map((l) => (
            <a key={l} href={l} target="_blank" rel="noopener noreferrer" data-run-link
              className="inline-flex max-w-full items-center gap-1.5 truncate rounded-full border px-3 py-1.5 text-sm text-primary hover:bg-muted">
              <ExternalLink className="size-4 shrink-0" /><span className="truncate">{l.replace(/^https:\/\//, "")}</span>
            </a>
          ))}
        </div>
      )}
      <pre ref={out} id="program-run-output" aria-live="polite"
        className="m-0 max-h-72 min-h-24 overflow-auto whitespace-pre-wrap break-words rounded-lg bg-muted p-3 font-mono text-xs">{r.output || "…"}</pre>
      <p id="program-run-state" className="text-sm text-muted-foreground" data-running={r.running ? "yes" : "no"} data-ok={r.ok ? "yes" : "no"}>{state}</p>
      {r.running && (
        <TextInput name="answer" mono autoComplete="off" spellCheck={false} placeholder="A code to paste, or an answer such as y" aria-label="Type to the program"
          value={line} onChange={(e) => setLine(e.target.value)} />
      )}
    </FormDialog>
  );
}
