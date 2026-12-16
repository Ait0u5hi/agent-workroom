// @wb-kit name=wb-confirm title="Confirm dialog" deps= ui=alert-dialog,button kit=wb-log
import { useCallback, useRef, useState, type ReactNode } from "react";
import {
  AlertDialog, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { logAction } from "./log";

export type ConfirmAsk = { name: string; title: ReactNode; body?: ReactNode; yes?: string; no?: string; danger?: boolean };

/** An in-app confirm instead of the browser's blocking confirm(): names the consequence, puts the safe choice first, and logs
 *  `confirm.<name>` with the answer. `const [dialog, confirm] = useConfirm()`; render `dialog`, then
 *  `if (await confirm({ name: "discard", title: "Discard changes?" })) ...`. */
export function useConfirm(): [ReactNode, (ask: ConfirmAsk) => Promise<boolean>] {
  const [ask, setAsk] = useState<ConfirmAsk | null>(null);
  const resolve = useRef<(yes: boolean) => void>(() => undefined);
  const confirm = useCallback((a: ConfirmAsk) => new Promise<boolean>((r) => { resolve.current = r; setAsk(a); }), []);
  const answer = (yes: boolean) => {
    if (ask) logAction(`confirm.${ask.name}`, { yes });
    setAsk(null);
    resolve.current(yes);
  };
  const dialog = (
    <AlertDialog open={ask !== null} onOpenChange={(open: boolean) => { if (!open && ask) answer(false); }}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{ask?.title}</AlertDialogTitle>
          {ask?.body && <AlertDialogDescription>{ask.body}</AlertDialogDescription>}
        </AlertDialogHeader>
        <AlertDialogFooter>
          <Button variant="outline" onClick={() => answer(false)}>{ask?.no ?? "Cancel"}</Button>
          <Button variant={ask?.danger ? "destructive" : "default"} onClick={() => answer(true)}>{ask?.yes ?? "Continue"}</Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
  return [dialog, confirm];
}
