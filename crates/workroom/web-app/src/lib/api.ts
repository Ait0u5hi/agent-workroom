import { reloadSoon } from "./appState";
import { loadConsent } from "./consent";
import { queryClient } from "./query";
import { toast } from "../shell/toast";

export class ApiError extends Error { status = 0; }

// One call to Workroom's API. A refusal comes back as an error in the server's own words.
export async function api<T = any>(method: "GET" | "POST", path: string, body?: unknown): Promise<T> { // eslint-disable-line @typescript-eslint/no-explicit-any
  const res = await fetch(path, { method, headers: { "content-type": "application/json" }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) { const e = new ApiError(data.error ?? `${res.status}`); e.status = res.status; throw e; }
  return data as T;
}

// Run an action; show what the program answered, refusals included, in its own words. Then everything shown is asked
// for again.
export async function act<T>(fn: () => Promise<T>, okText?: string | null): Promise<T | null> {
  try { const r = await fn(); if (okText) toast(okText); return r; }
  catch (e) {
    const err = e as ApiError;
    toast(err.message, true);
    if (err.status === 409 && /Before you start/.test(err.message)) loadConsent().catch(() => {});
    return null;
  } finally {
    reloadSoon();
    void queryClient.invalidateQueries({ queryKey: ["task"] });
  }
}
