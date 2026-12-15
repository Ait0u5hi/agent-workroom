# The page's design files

Copies, not sources. `tokens.css` is the design system's colours: the twelve roles (ground, panel, hairline,
panelborder, rule; dim, muted, secondary, ink; accent, bright, highlight), tint and the status pairs, light and dark
(`data-theme`, else the system's choice), with the system's faces and sizes beside them.

It is exported by the design source's consume tool, with `DESIGN-SOURCE` beside it: the source commit and its date,
the system, the kernel version and one sha256 per file. `make design` (part of `make ci`) refuses a copy that no longer
matches its pin, so a change is made at the source and exported again, never here.

How the page uses it: `web-app/src/ui.css` builds it into `ui.css` in the lowest cascade layer, so Tailwind's theme keeps
its own sizes and faces and `page.css` (in no layer) wins over both; `page.css` uses the role names and keeps in its own
`:root` only the shades the roles do not name. The sign-in page loads it from `/design/tokens.css` before `signin.css`.
