// The page's one live connection to Workroom (/api/events, server-sent events). Everything on the page that follows
// what agents do listens here, so there is one connection however many parts of the page are open.
export type LiveEvent = {
  id: number;
  kind: string;
  task_id?: number | null;
  session_id?: string | null;
  data?: any; // eslint-disable-line @typescript-eslint/no-explicit-any -- each kind has its own shape
  [key: string]: unknown;
};
export type LiveStatus = "connecting" | "live" | "offline";
type LiveHandlers = {
  event?: (e: LiveEvent) => void;
  status?: (s: LiveStatus) => void;
  // After the connection drops, or an event did not come: catch up on what was missed (the page asks for the state
  // again), before reconnecting.
  gap?: () => Promise<unknown>;
};

const RETRY_MIN_MS = 1500;
const RETRY_MAX_MS = 30_000;

class Live {
  private last = 0;
  private source: EventSource | null = null;
  private listeners = new Set<LiveHandlers>();
  private started = false;
  private retries = 0;
  private hadError = false;
  status: LiveStatus = "connecting";

  /** Listen to every event, and to the connection going up and down. Returns the way to stop listening. */
  listen(h: LiveHandlers): () => void {
    this.listeners.add(h);
    h.status?.(this.status);
    return () => { this.listeners.delete(h); };
  }

  /** Open the connection from the event after `after` (the newest the page already has). Later calls only move it on. */
  start(after = 0) {
    this.last = Math.max(this.last, after);
    if (this.started) return;
    this.started = true;
    this.open();
  }

  private catching = false;
  /** After a skipped number: read again what the page shows (each listener's `gap`), one catch-up at a time. */
  private async catchUp() {
    if (this.catching) return;
    this.catching = true;
    try { await Promise.all([...this.listeners].map((h) => h.gap?.().catch(() => {}))); } finally { this.catching = false; }
  }

  private setStatus(s: LiveStatus) {
    this.status = s;
    for (const h of this.listeners) h.status?.(s);
  }

  private open() {
    const es = new EventSource(`/api/events?after=${this.last}`);
    this.source = es;
    es.onopen = () => {
      const recovered = this.hadError;
      this.retries = 0;
      this.hadError = false;
      this.setStatus("live");
      if (recovered) void this.catchUp();
    };
    es.onmessage = (m) => {
      let e: LiveEvent;
      try { e = JSON.parse(m.data); } catch { return; } // not ours
      // Every event comes to every page, numbered one after another: one that skips a number means an event did not
      // come. What it was about is read again, as after a lost connection.
      const skipped = typeof e.id === "number" && this.last > 0 && e.id > this.last + 1;
      if (typeof e.id === "number") this.last = Math.max(this.last, e.id);
      for (const h of this.listeners) {
        try { h.event?.(e); } catch (err) { console.error(err); }
      }
      if (skipped) void this.catchUp();
    };
    es.onerror = () => {
      es.close();
      if (this.source !== es) return;
      this.source = null;
      this.hadError = true;
      this.setStatus("offline");
      const base = Math.min(RETRY_MAX_MS, RETRY_MIN_MS * 2 ** Math.min(this.retries++, 5));
      const delay = Math.round(base * (0.8 + Math.random() * 0.4));
      setTimeout(() => this.open(), delay);
    };
  }
}

export const live = new Live();
