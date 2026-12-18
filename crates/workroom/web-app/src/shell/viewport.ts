// The part of the window that shows. A phone's keyboard (Safari's always, Chrome's by default) covers the bottom of the
// window instead of making it shorter, and Safari slides the page up to show the field. The frame (#app in page.css)
// takes this part: --vvh is its height and --vvt how far down it starts. data-keyboard says whether a keyboard is up, so
// the tab bar can step aside. One writer; the numbers are read fresh on every event, once a frame.
//
// Dialogs, sheets and setup end where the toast strip begins, so it covers none of their buttons and none of them
// covers it: --toast-room is from the toast's top to the bottom of the frame, which is the bottom of the part of the
// window that shows. The strip is drawn by the page's program after this starts (shell/toast.tsx), which hands it
// over with `toastPlaced`.
let t: HTMLElement | null = null;
const root = document.documentElement;
function toastRoom() {
  if (!t) return;
  const vv = window.visualViewport, bottom = vv && vv.scale < 1.01 ? vv.offsetTop + vv.height : window.innerHeight;
  const r = t.getBoundingClientRect();
  root.style.setProperty("--toast-room", t.hidden ? "0px" : `${Math.max(0, Math.round(bottom - r.top))}px`);
  // The strip's own place, cut out of the backdrops that are drawn over the whole window (page.css): the rest of the
  // frame stays under the blur, and only the strip is read and pressed through it.
  const [L, T, R, B] = [r.left, r.top, r.right, r.bottom].map(Math.round);
  root.style.setProperty("--toast-hole", t.hidden || !r.height ? "none"
    : `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${L}px ${T}px, ${R}px ${T}px, ${R}px ${B}px, ${L}px ${B}px, ${L}px ${T}px)`);
}
/** The toast strip is in the page: its room is followed from now on, as it shows, goes and changes its words. */
export function toastPlaced(el: HTMLElement) {
  if (t === el) return;
  t = el;
  new MutationObserver(toastRoom).observe(el, { attributes: true, attributeFilter: ["hidden"], childList: true, subtree: true, characterData: true });
  toastRoom();
}

export function startViewport() {
  // On a phone the toast moves down over the tab bar while a dialog or setup is open, so its room changes with them.
  new MutationObserver(() => requestAnimationFrame(toastRoom)).observe(document.body, { attributes: true, attributeFilter: ["hidden"], subtree: true });
  // A dialog or a sheet of the kit is drawn at the end of the page as it opens, and the strip moves with it there too.
  new MutationObserver(() => requestAnimationFrame(toastRoom)).observe(document.body, { childList: true });
  window.addEventListener("resize", toastRoom);

  const vv = window.visualViewport;
  if (!vv) return;
  const NO_KEYS = /^(checkbox|radio|range|button|submit|reset|file|color|image|hidden)$/;
  const typing = () => {
    const e = document.activeElement as HTMLInputElement | null;
    return !!e && (e.isContentEditable || e.tagName === "TEXTAREA" || (e.tagName === "INPUT" && !NO_KEYS.test(e.type)));
  };
  let queued = false;
  const fit = () => {
    queued = false;
    // Pinched in, the visible part is smaller but no keyboard is up: the frame keeps the whole window.
    const zoomed = vv.scale > 1.01, h = zoomed ? window.innerHeight : vv.height, top = zoomed ? 0 : vv.offsetTop;
    root.style.setProperty("--vvh", `${Math.round(h)}px`);
    root.style.setProperty("--vvt", `${Math.round(top)}px`);
    root.dataset.keyboard = !zoomed && typing() && window.innerHeight - vv.height - vv.offsetTop > 80 ? "up" : "down";
    toastRoom();
  };
  const soon = () => { if (!queued) { queued = true; requestAnimationFrame(fit); } };
  vv.addEventListener("resize", soon); vv.addEventListener("scroll", soon);
  window.addEventListener("focusin", soon);
  // Leaving a field puts the keyboard away at once, and the numbers are read again a little later: iOS 26 can report
  // the old ones for a moment after its keyboard closes.
  window.addEventListener("focusout", () => { root.dataset.keyboard = "down"; soon(); setTimeout(soon, 300); });
  window.addEventListener("orientationchange", () => setTimeout(soon, 300));
  fit();
}
