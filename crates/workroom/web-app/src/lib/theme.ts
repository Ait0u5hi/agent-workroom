// The look: light or dark as the system is, unless this browser chose one in Settings.
const THEME_KEY = "workroom.theme";
export type Theme = "system" | "light" | "dark";
export function themeChoice(): Theme {
  try { return (localStorage.getItem(THEME_KEY) as Theme | null) ?? "system"; } catch { return "system"; }
}
export function setTheme(v: Theme) {
  try { if (v === "system") localStorage.removeItem(THEME_KEY); else localStorage.setItem(THEME_KEY, v); } catch { /* private mode */ }
  if (v === "light" || v === "dark") document.documentElement.dataset.theme = v; else delete document.documentElement.dataset.theme;
}
