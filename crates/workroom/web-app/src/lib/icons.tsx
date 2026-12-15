// Line icons, drawn here so the page needs no image file. Each is one or more SVG path strings on a 24 by 24 grid.
export const ICONS: Record<string, string[]> = {
  logo: ["M12 3v4", "M12 17v4", "M3 12h4", "M17 12h4", "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8"],
  search: ["M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14", "M20 20l-4-4"],
  plus: ["M12 5v14", "M5 12h14"],
  grid: ["M4 4h6v6H4z", "M14 4h6v6h-6z", "M4 14h6v6H4z", "M14 14h6v6h-6z"],
  inbox: ["M4 13l3-8h10l3 8", "M4 13v6h16v-6h-5l-1 2h-4l-1-2z"],
  check: ["M4 5h16v14H4z", "M8 12l3 3l5-6"],
  link: ["M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1", "M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1"],
  shield: ["M12 3l7 3v6c0 4-3 7-7 9c-4-2-7-5-7-9V6z"],
  gear: ["M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M12 2v3", "M12 19v3", "M2 12h3", "M19 12h3", "M5 5l2 2", "M17 17l2 2", "M5 19l2-2", "M17 7l2-2"],
  yes: ["M5 12.5l4.5 4.5L19 7"],
  no: ["M7 7l10 10", "M17 7L7 17"],
  info: ["M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M12 11v6", "M12 7.5v.5"],
  more: ["M5 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2", "M12 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2", "M19 11a1 1 0 1 0 0 2a1 1 0 1 0 0-2"],
  compass: ["M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18", "M15.5 8.5l-2 5l-5 2l2-5z"],
  chat: ["M4 5h16v11H9l-5 4z"],
  people: ["M9 4a3.5 3.5 0 1 0 0 7a3.5 3.5 0 1 0 0-7", "M2.5 20c.5-4 3.3-6 6.5-6s6 2 6.5 6", "M16 4.5a3 3 0 0 1 0 6", "M18 14c2 .6 3.3 2.6 3.5 6"],
  branch: ["M6 3v12", "M6 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M18 4a3 3 0 1 0 0 6a3 3 0 1 0 0-6", "M18 10c0 5-6 4-12 6"],
};
export function Icon({ name }: { name: string }) {
  return <svg viewBox="0 0 24 24" className="i" aria-hidden="true">{(ICONS[name] ?? []).map((d) => <path key={d} d={d} />)}</svg>;
}
