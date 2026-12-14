# The page's design files

Copies, not sources. `tokens.css` is the design system's colours, faces and sizes: the twelve roles (ground, panel,
hairline, panelborder, rule; dim, muted, secondary, ink; accent, bright, highlight), tint, the status pairs, and the
font, text, space and radius scales, light and dark (`data-theme`, else the system's choice).

It is exported by the design source's consume tool, with `DESIGN-SOURCE` beside it: the source commit and its date,
the system, the kernel version and one sha256 per file. `make design` (part of `make ci`) refuses a copy that no longer
matches its pin, so a change is made at the source and exported again, never here.

`tokens.css` loads first on every page, the sign-in page too. `style.css` and `signin.css` use the role names and keep
in their own `:root` only the shades the roles do not name.
