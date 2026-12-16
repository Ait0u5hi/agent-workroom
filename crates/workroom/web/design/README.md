# The page's design files

Copies, not sources. They are exported by the design source's consume tool (`--format shadcn`, system helm), with
`DESIGN-SOURCE` beside them: the source commit and its date, the system, the kernel version and one sha256 per file.
`make design` (part of `make ci`) refuses a copy that no longer matches its pin, so a change is made at the source and
exported again, never here.

- `theme.css`: the system's twelve colour roles as `--wb-*` variables, light and dark (`.dark` on `<html>`), mapped to
  the names shadcn/ui and Tailwind use (`--background`, `--primary`, `bg-primary` and so on), with the system's faces,
  radii, motion times (`--wb-dur-micro` 120 ms, `--wb-dur` 180 ms, `--wb-dur-slow` 240 ms) and its polish classes
  (`wb-lift`, `wb-press`, `wb-enter` and the others).
- `AI_RULES.md`: the rules every change to the page follows: semantic classes only, no literal colours, the brand
  colour is `primary` (shadcn's `accent` is a hover fill), light and dark both work.
- `registry-item.json`: the same theme as a shadcn registry item.

The shared React kit (app shell parts, picker, confirm, run list, command palette and the rest) is copied the same way
into `web-app/src/components/workbench`, pinned in its `KIT-SOURCE`, and checked by `make design` too.

How the page uses it: `web-app/src/ui.css` builds `theme.css` into `ui.css` with Tailwind. The parts built from the kit
and shadcn/ui are styled by Tailwind's classes; the parts not moved yet are styled by `page.css`, which sits in its own
cascade layer (`legacy`) under Tailwind's utilities and uses the same `--wb-*` roles. The sign-in page loads
`/design/theme.css` before `signin.css`.
