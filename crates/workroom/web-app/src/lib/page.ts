// What the parts of the page not moved to React yet (app.js) lend the React parts while the move goes on: the toast,
// the page's state, the record's table. Each goes once its part has moved.
export type PageBridge = {
  toast(text: string, bad?: boolean, action?: { label: string; run: () => void } | null): void;
  // Ask for /api/state again soon (the left column, the cockpit, the counts).
  reloadSoon(): void;
  loadConsent(): Promise<unknown>;
  go(where: string): void;
  recordTable(entries: unknown[]): Node;
  verifyBanner(ver: unknown, id: string): Node;
  verified(): { ok: boolean } | null;
};
declare global { interface Window { WorkroomPage?: PageBridge } }

const quiet: PageBridge = {
  toast: (text, bad) => (bad ? console.error(text) : console.log(text)),
  reloadSoon: () => {}, loadConsent: async () => null, go: (where) => { location.hash = where; },
  recordTable: () => document.createTextNode(""), verifyBanner: () => document.createTextNode(""), verified: () => null,
};
export const page = (): PageBridge => window.WorkroomPage ?? quiet;
