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
export type LiveHandlers = {
  event?: (e: LiveEvent) => void;
  status?: (s: LiveStatus) => void;
  // After the connection drops: catch up on what was missed (the page asks for the state again) before reconnecting.
  gap?: () => Promise<unknown>;
};

const RETRY_MS = 1500;

class Live {
  private last = 0;
  private source: EventSource | null = null;
  private listeners = new Set<LiveHandlers>();
  private started = false;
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

  private setStatus(s: LiveStatus) {
    this.status = s;
    for (const h of this.listeners) h.status?.(s);
  }

  private open() {
    const es = new EventSource(`/api/events?after=${this.last}`);
    this.source = es;
    es.onopen = () => this.setStatus("live");
    es.onmessage = (m) => {
      let e: LiveEvent;
      try { e = JSON.parse(m.data); } catch { return; } // not ours
      if (typeof e.id === "number") this.last = Math.max(this.last, e.id);
      for (const h of this.listeners) {
        try { h.event?.(e); } catch (err) { console.error(err); }
      }
    };
    es.onerror = () => {
      es.close();
      if (this.source !== es) return;
      this.source = null;
      this.setStatus("offline");
      setTimeout(async () => {
        await Promise.all([...this.listeners].map((h) => h.gap?.().catch(() => {})));
        this.open();
      }, RETRY_MS);
    };
  }
}

export const live = new Live();
