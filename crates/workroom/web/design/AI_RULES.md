# Design rules: helm

These rules come from the workbench system `helm` (pinned in DESIGN-SOURCE next to this file). Follow
them on every change to the UI. They exist so the app looks designed, not assembled.

## Stack
- React + TypeScript + Tailwind CSS v4 + shadcn/ui, lucide icons. Build from shadcn components before writing your own;
  never re-implement a button, dialog, menu, tabs, popover or input.
- `theme.css` is imported first in the global stylesheet; it also defines the utilities below. It is generated: never edit it and never add a second palette.
- Load the system's faces once, in `index.html` `<head>` (and allow fonts.googleapis.com and
  fonts.gstatic.com in the CSP):
  `<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter:wght@400;700&display=swap">`

## Before you build a screen
1. Write a design direction in two sentences at the top of the task: the mood, the density, and the one moment
   the accent is for (the live thing, the primary action). Everything else stays neutral. Spend boldness in
   one place (one signature element), not everywhere.
2. Name two or three references for the screen: entries in the workbench's `catalog/build/index.html`, or
   real products that solve the same job. Borrow their layout and patterns, never their images or logos.
3. Sketch the hierarchy: what is read first (display face, large), what is scanned (mono, small), what is
   acted on (primary button, glow).

## Make it look designed
- Never ship a stock shadcn component. Restyle each one you use: radius, padding, weight, states. Pills for
  filters and primary actions, generous cards (`rounded-2xl`, `p-5`), quiet tables (rows, not grid lines).
- Type carries character: titles and key numbers in `font-display` (`tracking-tight`, `wb-num` for figures);
  data, ids, timestamps and labels in `font-mono` at `text-xs`; body in `font-sans`.
- Depth, not borders: cards `wb-lift` (hover `wb-hover-lift`), popovers and the composer `wb-float`, the
  primary action `wb-glow`, a page background `wb-wash`. Shadows are tokens; never write a shadow colour.
- Show life: running work gets `wb-live` (a pulse) and `wb-shimmer` on its progress; panels enter with
  `wb-enter` (stagger with `animation-delay`). All of it stops under `prefers-reduced-motion`.
- Add detail that carries meaning: icons on every nav item and state, avatars or initials for people and agents,
  a sparkline or delta beside each figure, timestamps, counts on nav items, and designed empty, loading and
  error states. No text-only walls.

## Every state, every detail (the polish rules; ids are in the workbench's research/product-polish.md)
- A part that shows data draws loading (a skeleton the shape of the rows, inside `aria-busy`), empty (what
  will appear and how to start) and error (what failed and a Try again), not only the happy path. The kit's
  data parts take `loading`, `error` and `onRetry`; use them.
- Try worst-case data before you finish: a 60-character name, zero rows, 10,000 rows, a missing field.
- Motion: never `transition-all`; move transform and opacity; at or under 300 ms (`--wb-dur-micro`,
  `--wb-dur`, `--wb-dur-slow`); enter from scale 0.95 or more, never 0; `wb-press` on things you press.
- Numbers that line up or change use `wb-num` (tabular figures); headings get `text-balance`; large type
  `tracking-tight`; the ellipsis is `…`.
- Every input has a label or `aria-label`; submit is never pre-disabled (say what is missing instead); focus
  stays visible wherever an outline is removed. Full height is `h-dvh`, never `h-screen`.
- Real content only: no lorem ipsum, John Doe, Acme, round invented stats or filler verbs.

## Colour
- Semantic classes only: `bg-background`, `bg-card`, `text-foreground`, `text-muted-foreground`,
  `bg-primary text-primary-foreground`, `border-border`, `ring-ring`, `bg-destructive`; tints of a token are
  fine (`bg-primary/10`). The roles are there too, prefixed `wb-`: `bg-wb-panel`, `text-wb-ink`,
  `text-wb-accent`, status `text-wb-s-green` on `bg-wb-s-green-bg`.
- Never write a literal colour: no hex, no `rgb()`/`hsl()`/`oklch()` over a literal, no Tailwind palette class
  (`bg-blue-500`, `text-white`), no arbitrary `[#...]` value, no inline colour style.
- shadcn's `accent` is a quiet hover fill, not the brand colour; the brand colour is `primary`.
- Secondary text is `muted-foreground`. The `wb-dim` and `wb-muted` roles are deliberately low contrast and
  always need a text label.

## App feel
- App-first layout: a sidebar (shadcn `Sidebar`), one main view, details or chat on the right.
- Light and dark both work: toggle the `dark` class on `<html>`; never hard-code a theme.
- Keep focus visible (`ring`) and every target at least 40px.

## Before you finish
1. Screenshot every screen you touched, light and dark, wide and phone:
   `python3 tools/review_shots.py <url> --out <dir>` (from the workbench checkout). It writes the shots
   and a `REVIEW.md` with the questions below.
2. Look at each shot and answer in `REVIEW.md`: Is the hierarchy obvious in one second? Is the accent only on
   the live thing and the primary action? Does anything look like a stock component? Is there a text-only wall
   or a blank state? Does dark read as well as light? Does the phone layout hold?
3. Fix what the answers find and shoot again. Then:
   `python3 tools/consume.py lint src` (no literal colours),
   `python3 tools/polish.py lint src` (no polish errors; a waiver names its rule and says why) and
   `python3 tools/consume.py check helm <this directory>` (the copy is in sync).
