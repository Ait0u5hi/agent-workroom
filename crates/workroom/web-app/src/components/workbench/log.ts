// @wb-kit name=wb-log title="Action log" deps= ui=
// Every click says what it does (workbench principle: observable frontends). logAction writes one console line
// and dispatches a `wb:action` event, so a product can show an activity feed or ship the events to telemetry.

export type ActionDetail = Record<string, unknown>;

export function logAction(name: string, detail: ActionDetail = {}) {
  const at = new Date().toISOString();
  console.info(`[wb] ${name}`, detail);
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("wb:action", { detail: { name, at, ...detail } }));
  }
}

export function onAction(handler: (e: { name: string; at: string } & ActionDetail) => void) {
  const listener = (e: Event) => handler((e as CustomEvent).detail);
  window.addEventListener("wb:action", listener);
  return () => window.removeEventListener("wb:action", listener);
}
