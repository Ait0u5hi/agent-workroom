// The settings and rules in the page's words. Each setting's section, label, help and the labels of its choices are
// the server's (GET /api/settings, from the one table in settings.rs); what is here is only the page's own: the words
// for a rule's answers, and each rule as a sentence. The record's sentences, the Sandbox page, Settings and the setup
// steps all read these.
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { queryClient } from "./query";

// A setting's words as the server gives them, in GET /api/settings and a project's settings.
export type SettingWords = { key: string; section?: string; label?: string; help?: string; choice_labels?: Record<string, [string, string]> };
// A choice's label and line of help, where the server has them; else the file's own word.
export const choiceLabel = (r: SettingWords | undefined, c: string): [string, string] => r?.choice_labels?.[c] ?? [c, ""];
// The settings' words for a view that shows them outside Settings (the record's sentences): asked of the server once
// and kept in the page's cache. A view that calls this is drawn again when they come.
const SETTINGS_KEY = ["settings"];
export function useSettingWords() {
  useQuery({ queryKey: SETTINGS_KEY, queryFn: () => api("GET", "/api/settings") });
}
export function settingWords(key: string): SettingWords | undefined {
  return queryClient.getQueryData<{ settings?: SettingWords[] }>(SETTINGS_KEY)?.settings?.find((r) => r.key === key);
}
export const CHOICE_WORDS: Record<string, string> = { allow: "Allow", ask: "Ask", deny: "Deny" };
// Each rule in words, and what each answer means. The words to choose are the settings file's own.
export const RULE_WORDS: Record<string, [string, Record<string, string>]> = {
  "rules.edits": ["Changing a file", { allow: "goes ahead, inside the task's copy", ask: "asks you first", deny: "is refused" }],
  "rules.commands": ["Running a command", { allow: "goes ahead, inside the sandbox", ask: "asks you first", deny: "is refused" }],
  "rules.read_commands": ["Running a command that only reads files (ls, cat, grep)", { allow: "goes ahead, inside the sandbox", ask: "follows the rule above" }],
  "rules.other_tools": ["Using any other tool", { allow: "goes ahead", ask: "asks you first", deny: "is refused" }],
};
// How much agents decided alone in an area of a project, in a version that kept their decisions: the record's entries
// about it still say these words.
export const AUTONOMY_WORDS: Record<string, string> = { ask: "Ask first", report: "Decide and report", alone: "Decide alone" };
