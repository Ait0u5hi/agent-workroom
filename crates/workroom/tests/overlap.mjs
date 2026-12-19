// What a person sees run into something else on the page: words, controls and pictures drawn on top of one another, and
// words cut off at the window's edge. An expression for this program's browser (b.evaluate) and for Playwright's
// (page.evaluate) alike; it gives a list, empty when nothing overlaps, each item saying the two things and where.
//
// The things compared are what a person reads or touches: each run of words (by the boxes of its lines, not of its
// element, so a wide block with a short line takes only the line's room), each control (a button, a field, a switch, a
// link drawn as a button) and each picture (an icon, an avatar). A thing is seen only as far as the boxes that clip it
// (overflow other than visible) let it be seen, so words cut short with an ellipsis count as the part that shows.
// Two things overlap when the parts of them that show cross by more than 2 px each way, and neither holds the other.
// What is meant to lie on top (a menu, a dialog, a sheet, a toast, a bar fixed to the window) is compared only with
// what lies in the same layer. A box that hides what runs past its side, with no ellipsis, must hold all of it. An icon wholly inside a field's or a button's box is part of it. A part whose children are drawn over each other on purpose (a stack of avatars) says
// so with data-may-overlap.
export const OVERLAPS = `(() => {
  const SLACK = 2;
  const vw = document.documentElement.clientWidth;
  const atoms = [];
  const seen = (el) => el.checkVisibility ? el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) : !!el.offsetParent;
  const isControl = (el) => el.matches("button, input:not([type=hidden]), select, textarea, [role=switch], [role=checkbox], [role=button], [data-slot=switch]");
  const isPicture = (el) => el.matches("svg, img, canvas, video, [data-slot=avatar]") && !el.closest("svg svg");
  // The layer a thing is drawn in: the nearest fixed or sticky box, or the document.
  const clear = (c) => !c || c === "transparent" || /^rgba\\(.*,\\s*0\\)$|\\/\\s*0\\)$/.test(c);
  const paints = (el) => {
    if (el.matches("input, select, textarea, [role=switch], [data-slot=switch]")) return true;
    const s = getComputedStyle(el);
    return !clear(s.backgroundColor) || s.boxShadow !== "none" || ["Top", "Right", "Bottom", "Left"].some((k) => parseFloat(s["border" + k + "Width"]) > 0 && !clear(s["border" + k + "Color"]));
  };
  const layerOf = (el) => { for (let e = el; e; e = e.parentElement) { const p = getComputedStyle(e).position; if (p === "fixed" || p === "sticky") return e; } return document.documentElement; };
  // The part of a box that its clipping ancestors let show.
  // Words are clipped by their own element too (a line cut short with an ellipsis); a box only by those around it.
  const clip = (el, r, own) => {
    let { left, top, right, bottom } = r;
    for (let e = own ? el : el.parentElement; e && e !== document.documentElement; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.overflowX !== "visible" || s.overflowY !== "visible" || s.contain.includes("paint")) {
        const c = e.getBoundingClientRect();
        if (s.overflowX !== "visible") { left = Math.max(left, c.left); right = Math.min(right, c.right); }
        if (s.overflowY !== "visible") { top = Math.max(top, c.top); bottom = Math.min(bottom, c.bottom); }
      }
      if (getComputedStyle(e).position === "fixed") break;
    }
    return right - left > 0.5 && bottom - top > 0.5 ? { left, top, right, bottom } : null;
  };
  const name = (el) => {
    const id = el.id ? "#" + el.id : "";
    const words = (el.getAttribute("aria-label") || el.innerText || el.getAttribute("title") || "").trim().replace(/\\s+/g, " ").slice(0, 40);
    return el.tagName.toLowerCase() + id + (words ? ' "' + words + '"' : "");
  };
  const add = (el, r, kind) => { const c = clip(el, r, kind === "words"); if (c) atoms.push({ el, r: c, kind, layer: layerOf(el), ok: el.closest("[data-may-overlap]") }); };
  const root = document.querySelector("#app") ?? document.body;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  for (let n = walker.currentNode; n; n = walker.nextNode()) {
    if (n.nodeType === 3) {
      const el = n.parentElement;
      if (!n.textContent.trim() || !el || !seen(el) || el.closest(".sr-only, [aria-hidden=true] .sr-only")) continue;
      if (el.closest("input, select, textarea, svg")) continue;
      range.selectNodeContents(n);
      for (const r of range.getClientRects()) if (r.width > 0.5 && r.height > 0.5) add(el, r, "words");
    } else {
      const el = n;
      if (!seen(el) || el.classList.contains("sr-only")) continue;
      // A control is its whole box where it paints one (a background, a border, a shadow); one that paints none (a
      // link-like button, a row of a menu) is what it holds, its words and pictures, which are taken on their own.
      if (isControl(el) ? paints(el) : isPicture(el)) {
        add(el, el.getBoundingClientRect(), isControl(el) ? "control" : "picture");
      }
    }
  }
  const out = [];
  // A box that hides what runs past its side (overflow hidden or clip) and does not end the line with an ellipsis: what
  // runs past it is cut off where nobody can scroll to it (a card made wider by a long line inside it).
  for (const el of root.querySelectorAll("*")) {
    const s = getComputedStyle(el);
    if ((s.overflowX !== "hidden" && s.overflowX !== "clip") || s.textOverflow === "ellipsis" || s.webkitLineClamp !== "none" || el.closest(".sr-only") || !seen(el)) continue;
    // Words kept for a screen reader only (a box of 1 px) are meant to be cut.
    if (el.clientWidth > 1 && el.scrollWidth > el.clientWidth + SLACK && clip(el, el.getBoundingClientRect(), false)) out.push("cut off at its side: " + name(el) + " holds " + el.scrollWidth + " px in " + el.clientWidth);
  }
  // An icon drawn inside a field or a button's box (a search field's glass) is part of it.
  const inside = (p, c) => p.kind === "picture" && c.kind === "control" && p.r.left >= c.r.left - 0.5 && p.r.right <= c.r.right + 0.5 && p.r.top >= c.r.top - 0.5 && p.r.bottom <= c.r.bottom + 0.5;
  const holds = (a, b) => a.el === b.el || a.el.contains(b.el) || b.el.contains(a.el);
  atoms.sort((a, b) => a.r.left - b.r.left);
  for (let i = 0; i < atoms.length; i++) {
    const a = atoms[i];
    // Cut by the window's edge: partly in it. What is wholly outside (a side column slid away) is not seen at all.
    if (a.kind === "words" && ((a.r.right > vw + SLACK && a.r.left < vw) || (a.r.left < -SLACK && a.r.right > 0))) out.push("off the side: " + name(a.el) + " at " + Math.round(a.r.left) + ".." + Math.round(a.r.right) + " of " + vw);
    for (let j = i + 1; j < atoms.length; j++) {
      const b = atoms[j];
      if (b.r.left >= a.r.right - SLACK) break;
      if (a.layer !== b.layer || holds(a, b) || (a.ok && a.ok === b.ok) || inside(a, b) || inside(b, a)) continue;
      const w = Math.min(a.r.right, b.r.right) - Math.max(a.r.left, b.r.left);
      const h = Math.min(a.r.bottom, b.r.bottom) - Math.max(a.r.top, b.r.top);
      if (w > SLACK && h > SLACK) out.push(name(a.el) + " overlaps " + name(b.el) + " at " + Math.round(Math.max(a.r.left, b.r.left)) + "," + Math.round(Math.max(a.r.top, b.r.top)) + " (" + Math.round(w) + "x" + Math.round(h) + ")");
    }
  }
  return [...new Set(out)];
})()`;
