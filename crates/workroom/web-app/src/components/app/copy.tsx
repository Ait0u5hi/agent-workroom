import { useState } from "react";
import { Check, Copy } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { copyText } from "@/components/workbench/copy";
import { toast } from "@/shell/toast";

/** A value to hand to another program or a terminal (a command, an address, a key), with a button that copies it.
 *  Copying is said in a toast; a browser that refuses it is said too, with what to do instead. */
export function CopyText({ text, what = "command", className, id }: { text: string; what?: string; className?: string; id?: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    // copyText also copies on a plain-http address that is not localhost, where the Clipboard API is missing.
    if (await copyText(text)) {
      setCopied(true); setTimeout(() => setCopied(false), 1500);
      toast(`Copied the ${what}.`);
    } else toast(`The browser did not let the page copy. Select the ${what} and copy it yourself.`, true);
  };
  return (
    <div className={cn("flex min-w-0 items-center gap-2 rounded-lg bg-muted py-1 pl-3 pr-1", className)}>
      <code id={id} data-slot="copy-text" title={text} className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap py-1 font-mono text-xs">{text}</code>
      <Button type="button" variant="ghost" size="icon" className="size-8 shrink-0 rounded-md" aria-label={copied ? "Copied" : `Copy the ${what}`} onClick={() => void copy()}>
        {copied ? <Check className="size-4 text-wb-s-green" /> : <Copy className="size-4" />}
      </Button>
    </div>
  );
}
