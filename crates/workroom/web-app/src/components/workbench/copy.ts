// @wb-kit name=wb-copy title="Copy text" deps= ui=
// Copy that works where the Clipboard API does not: navigator.clipboard exists only in secure contexts (https or
// localhost), and a tool served on a LAN address over plain http has none. The fallback selects a hidden textarea and
// runs the old copy command, which browsers still honour inside a click (Skill Hall's CopyBlock does the same).

/** Copies `text`; resolves true when it landed on the clipboard. Call it from a click or key handler. */
export async function copyText(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard && window.isSecureContext) {
    try { await navigator.clipboard.writeText(text); return true; } catch { /* fall through to the old way */ }
  }
  if (typeof document === "undefined") return false;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.setAttribute("aria-hidden", "true");
  area.style.position = "fixed";
  area.style.opacity = "0";
  area.style.pointerEvents = "none";
  document.body.appendChild(area);
  const focus = document.activeElement as HTMLElement | null;
  area.select();
  let ok = false;
  try { ok = document.execCommand("copy"); } catch { ok = false; }
  area.remove();
  focus?.focus?.();
  return ok;
}
