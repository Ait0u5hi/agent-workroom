// @wb-kit name=wb-theme-toggle title="Theme toggle" deps=lucide-react ui=switch kit=wb-log
import { useEffect, useSyncExternalStore } from "react";
import { Moon } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { logAction } from "./log";

const KEY = "wb-theme";
// shadcn's Radix switch is 32x18 with no hit area around it (the Base UI one has one): reach 24 px tall either way.
const HIT = "relative after:absolute after:-inset-1 after:content-['']";

function initial(): boolean {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved) return saved === "dark";
  } catch { /* storage can be blocked */ }
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches;
}

/** Applies the saved or system theme to <html> now. AppShell calls it, so dark mode holds on a phone too, where the
 *  toggle sits in the closed sidebar sheet and never mounts (the bake-off's Dyad arm found it, 2026-12-16). */
export function applySavedTheme() {
  if (typeof document !== "undefined") document.documentElement.classList.toggle("dark", initial());
}

/** Sets light or dark on <html> (the `dark` class shadcn and theme.css read) and remembers it. Every switch in the
 *  app goes through this or `toggleTheme`, so each one shows the same state and a reload keeps it. */
export function setTheme(dark: boolean) {
  document.documentElement.classList.toggle("dark", dark);
  try { localStorage.setItem(KEY, dark ? "dark" : "light"); } catch { /* storage can be blocked */ }
}

/** Flips light and dark (for a menu entry), remembers it, and returns the new state. */
export function toggleTheme() {
  const dark = !document.documentElement.classList.contains("dark");
  setTheme(dark);
  return dark;
}

const subscribe = (f: () => void) => {
  const o = new MutationObserver(f);
  o.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
  return () => o.disconnect();
};
/** True while <html> is dark, whoever changed it (this toggle, a menu entry, a settings switch). */
export function useDark() {
  return useSyncExternalStore(subscribe, () => document.documentElement.classList.contains("dark"), () => false);
}

/** A dark mode switch: follows the `dark` class on <html>, changes it through `setTheme`, and logs the change. */
export function ThemeToggle() {
  const dark = useDark();
  useEffect(applySavedTheme, []);
  return (
    <label className="flex items-center gap-2 text-sm text-muted-foreground">
      <Moon className="size-4" aria-hidden />
      <span className="sr-only">Dark mode</span>
      <Switch
        className={HIT}
        checked={dark}
        onCheckedChange={(v) => {
          setTheme(v);
          logAction("theme.toggle", { dark: v });
        }}
      />
    </label>
  );
}
