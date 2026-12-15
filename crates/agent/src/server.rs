//! A model server of the person's own: the place a local-model account's program is pointed at, in place of its
//! maker's service. The first supported way is Claude Code with a server that speaks Anthropic's Messages API
//! (`POST /v1/messages`), such as llama.cpp's server or a LiteLLM proxy. Workroom has no agent loop of its own: the
//! unmodified program runs, told where its model is with its own variables ([`ModelServer::env`]).
//!
//! - The address is `http://HOST[:PORT]` or `https://HOST[:PORT]` and nothing more ([`parse_base_url`]): no name and
//!   password, no path, no question mark. The host is a plain name or an IPv4 address.
//! - A fenced program reaches that one place and no other. A plain HTTP server is reached at a fixed address inside
//!   the sandbox, the fence's bridge, which the proxy outside joins to the server (`proxy`): the program is never
//!   told the server's real address, and names no place it could change. An HTTPS server is reached as every other
//!   listed place is, by a tunnel the program's own TLS runs in, and is the only place on the list.
//! - Such an account has no sign-in: no sign-in file is shown to it, and the token it is given is a placeholder
//!   ([`PLACEHOLDER_TOKEN`]) that says so, not a secret. No key is held here. A server that wants a real key is not
//!   supported yet.

use std::net::Ipv4Addr;

/// What the program sends as its token: a word that is no secret and says what it is. Claude Code wants one set
/// before it starts; a local server ignores it.
pub const PLACEHOLDER_TOKEN: &str = "workroom-local-model-no-key";

/// The longest model name.
pub const MAX_MODEL: usize = 200;
/// The longest address, as written.
const MAX_URL: usize = 300;

/// How a model server is spoken to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    pub fn word(self) -> &'static str {
        match self {
            Scheme::Http => "http",
            Scheme::Https => "https",
        }
    }
}

/// A local-model account's server and the model it is asked for (`base_url` and `model` of `[accounts.ID]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelServer {
    pub scheme: Scheme,
    /// A plain host name or an IPv4 address, in lower case.
    pub host: String,
    pub port: u16,
    /// The model's name as the server knows it.
    pub model: String,
}

/// An address from what the settings say, or why it is refused: the scheme, the host and the port.
///
/// Only `http://HOST[:PORT]` and `https://HOST[:PORT]`, with at most one `/` after it. Without a port it is 80 or 443.
/// A name and password (`user:pass@`), a path, a question mark, a `#`, a `%`, a backslash and an IPv6 address in
/// brackets are refused: the address names one place, and nothing in it may be read as another. A host that looks
/// like a number must be an IPv4 address written the usual way, so `2130706433` and `0x7f.1` are not hosts.
pub fn parse_base_url(text: &str) -> Result<(Scheme, String, u16), String> {
    let bad = |why: &str| Err(format!("base_url {text:?}: {why}"));
    if text.len() > MAX_URL || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return bad("an address is one line with no spaces");
    }
    let lower = text.to_ascii_lowercase();
    let (scheme, rest) = if let Some(rest) = lower.strip_prefix("http://") {
        (Scheme::Http, rest)
    } else if let Some(rest) = lower.strip_prefix("https://") {
        (Scheme::Https, rest)
    } else {
        return bad("give the server as http://HOST:PORT or https://HOST:PORT");
    };
    if rest.contains('@') {
        return bad(
            "an address with a name or password in it is refused; a key is never written here",
        );
    }
    let place = rest.strip_suffix('/').unwrap_or(rest);
    if place.contains(['/', '?', '#', '%', '\\']) {
        return bad(
            "give the server's host and port only, with no path: the program adds /v1/messages itself",
        );
    }
    if place.contains(['[', ']']) {
        return bad("an IPv6 address is not taken yet; give a host name or an IPv4 address");
    }
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) => match port.parse::<u16>() {
            Ok(n) if n != 0 && port.bytes().all(|b| b.is_ascii_digit()) => (host, n),
            _ => return bad("the port is a number from 1 to 65535"),
        },
        None => (
            place,
            match scheme {
                Scheme::Http => 80,
                Scheme::Https => 443,
            },
        ),
    };
    if host.is_empty() {
        return bad("the host is missing");
    }
    // The same rule as a place on a network list: letters, digits, dots and dashes.
    let Ok(places) = proxy::parse_places(&format!("{host}:{port}")) else {
        return bad("the host is a plain name or an IPv4 address");
    };
    let Some((host, port)) = places.into_iter().next() else {
        return bad("the host is missing");
    };
    if host.contains("..") || host.ends_with(['.', '-']) {
        return bad("the host is a plain name or an IPv4 address");
    }
    let last = host.rsplit('.').next().unwrap_or("");
    if last.starts_with(|c: char| c.is_ascii_digit()) && host.parse::<Ipv4Addr>().is_err() {
        return bad(
            "a host that is a number is an IPv4 address written as four numbers, such as 127.0.0.1",
        );
    }
    Ok((scheme, host, port))
}

