// A screenshot for a message: taken in the page with the browser's screen capture where the browser allows it, else
// taken with the computer's own shortcut and pasted. Browsers give screen capture only to a secure page (https, or
// this machine's own name), so on a plain-http address on the network the button says which shortcut to use instead;
// pasting works at every address.

// Whether this page may ask for a screen capture.
export const canCapture = () => typeof navigator !== "undefined" && typeof navigator.mediaDevices?.getDisplayMedia === "function";

// The computer's own way to put a screenshot on the clipboard, then paste it, in words for this computer.
export function shortcutWords(): string {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/iPhone|iPad|Android/.test(ua)) return "Take a screenshot, then paste it here, or attach it from your photos";
  if (/Mac/.test(ua)) return "Press ⌘ Ctrl ⇧ 4 to copy part of the screen, then ⌘ V here";
  if (/Windows/.test(ua)) return "Press Win ⇧ S to copy part of the screen, then Ctrl V here";
  return "Press Print Screen (or ⇧ Print Screen) to copy the screen, then Ctrl V here";
}

// The keys that paste on this computer.
export const pasteKeys = () => (typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent) ? "⌘ V" : "Ctrl V");

// Why the button cannot take one here, and what to do instead.
export const cannotCaptureWords = () => `This browser lets a page take a screenshot only on a secure address (https or localhost). ${shortcutWords()}.`;

// A file's name from the time it was taken: screenshot-2026-12-18-2031.png.
function named(at: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `screenshot-${at.getFullYear()}-${p(at.getMonth() + 1)}-${p(at.getDate())}-${p(at.getHours())}${p(at.getMinutes())}${p(at.getSeconds())}.png`;
}

// Ask the browser for one picture of a screen, a window or a tab, as the person picks it in the browser's own dialog.
// Null when they cancel. The capture stops as soon as the picture is taken.
export async function takeScreenshot(): Promise<File | null> {
  if (!canCapture()) throw new Error(cannotCaptureWords());
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getDisplayMedia({ video: true, audio: false });
  } catch (e) {
    if ((e as Error).name === "NotAllowedError" || (e as Error).name === "AbortError") return null;
    throw new Error(`The screen could not be captured: ${(e as Error).message}`);
  }
  try {
    const video = document.createElement("video");
    video.muted = true; video.playsInline = true; video.srcObject = stream;
    await video.play();
    // The first frame, once it is there.
    if (!video.videoWidth) await new Promise<void>((ok) => video.addEventListener("loadeddata", () => ok(), { once: true }));
    await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));
    const c = document.createElement("canvas");
    c.width = video.videoWidth; c.height = video.videoHeight;
    c.getContext("2d")!.drawImage(video, 0, 0, c.width, c.height);
    const blob = await new Promise<Blob | null>((ok) => c.toBlob(ok, "image/png"));
    if (!blob) throw new Error("The screen could not be read.");
    return new File([blob], named(new Date()), { type: "image/png" });
  } finally {
    for (const t of stream.getTracks()) t.stop();
  }
}
