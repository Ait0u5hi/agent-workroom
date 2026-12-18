# Vendored shadcn/ui (Base UI)

Copied from the design source's own app. These primitives come from shadcn/ui's Base UI sources (`apps/v4/registry/bases/base/ui`, repo commit of
2026-12-08) with the `nova` style's `cn-*` classes inlined, `IconPlaceholder` replaced by lucide icons and import
paths made local. That is what `npx shadcn add` writes; the CLI could not reach ui.shadcn.com from the cloud
container that built this. shadcn/ui is MIT licensed (Copyright (c) 2023 shadcn). Edit them as an app would; the
kit (`../workbench/`) is the part pinned to the workbench.

`attachment.tsx`, `marker.tsx`, `trace.tsx`, `collapsible.tsx` and `code-block.tsx` came with the kit of 2026-12-18,
which uses them, as the design source's app has them (its `code-block.tsx` copies with the kit's `copyText`).

Changed here for Workroom: `sonner.tsx` is left out (the page's toasts are its own strip, `src/lib/sonner-shim.ts`), and
the side column turns into a sheet at Workroom's phone width, 640px and less (`hooks/use-mobile.ts` and the `md:`
classes of `sidebar.tsx`, now `min-[641px]:`). Motion follows the
theme (`--wb-dur-micro` for hover and press, `--wb-dur` with `ease-wb` for menus, popovers, selects, dialogs and sheets,
none under `motion-reduce`, marked `!` so it wins over the open state's animation): the `duration-100`/`150`/`200`
classes and the menus' and selects' `animate-none!` are replaced, and `transition-all` (button, tabs, switch, sidebar
rail) names its properties. `DropdownMenuContent` also passes `collisionPadding` to its positioner. `command.tsx` marks
the highlighted item with `data-[selected=true]:` instead of `data-selected:`: cmdk writes `data-selected="false"` on
every other item, which the bare attribute variant matched, so every row of a list looked highlighted.
