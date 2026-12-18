// @wb-kit name=wb-code-block title="Code block and diff" deps=lucide-react ui=code-block,button kit=wb-log,wb-copy
import { useEffect, useState, type ReactNode } from "react";
import { CheckIcon, CopyIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  CodeBlock, CodeBlockActions, CodeBlockContent, CodeBlockFooter, CodeBlockHeader, CodeBlockLine, CodeBlockTitle,
} from "@/components/ui/code-block";
import { cn } from "@/lib/utils";
import { copyText } from "./copy";
import { logAction } from "./log";

/*
 * Code, terminal output, logs and diffs on shadcn's Code Block (Oct 2026): a title, a copy button that is a logged
 * action, line numbers, wrapping, highlighted lines, and a small size for tool output inside a run trace. Diff lines
 * are marked by a sign and a muted or destructive tint, and say "added" or "removed" to a screen reader, so a change
 * never reads by colour alone. No syntax colouring: the kit's colours come from roles, and a highlighter's palette
 * does not.
 */

export type CodeProps = {
  code: string;
  /** A file name, a command, or what the output is. */
  title?: ReactNode;
  /** Shown after the code: an exit code, a duration, a line count. */
  footer?: ReactNode;
  lineNumbers?: boolean;
  /** Wrap long lines instead of scrolling sideways (logs, prose-like output). */
  wrap?: boolean;
  /** 1-based line numbers to highlight. */
  highlight?: number[];
  startLine?: number;
  /** "sm" for tool output inside a trace or a chat message. */
  size?: "default" | "sm";
  /** "error" for output that failed: the block takes the destructive role. */
  tone?: "default" | "error";
  /** Caps the height; the content scrolls inside (and is a tab stop, so the keyboard can scroll it). */
  maxHeight?: number;
  copy?: boolean;
  className?: string;
};

/** shadcn's code-block copy button, copying through `copyText`: its own Clipboard API call throws on a plain-http
 *  LAN address (no Clipboard API outside secure contexts), so the kit draws the same button itself. */
function Copy({ value, what }: { value: string; what: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(t);
  }, [copied]);
  return (
    <CodeBlockActions>
      <Button data-slot="code-block-copy-button" data-copied={copied || undefined} variant="ghost" size="icon-xs" className="wb-press"
        aria-label={copied ? "Copied" : "Copy"}
        onClick={async () => { const ok = await copyText(value); logAction("code.copy", { what, chars: value.length, ok }); setCopied(ok); }}>
        {copied ? <CheckIcon /> : <CopyIcon />}
      </Button>
      <span aria-live="polite" className="sr-only">{copied ? "Copied" : ""}</span>
    </CodeBlockActions>
  );
}

/** A block of code or output. Highlighting a line marks it with a tint and, for assistive tech, the word "highlighted". */
export function Code({ code, title, footer, lineNumbers, wrap, highlight, startLine = 1, size = "default", tone = "default",
  maxHeight, copy = true, className }: CodeProps) {
  const lines = code.replace(/\n$/, "").split("\n");
  const marked = highlight?.length || lineNumbers;
  const what = typeof title === "string" ? title : "code";
  return (
    <CodeBlock size={size} variant={tone === "error" ? "destructive" : "default"} className={className}>
      {(title || copy) && (
        <CodeBlockHeader>
          {title && <CodeBlockTitle>{title}</CodeBlockTitle>}
          {copy && <Copy value={code} what={what} />}
        </CodeBlockHeader>
      )}
      <CodeBlockContent wrap={wrap} lineNumbers={lineNumbers} startLine={startLine} aria-label={what}
        style={maxHeight ? { maxHeight } : undefined}>
        {marked
          ? lines.map((line, i) => {
              const on = highlight?.includes(startLine + i);
              return (
                <CodeBlockLine key={i} variant={on ? "highlighted" : "default"}>
                  {on && <span className="sr-only">highlighted: </span>}{line}
                </CodeBlockLine>
              );
            })
          : code}
      </CodeBlockContent>
      {footer && <CodeBlockFooter className="text-xs">{footer}</CodeBlockFooter>}
    </CodeBlock>
  );
}

