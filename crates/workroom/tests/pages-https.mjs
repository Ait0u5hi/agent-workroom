// The page over HTTPS from Workroom itself, opened from another computer on the network. The browser maps a made-up
// name, lan.test, to this machine and trusts the certificate Workroom's local authority signed for it (as a device
// does once the authority is trusted from /https), so the address is a secure one: the microphone, copying and
// randomUUID are there, where at plain http they are not (pages-plain-http.mjs).
//   node pages-https.mjs WORKROOM [PICTURE-FOLDER]
import { startWorkroom } from "./kitpage.mjs";
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

process.env.WORKROOM_HTTPS = "on";
process.env.WORKROOM_HTTPS_NAMES = "lan.test";
// What the browser is told to trust: the key of the certificate made for this machine at the start.
const spki = (base) => {
  const cert = new crypto.X509Certificate(fs.readFileSync(`${base}/https/server.crt`));
  return crypto.createHash("sha256").update(cert.publicKey.export({ type: "spki", format: "der" })).digest("base64");
};
const w = await startWorkroom("pages-https", {
  browserArgs: (base) => ["--host-resolver-rules=MAP lan.test 127.0.0.1", `--ignore-certificate-errors-spki-list=${spki(base)}`],
});
const { b, ok, url, base, bin, shot } = w;

try {
  const port = new URL(url).port;
  const secret = ["a page", "password", "over https"].join(" ");
  execFileSync(path.resolve(bin), ["password", "set"], { input: `${secret}\n`, env: { ...process.env, WORKROOM_CONFIG: `${base}/settings.toml` } });

  // The helper page, over plain http, as a device that does not trust the authority yet opens it.
  await b.evaluate(`location.href = ${JSON.stringify(`http://lan.test:${port}/https`)}`);
  await b.until("document.readyState === 'complete' && !!document.querySelector('#fingerprint')", "the page that helps a device trust the authority", 20000);
  const authority = new crypto.X509Certificate(fs.readFileSync(`${base}/https/authority.crt`));
  const shown = { print: await b.text("#fingerprint"), names: await b.text("#names"), href: await b.evaluate("document.querySelector('a.button[href^=\"https:\"]').getAttribute('href')") };
  ok(shown.print === authority.fingerprint256 && /lan\.test/.test(shown.names)
    && shown.href === `https://lan.test:${port}/`,
    "/https shows the authority's SHA-256, the names it signed for, and the HTTPS address", `${JSON.stringify(shown)} ${authority.fingerprint256}`);
  await shot("https-help.png");

  // The page's plain address from another computer goes to HTTPS, and is a secure page there.
  await b.evaluate(`location.href = ${JSON.stringify(`http://lan.test:${port}/`)}`);
  await b.until("document.readyState === 'complete' && !!document.querySelector('#signin')", "the sign-in page", 20000);
  ok(await b.evaluate("location.href") === `https://lan.test:${port}/`, "the plain address is sent to HTTPS", await b.evaluate("location.href"));
  await b.type("#password", secret);
  await b.click("#signin button");
  await b.until("!!document.querySelector('#project-add')", "the page itself after the sign-in", 30000);
  await b.evaluate("localStorage.setItem('workroom.setup', 'done')");
  await b.goto(`https://lan.test:${port}/#overview`); await b.wait("#view-overview:not([hidden])", 20000); await b.settle();
  ok(await b.evaluate("window.isSecureContext") === true && await b.evaluate("typeof crypto.randomUUID") === "function"
    && await b.evaluate("typeof navigator.clipboard") === "object",
    "over HTTPS the page is a secure one: randomUUID and the Clipboard API are there",
    `secure=${await b.evaluate("window.isSecureContext")}`);

  // The microphone is offered, not refused for want of a secure address.
  await b.click("#task-new"); await b.wait("#task-dialog:not([hidden]) #task-prompt", 5000);
  await b.click("#task-mic");
  await b.until("!!document.querySelector('[data-mic-panel]')", "the microphone's panel", 5000);
  const panel = await b.evaluate("document.querySelector('[data-mic-panel]').dataset.micPanel");
  ok(panel !== "insecure", "the microphone works at the HTTPS address", `${panel}: ${await b.text("[data-mic-panel]")}`);
  await shot("https-mic.png");
  await b.evaluate("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))");
} catch (e) {
  await w.done(e);
}
await w.done();
