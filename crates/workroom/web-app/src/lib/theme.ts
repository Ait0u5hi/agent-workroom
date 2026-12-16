// The look: light or dark as the system is, unless this browser chose one in Settings. The design system's colours
// follow the `dark` class on <html>; the page's own shades (page.css) follow its color-scheme, which data-theme sets.
// Both are set from one choice, and a "system" choice follows the system when it changes.
const THEME_KEY = "workroom.theme";
export type Theme = "system" | "light" | "dark";
export function themeChoice(): Theme {
  try { return (localStorage.getItem(THEME_KEY) as Theme | null) ?? "system"; } catch { return "system"; }
}
const dark = matchMedia("(prefers-color-scheme: dark)");
function apply() {
  const v = themeChoice();
  const root = document.documentElement;
  if (v === "light" || v === "dark") root.dataset.theme = v; else delete root.dataset.theme;
  root.classList.toggle("dark", v === "dark" || (v === "system" && dark.matches));
}
dark.addEventListener("change", apply);
export function setTheme(v: Theme) {
  try { if (v === "system") localStorage.removeItem(THEME_KEY); else localStorage.setItem(THEME_KEY, v); } catch { /* private mode */ }
  apply();
}
export const isDark = () => document.documentElement.classList.contains("dark");
