// @wb-kit name=wb-theme-toggle title="Theme toggle" deps=lucide-react ui=switch kit=wb-log
import { useEffect, useState } from "react";
import { Moon } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { logAction } from "./log";

const KEY = "wb-theme";

function initial(): boolean {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved) return saved === "dark";
  } catch { /* storage can be blocked */ }
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches;
}

/** Toggles the `dark` class on <html> (what shadcn and theme.css read), remembers it, and logs the change. */
export function ThemeToggle() {
  const [dark, setDark] = useState(initial);
  useEffect(() => { document.documentElement.classList.toggle("dark", dark); }, [dark]);
  return (
    <label className="flex items-center gap-2 text-sm text-muted-foreground">
      <Moon className="size-4" aria-hidden />
      <span className="sr-only">Dark mode</span>
      <Switch
        checked={dark}
        onCheckedChange={(v) => {
          setDark(v);
          try { localStorage.setItem(KEY, v ? "dark" : "light"); } catch { /* ignore */ }
          logAction("theme.toggle", { dark: v });
        }}
      />
    </label>
  );
}
