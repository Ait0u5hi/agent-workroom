// Figures as the page writes them: dollars, counts, and a budget's limit, period and scope.

const usd = (n: number) => new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", minimumFractionDigits: 2, maximumFractionDigits: n !== 0 && Math.abs(n) < 0.1 ? 4 : 2,
}).format(n);
/** Dollars as reported; not reported is said, never written as $0. */
export const dollars = (n: number | null | undefined) => (n === null || n === undefined ? "not reported" : usd(n));
/** A cost beside other facts: nothing when none was reported or it is nothing. */
export const cost = (n?: number | null) => (n ? usd(Number(n)) : "");
export const whole = (n: number | null | undefined) => (n === null || n === undefined ? "—" : new Intl.NumberFormat("en-US").format(n));
export const compact = (n: number) => new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(n);

// ------------------------------------------------------------------ budgets

export type Measure = "usd" | "tokens" | "turns";
export type Period = "day" | "week" | "month" | "total";
/** A figure without its unit, for "X of Y units". */
export const bare = (m: Measure, n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : whole(Math.round(n));
/** A figure with its unit: "$5.00", "20,000 tokens", "12 turns". */
export const amount = (m: Measure, n: number | null | undefined) =>
  n === null || n === undefined ? "—" : m === "usd" ? dollars(n) : m === "tokens" ? `${whole(Math.round(n))} tokens` : `${whole(Math.round(n))} turns`;
export const PERIOD_WORDS: Record<Period, string> = { day: "a day", week: "a week", month: "a month", total: "in all" };
/** What a budget counts, as its scope says: "Each work item", "Account work", "Organization Newsroom". */
export function scopeWords(scope: string, orgName: (id: string) => string = (id) => id): string {
  if (scope === "item") return "Each work item";
  const [kind, rest] = [scope.slice(0, scope.indexOf(":")), scope.slice(scope.indexOf(":") + 1)];
  if (kind === "account") return `Account ${rest}`;
  if (kind === "org") return `Organization ${orgName(rest)}`;
  if (kind === "workflow") return `Workflow ${rest}`;
  return scope;
}
