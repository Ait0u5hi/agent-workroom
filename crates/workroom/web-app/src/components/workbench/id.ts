// @wb-kit name=wb-id title="Safe IDs" deps= ui=
// IDs that work where crypto.randomUUID does not. randomUUID exists only in secure contexts (https, localhost,
// 127.0.0.1); a tool served over plain http on a LAN, Tailscale or host-name address has none, and calling it throws
// `crypto.randomUUID is not a function`. Thrown inside a state updater with no error boundary, that blanks the whole
// app (Workroom, 2026-12-18). getRandomValues works in every context, so the fallback is still a random v4 UUID; a
// counter covers runtimes with no crypto at all. Make IDs in the event handler, never inside a setState updater:
// StrictMode runs updaters twice, so an ID made there changes between the two runs.

let counter = 0;

function fromBytes(b: Uint8Array): string {
  b[6] = (b[6] & 0x0f) | 0x40; // version 4
  b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
  const h = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

/** A random v4 UUID in any context (secure or not); `prefix` is prepended as `prefix-<uuid>`. Never throws. */
export function newId(prefix?: string): string {
  const c = typeof globalThis !== "undefined" ? (globalThis.crypto as Crypto | undefined) : undefined;
  let id: string;
  if (c && typeof c.randomUUID === "function") {
    id = c.randomUUID();
  } else if (c && typeof c.getRandomValues === "function") {
    id = fromBytes(c.getRandomValues(new Uint8Array(16)));
  } else {
    counter += 1;
    id = `${Date.now().toString(36)}-${counter.toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
  }
  return prefix ? `${prefix}-${id}` : id;
}
