import { reloadSoon } from "./appState";
import { loadConsent } from "./consent";
import { queryClient } from "./query";
import { toast, whereNow } from "../shell/toast";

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
  // The note is about the view the action was taken in: an answer that comes after the person left it says nothing there.
  const from = whereNow();
  try { const r = await fn(); if (okText) toast(okText, false, null, from); return r; }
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

// A POST whose answer says in words what happened (`said`): the words are shown, a refusal in its own words (by act,
// which also opens "Before you start" when the refusal asks for it), and the parts of the page named by `keys` are read
// again, refused or not. `r` is null when it was refused, and `error` then holds the refusal, for the form that sent it
// to show too. `say` is what is shown when the answer says nothing (null: nothing), or, as a function of the answer,
// what is shown instead of its words.
export async function send<T extends { said?: string }>(path: string, body: unknown, keys: string[][],
  say: string | null | ((r: T) => string | null) = "Saved."): Promise<{ r: T | null; error: string | null }> {
  let error: string | null = null;
  const from = whereNow();
  const r = await act(async () => {
    try { return await api<T>("POST", path, body); } catch (e) { error = (e as Error).message; throw e; }
  });
  for (const k of keys) void queryClient.invalidateQueries({ queryKey: k });
  const words = r && (typeof say === "function" ? say(r) : r.said || say);
  if (words) toast(words, false, null, from);
  return { r, error };
}
