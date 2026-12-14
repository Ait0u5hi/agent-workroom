// What the parts of the page not moved to React yet (app.js) lend the React parts while the move goes on: their views,
// their dialogs, the record's table. Each goes once its part has moved.
export type PageBridge = {
  // Show one of app.js's views (or the frame of a task, which React fills) and hide the others.
  show(view: string): void;
  // Ask for /api/state again soon (the left column, the cockpit, the counts).
  reloadSoon(): void;
  loadConsent(): Promise<unknown>;
  newTask(projectId?: number): void;
  addProject(): void;
  openSettings(): void;
  openSetup(): void;
  sandboxFacts(): Node;
  // A record entry's action in words ("started", "allowed Bash").
  actionWords(entry: unknown): string;
  // Draw the projects' table (check commands, each project's own settings) in this element.
  projectTable(el: HTMLElement): void;
  recordTable(entries: unknown[]): Node;
  verifyBanner(ver: unknown, id: string): Node;
};
declare global { interface Window { WorkroomPage?: PageBridge } }

const none = () => document.createTextNode("");
const quiet: PageBridge = {
  show: () => {}, reloadSoon: () => {}, loadConsent: async () => null, newTask: () => {}, addProject: () => {}, openSettings: () => {}, openSetup: () => {},
  sandboxFacts: none, recordTable: none, verifyBanner: none, actionWords: (e) => String((e as { action?: string })?.action ?? ""), projectTable: () => {},
};
export const page = (): PageBridge => window.WorkroomPage ?? quiet;
