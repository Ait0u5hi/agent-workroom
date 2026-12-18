"""The flow check's `https` part, in a Workroom of its own: `flow.py WORKROOM --only https` runs it alone.
What the parts share is in flowlib.py."""
import hashlib
import http.client
import json
import shutil
import signal
import ssl
import subprocess
import time
from flowlib import check, Workroom, WORKROOM


def https(base, others):
    """The page served over HTTPS by Workroom itself: signed by its local authority, which a device trusts once from
    /https, on the same port as plain HTTP for this machine's own browser; a plain request from elsewhere is sent to
    HTTPS; the authority is kept from one start to the next; a certificate of the person's own is served as it is."""
    conf = base / "https-settings"
    conf.mkdir()
    home = base / "h-https"
    w = Workroom(home, {"WORKROOM_CONFIG": str(conf / "settings.toml"), "WORKROOM_HTTPS": "on"})

    def start(where=w):
        """Start, and give what the start printed after its first line, up to the line naming the home folder."""
        where.start(); others.append(where)
        said = []
        while not said or "home:" not in said[-1]:
            said.append(where.proc.stdout.readline())
            if not said[-1]:
                break
        return "".join(said)

    said = start()
    port = int(w.url.rsplit(":", 1)[1])
    printed = next((l.split("SHA-256", 1)[1].strip() for l in said.splitlines() if "SHA-256" in l), "")
    check("https: signed by Workroom's local authority \"Workroom local authority, " in said and len(printed) == 95
          and "/https there" in said, "a start with https on names its local authority and the SHA-256 to check", said)
    folder = conf / "https"
    check(oct(folder.stat().st_mode & 0o777) == "0o700" and oct((folder / "authority.key").stat().st_mode & 0o777) == "0o600"
          and oct((folder / "server.key").stat().st_mode & 0o777) == "0o600",
          "the authority is kept beside the settings file, in a folder and keys only this user can read")

    def plain(method, path, host=None, body=None):
        c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
        c.request(method, path, body=body, headers={"Host": host or f"127.0.0.1:{port}"})
        r = c.getresponse()
        data = r.read()
        c.close()
        return r.status, data, dict(r.getheaders())

    status, ca, headers = plain("GET", "/workroom-ca.crt", host=f"lan.test:{port}")
    fingerprint = ":".join(f"{b:02X}" for b in hashlib.sha256(ca).digest())
    check(status == 200 and headers.get("Content-Type") == "application/x-x509-ca-cert" and fingerprint == printed,
          "the authority's certificate is served to any device over plain HTTP, and it is the one the start named",
          f"{status} {headers} {fingerprint} {printed}")
    pem = ssl.DER_cert_to_PEM_cert(ca)

    def secure(method, path, name, host=None, body=None, headers=None, trust=pem):
        ctx = ssl.create_default_context(cadata=trust)
        c = http.client.HTTPSConnection("127.0.0.1", port, timeout=30, context=ctx)
        c.sock = ctx.wrap_socket(__import__("socket").create_connection(("127.0.0.1", port), timeout=30), server_hostname=name)
        h = {"Host": host or f"{name}:{port}"}
        if body is not None:
            h["content-type"] = "application/json"
        h.update(headers or {})
        c.request(method, path, body=None if body is None else json.dumps(body), headers=h)
        r = c.getresponse()
        data = r.read()
        c.close()
        return r.status, data, dict(r.getheaders())

    check(w.ok("GET", "/api/state").get("projects") is not None, "this machine's own browser still opens the page over plain HTTP")
    status, _, _ = secure("GET", "/api/state", "localhost")
    check(status == 200, "and over HTTPS, at localhost, with a certificate a device that trusts the authority believes", status)
    status, _, _ = secure("GET", "/api/state", "127.0.0.1")
    check(status == 200, "and at 127.0.0.1", status)
    try:
        secure("GET", "/api/state", "elsewhere.test")
        check(False, "a name the certificate does not cover is not believed")
    except ssl.SSLCertVerificationError as e:
        check("mismatch" in str(e) or "match" in str(e), "a name the certificate does not cover is not believed", e)
    other = ssl.get_server_certificate(("127.0.0.1", port))
    try:
        secure("GET", "/api/state", "localhost", trust=None)
        check(False, "a device that has not trusted the authority is warned")
    except ssl.SSLCertVerificationError:
        check(True, "a device that has not trusted the authority is warned")
    check("BEGIN CERTIFICATE" in other, "the certificate is offered to any client", other[:60])

    status, body, headers = plain("GET", "/api/state", host=f"lan.test:{port}")
    check(status == 308 and headers.get("Location") == f"https://lan.test:{port}/api/state",
          "a plain request from another name is sent to the same address over HTTPS", f"{status} {headers}")
    status, body, _ = plain("POST", "/api/signin", host=f"lan.test:{port}", body=b'{"password": "a guess"}')
    check(status == 403 and b"over HTTPS only" in body, "a plain request that changes something is refused, not sent on", body)
    status, body, _ = plain("POST", "/hooks/nowhere", host=f"lan.test:{port}", body=b"{}")
    check(status != 308 and b"over HTTPS only" not in body, "a hook is still answered over plain HTTP", f"{status} {body}")
    status, page, _ = plain("GET", "/https", host=f"lan.test:{port}")
    page = page.decode()
    check(status == 200 and printed in page and "/workroom-ca.crt" in page and f"https://lan.test:{port}/" in page
          and "iPhone" in page and "Android" in page and "Windows" in page and "localhost, 127.0.0.1" in page,
          "/https tells a device how to trust the authority, with its SHA-256 and the HTTPS address", page[:300])
    check(plain("GET", "/signin.css", host=f"lan.test:{port}")[0] == 200 and plain("GET", "/ui.js", host=f"lan.test:{port}")[0] == 308,
          "its style sheet comes over plain HTTP too; the page itself does not")
    status, _, _ = secure("GET", "/api/state", "localhost", host=f"lan.test:{port}")
    check(status == 403, "over HTTPS, a request addressed to another name is not this user's own browser", status)

    # The next start keeps the authority, so a device trusts it once; a name added is signed for by the same authority.
    w.kill(signal.SIGTERM)
    w.env["WORKROOM_HTTPS_NAMES"] = "lan.test"
    said = start()
    check(f"SHA-256 {printed}" in said, "the authority is the same at the next start", said)
    port = int(w.url.rsplit(":", 1)[1])
    status, _, _ = secure("GET", "/api/state", "lan.test", host=f"localhost:{port}")
    check(status == 200, "a name added in https.names is covered, signed by the same authority", status)

    # A certificate of the person's own.
    w.kill(signal.SIGTERM)
    mine = base / "https-own"
    mine.mkdir()
    shutil.copy(folder / "server.crt", mine / "fullchain.pem")
    shutil.copy(folder / "server.key", mine / "key.pem")
    shutil.rmtree(folder)
    w.env.update(WORKROOM_HTTPS_CERT=str(mine / "fullchain.pem"), WORKROOM_HTTPS_KEY=str(mine / "key.pem"))
    said = start()
    port = int(w.url.rsplit(":", 1)[1])
    check(f"https: with your certificate {mine / 'fullchain.pem'}" in said and not folder.exists(),
          "a certificate of the person's own is served, and no local authority is made", said)
    status, _, _ = secure("GET", "/api/state", "lan.test", host=f"localhost:{port}")
    check(status == 200, "a device that trusts its signer believes it", status)
    status, body, _ = plain("GET", "/workroom-ca.crt", host=f"lan.test:{port}")
    check(status == 404 and plain("GET", "/https", host=f"lan.test:{port}")[0] == 200
          and b"certificate of its own" in plain("GET", "/https", host=f"lan.test:{port}")[1],
          "and there is no authority to download", f"{status} {body}")
    w.kill(signal.SIGTERM)

    # A certificate with no key is refused at the start, in words.
    del w.env["WORKROOM_HTTPS_KEY"]
    r = subprocess.run([WORKROOM, "start", "--home", str(home), "--port", "0"], env=w.env, capture_output=True, text=True, timeout=30)
    check(r.returncode != 0 and "https.cert and https.key go together" in r.stdout + r.stderr,
          "a certificate without its key does not start", r.stdout + r.stderr)

    # Signed in over HTTPS, the session cookie is only ever sent back over HTTPS.
    del w.env["WORKROOM_HTTPS_CERT"]
    pw = "a page password for https"
    subprocess.run([WORKROOM, "password", "set"], env=w.env, input=pw + "\n", capture_output=True, text=True, check=True)
    said = start()
    port = int(w.url.rsplit(":", 1)[1])
    pem = ssl.DER_cert_to_PEM_cert(plain("GET", "/workroom-ca.crt")[1])
    status, body, headers = secure("POST", "/api/signin", "lan.test", host=f"lan.test:{port}", body={"password": pw},
                                   headers={"Origin": f"https://lan.test:{port}"}, trust=pem)
    cookie = headers.get("Set-Cookie", "")
    check(status == 200 and "workroom_session=" in cookie and "Secure" in cookie,
          "a sign-in over HTTPS gets a cookie marked Secure", f"{status} {body} {cookie}")
    token = cookie.split(";")[0]
    status, _, _ = secure("GET", "/api/state", "lan.test", host=f"lan.test:{port}", headers={"Cookie": token}, trust=pem)
    check(status == 200, "and opens the page over HTTPS from another name", status)
    w.kill(signal.SIGTERM)