export type DiffLine = { kind: "added" | "removed" | "context" | "hunk"; text: string };

/** Lines of a unified diff (`git diff` output) with their kind; file headers are dropped, hunk headers kept. Inside a
 *  hunk its own line counts decide where it ends, so a removed `-- note` (read `--- note`) is a change, not a header. */
export function parseDiff(diff: string): DiffLine[] {
  const out: DiffLine[] = [];
  let old = 0, now = 0;
  for (const raw of diff.replace(/\n$/, "").split("\n")) {
    if (old > 0 || now > 0) {
      if (raw.startsWith("+")) { out.push({ kind: "added", text: raw.slice(1) }); now--; continue; }
      if (raw.startsWith("-")) { out.push({ kind: "removed", text: raw.slice(1) }); old--; continue; }
      if (raw.startsWith("\\")) continue; // "\ No newline at end of file"
      out.push({ kind: "context", text: raw.startsWith(" ") ? raw.slice(1) : raw }); old--; now--;
      continue;
    }
    const hunk = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(raw);
    if (hunk) { old = hunk[1] === undefined ? 1 : +hunk[1]; now = hunk[2] === undefined ? 1 : +hunk[2]; out.push({ kind: "hunk", text: raw }); continue; }
    if (raw.startsWith("@@")) { out.push({ kind: "hunk", text: raw }); continue; }
    if (/^(diff --git|index |--- |\+\+\+ |new file|deleted file|similarity|rename |old mode|new mode)/.test(raw)) continue;
    // A diff without counts (hand-written, or cut short): read it line by line as before.
    if (raw.startsWith("+")) out.push({ kind: "added", text: raw.slice(1) });
    else if (raw.startsWith("-")) out.push({ kind: "removed", text: raw.slice(1) });
    else out.push({ kind: "context", text: raw.startsWith(" ") ? raw.slice(1) : raw });
  }
  return out;
}

/** A diff: a unified diff string or parsed lines. The title line counts what changed (+n −n). */
export function Diff({ diff, title, size = "default", maxHeight = 360, copy = true, className }: {
  diff: string | DiffLine[]; title?: ReactNode; size?: "default" | "sm"; maxHeight?: number; copy?: boolean; className?: string;
}) {
  const lines = typeof diff === "string" ? parseDiff(diff) : diff;
  const added = lines.filter((l) => l.kind === "added").length, removed = lines.filter((l) => l.kind === "removed").length;
  const raw = typeof diff === "string" ? diff
    : lines.map((l) => (l.kind === "added" ? "+" : l.kind === "removed" ? "-" : l.kind === "hunk" ? "" : " ") + l.text).join("\n");
  const what = typeof title === "string" ? title : "diff";
  return (
    <CodeBlock size={size} className={className}>
      <CodeBlockHeader>
        <CodeBlockTitle>
          {title}
          <span className={cn("wb-num font-mono text-xs font-normal text-muted-foreground", title && "ml-2")}>
            +{added} −{removed}<span className="sr-only">: {added} lines added, {removed} removed</span>
          </span>
        </CodeBlockTitle>
        {copy && <Copy value={raw} what={what} />}
      </CodeBlockHeader>
      <CodeBlockContent aria-label={what} style={{ maxHeight }}>
        {lines.map((l, i) => (
          <CodeBlockLine key={i} variant={l.kind === "added" ? "added" : l.kind === "removed" ? "removed" : "default"}
            className={cn(l.kind === "hunk" && "text-muted-foreground")}>
            {l.kind === "added" && <span className="sr-only">added: </span>}
            {l.kind === "removed" && <span className="sr-only">removed: </span>}
            {l.text}
          </CodeBlockLine>
        ))}
      </CodeBlockContent>
    </CodeBlock>
  );
}
