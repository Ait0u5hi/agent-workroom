//! The page over HTTPS (`crate::https`): a plain request sent to the HTTPS address, and the page `/https` that helps a
//! device trust Workroom's local authority.

use super::*;

const HTTPS_HTML: &str = include_str!("../../web/https.html");

/// Can this text be put in a URL as its host? Letters, digits, dots and dashes, an IPv6 address in brackets, and a
/// port; nothing that could end the header or the address early.
fn host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
}

/// The same address over HTTPS, without its query (the page's own addresses carry what they need after `#`, which
/// the browser keeps). A request that changes something is refused rather than sent on: what it carried
/// crossed the network in the clear, and the browser would send it again only if told to keep its method.
pub(super) fn to_https(stream: &mut Conn, req: &Request) {
    let host = req.headers.get("host").map(String::as_str).unwrap_or("");
    if !host_ok(host) {
        return respond(
            stream,
            400,
            "text/plain; charset=utf-8",
            b"a request needs a Host header\n",
        );
    }
    if req.method != "GET" && req.method != "HEAD" {
        return respond_json(
            stream,
            403,
            &json!({"error": format!("this Workroom takes changes over HTTPS only: use https://{host}/")}),
        );
    }
    let path = if req.path.starts_with('/') {
        req.path.as_str()
    } else {
        "/"
    };
    // The path as it was read is decoded: only what is safe in a header goes back into one.
    let path: String = path.chars().filter(|c| c.is_ascii_graphic()).collect();
    respond_with(
        stream,
        308,
        "text/plain; charset=utf-8",
        b"this page is served over HTTPS\n",
        &format!("Location: https://{host}{path}\r\n"),
    )
}

/// The page `/https`: the local authority's name and fingerprint, where to download it, and how to trust it on each
/// kind of device; or, for a certificate of the person's own, that there is nothing to do here.
pub(super) fn respond_https_page(
    stream: &mut Conn,
    req: &Request,
    https: &crate::https::Served,
    port: u16,
) {
    let host = req
        .headers
        .get("host")
        .map(String::as_str)
        .filter(|h| host_ok(h))
        .map_or_else(|| format!("localhost:{port}"), str::to_string);
    let page = format!("https://{host}/");
    let body = match &https.source {
        crate::https::Source::Local { name, fingerprint, names, .. } => HTTPS_HTML
            .replace("{{AUTHORITY}}", &escape(name))
            .replace("{{FINGERPRINT}}", fingerprint)
            .replace("{{NAMES}}", &escape(&names.join(", ")))
            .replace("{{PAGE}}", &escape(&page)),
        crate::https::Source::Own { .. } => format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
             <title>HTTPS · Workroom</title><link rel=\"stylesheet\" href=\"/design/theme.css\"><link rel=\"stylesheet\" href=\"/signin.css\"></head>\
             <body><main><p>This Workroom serves a certificate of its own: a device that trusts the authority that signed it opens \
             the page with no warning, and there is nothing to download here.</p><p><a class=\"button\" href=\"{}\">Open Workroom over HTTPS</a></p></main></body></html>",
            escape(&page)
        ),
    };
    respond(stream, 200, "text/html; charset=utf-8", body.as_bytes())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