/// Is this a model's name? One word of letters, digits and `. _ : / - @ +`, as servers name models
/// (`qwen2.5-coder:32b`, `unsloth/Qwen3-Coder-GGUF`).
pub fn model_ok(text: &str) -> Result<(), String> {
    let ok = !text.is_empty()
        && text.len() <= MAX_MODEL
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:/-@+".contains(c))
        && !text.starts_with('-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "model {text:?}: a model is named with at most {MAX_MODEL} letters, digits and . _ : / - @ +"
        ))
    }
}

impl ModelServer {
    /// A model server from an account's `base_url` and `model`.
    pub fn parse(base_url: &str, model: &str) -> Result<ModelServer, String> {
        let (scheme, host, port) = parse_base_url(base_url)?;
        model_ok(model)?;
        Ok(ModelServer {
            scheme,
            host,
            port,
            model: model.to_string(),
        })
    }

    /// The server's place, `host:port`, as the proxy counts it.
    pub fn place(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// The address written out in full, port included.
    pub fn base_url(&self) -> String {
        format!("{}://{}:{}", self.scheme.word(), self.host, self.port)
    }

    /// The server as the proxy joins plain requests to it: only a plain HTTP server is reached that way.
    pub fn joined(&self) -> Option<(String, u16)> {
        (self.scheme == Scheme::Http).then(|| (self.host.clone(), self.port))
    }

    /// The whole list of places a program of this account may open a tunnel to: the server itself when it speaks
    /// HTTPS, and nothing when it speaks plain HTTP. Never the kind's own list: a local-model account reaches its
    /// server and no other place.
    pub fn tunnels(&self) -> Vec<(String, u16)> {
        match self.scheme {
            Scheme::Https => vec![(self.host.clone(), self.port)],
            Scheme::Http => vec![],
        }
    }

    /// The variables that point Claude Code at this server inside the sandbox. `bridge` is the fence's own address
    /// there (`http://127.0.0.1:8080`), which stands for a plain HTTP server.
    ///
    /// - `ANTHROPIC_BASE_URL`: the bridge for a plain HTTP server, the server's own address for an HTTPS one.
    /// - `ANTHROPIC_AUTH_TOKEN`: the placeholder. Never `ANTHROPIC_API_KEY`: Claude Code in `-p` mode prefers a key
    ///   whenever one is set, and no account of Workroom's is given one.
    /// - `ANTHROPIC_MODEL` and the names Claude Code maps its own model words to (its small, fast model included):
    ///   all the one model, so no request names a model the server does not have.
    /// - For a plain HTTP server, `NO_PROXY` for the bridge's address, and the proxy variables for `http://` empty:
    ///   the program then speaks to the bridge itself. Asked to go through a proxy it would send the address to the
    ///   proxy, which refuses a request that names a place.
    pub fn env(&self, bridge: &str) -> Vec<(&'static str, String)> {
        let mut out = vec![
            (
                "ANTHROPIC_BASE_URL",
                match self.scheme {
                    Scheme::Http => bridge.to_string(),
                    Scheme::Https => self.base_url(),
                },
            ),
            ("ANTHROPIC_AUTH_TOKEN", PLACEHOLDER_TOKEN.to_string()),
        ];
        for name in [
            "ANTHROPIC_MODEL",
            "ANTHROPIC_SMALL_FAST_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
        ] {
            out.push((name, self.model.clone()));
        }
        if self.scheme == Scheme::Http {
            let host = bridge
                .strip_prefix("http://")
                .and_then(|rest| rest.split(':').next())
                .unwrap_or("127.0.0.1");
            for name in ["NO_PROXY", "no_proxy"] {
                out.push((name, format!("{host},localhost")));
            }
            for name in ["HTTP_PROXY", "http_proxy"] {
                out.push((name, String::new()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRIDGE: &str = "http://127.0.0.1:8080";

    #[test]
    fn an_address_is_a_scheme_a_host_and_a_port_and_nothing_more() {
        for (text, want) in [
            ("http://127.0.0.1:8010", (Scheme::Http, "127.0.0.1", 8010)),
            ("http://127.0.0.1:8010/", (Scheme::Http, "127.0.0.1", 8010)),
            (
                "HTTP://Models.Example:4000",
                (Scheme::Http, "models.example", 4000),
            ),
            ("http://gpu-box", (Scheme::Http, "gpu-box", 80)),
            (
                "https://llm.example.org",
                (Scheme::Https, "llm.example.org", 443),
            ),
            (
                "https://llm.example.org:8443",
                (Scheme::Https, "llm.example.org", 8443),
            ),
        ] {
            let (scheme, host, port) = parse_base_url(text).unwrap();
            assert_eq!((scheme, host.as_str(), port), want, "{text}");
        }
        for (text, why) in [
            ("127.0.0.1:8010", "http://HOST:PORT"),
            ("ftp://127.0.0.1:8010", "http://HOST:PORT"),
            ("http:/127.0.0.1:8010", "http://HOST:PORT"),
            ("http://", "host is missing"),
            ("http://:8010", "host is missing"),
            ("http://user:pass@127.0.0.1:8010", "name or password"),
            ("http://key@models.example", "name or password"),
            ("http://127.0.0.1:8010@other.example", "name or password"),
            ("http://127.0.0.1:8010/v1", "no path"),
            ("http://127.0.0.1:8010//", "no path"),
            ("http://127.0.0.1:8010/../x", "no path"),
            ("http://127.0.0.1:8010?x=1", "no path"),
            ("http://127.0.0.1:8010#x", "no path"),
            ("http://127.0.0.1%2e1:8010", "no path"),
            ("http://127.0.0.1\\@other.example", "name or password"),
            ("http://127.0.0.1\\other", "no path"),
            ("http://[::1]:8010", "IPv6"),
            ("http://127.0.0.1:0", "port"),
            ("http://127.0.0.1:99999", "port"),
            ("http://127.0.0.1:80a", "port"),
            ("http://127.0.0.1:", "port"),
            ("http://a:b:8010", "plain name"),
            ("http://under_score:8010", "plain name"),
            ("http://-dash:8010", "plain name"),
            ("http://dot.:8010", "plain name"),
            ("http://a..b:8010", "plain name"),
            ("http://2130706433:8010", "four numbers"),
            ("http://127.1:8010", "four numbers"),
            ("http://0x7f.0.0.1:8010", "four numbers"),
            ("http://127.0.0.1.:8010", "plain name"),
            ("http://127.0.0.1 :8010", "no spaces"),
            ("http://127.0.0.1:8010\nx", "no spaces"),
        ] {
            let said = parse_base_url(text).unwrap_err();
            assert!(said.contains(why), "{text}: {said}");
        }
        assert!(parse_base_url(&format!("http://{}:1", "a".repeat(400))).is_err());
    }

    #[test]
    fn a_model_is_one_plain_word() {
        for ok in [
            "qwen2.5-coder:32b",
            "unsloth/Qwen3-Coder-GGUF",
            "m",
            "a_b@1+x",
        ] {
            assert_eq!(model_ok(ok), Ok(()), "{ok}");
        }
        let long = "m".repeat(MAX_MODEL + 1);
        for bad in [
            "",
            "two words",
            "-flag",
            "a\nb",
            "é",
            "a;b",
            "$(x)",
            long.as_str(),
        ] {
            assert!(model_ok(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_plain_http_server_is_the_bridge_to_the_program_and_an_https_one_is_its_only_tunnel() {
        let plain = ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap();
        assert_eq!(plain.joined(), Some(("127.0.0.1".into(), 8010)));
        assert!(plain.tunnels().is_empty());
        assert_eq!(plain.place(), "127.0.0.1:8010");
        let env = plain.env(BRIDGE);
        let get = |env: &[(&str, String)], name: &str| {
            env.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
        };
        // The program is told the bridge, never the server's own address.
        assert_eq!(get(&env, "ANTHROPIC_BASE_URL").as_deref(), Some(BRIDGE));
        assert!(env.iter().all(|(_, v)| !v.contains("8010")));
        assert_eq!(
            get(&env, "NO_PROXY").as_deref(),
            Some("127.0.0.1,localhost")
        );
        assert_eq!(get(&env, "HTTP_PROXY").as_deref(), Some(""));

        let tls = ModelServer::parse("https://llm.example.org", "qwen").unwrap();
        assert_eq!(tls.joined(), None);
        assert_eq!(tls.tunnels(), vec![("llm.example.org".to_string(), 443)]);
        let env = tls.env(BRIDGE);
        assert_eq!(
            get(&env, "ANTHROPIC_BASE_URL").as_deref(),
            Some("https://llm.example.org:443")
        );
        assert_eq!(get(&env, "NO_PROXY"), None);
        assert_eq!(get(&env, "HTTP_PROXY"), None);

        for env in [plain.env(BRIDGE), tls.env(BRIDGE)] {
            // A placeholder for a token and no key: Claude Code prefers a key whenever one is set.
            assert_eq!(
                get(&env, "ANTHROPIC_AUTH_TOKEN").as_deref(),
                Some(PLACEHOLDER_TOKEN)
            );
            assert!(env.iter().all(|(n, _)| !n.contains("API_KEY")));
            for name in [
                "ANTHROPIC_MODEL",
                "ANTHROPIC_SMALL_FAST_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            ] {
                assert_eq!(get(&env, name).as_deref(), Some("qwen"), "{name}");
            }
        }
    }
}
