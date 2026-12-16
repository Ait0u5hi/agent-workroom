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
//!   ([`PLACEHOLDER_TOKEN`]) that says so, not a secret. No key is held here.
//! - An account can instead have a key ([`KeyHeader`]): a provider from the table [`APIS`] (`api = "anthropic"`), or
//!   a gateway of the person's own that speaks the same API (`base_url`, HTTPS only, with `key_header`). The key is
//!   not here, not in the settings file and not in the sandbox. Such a place is always reached through the bridge,
//!   never by a tunnel: the proxy outside opens the TLS connection itself and writes the key's header into each
//!   request (`proxy`), so the fenced program holds a placeholder ([`PLACEHOLDER_KEYED`]) and speaks plain HTTP to
//!   the bridge. Its network list is empty.

use std::net::Ipv4Addr;
use std::num::NonZeroU32;

/// What the program sends as its token: a word that is no secret and says what it is. Claude Code wants one set
/// before it starts; a local server ignores it.
pub const PLACEHOLDER_TOKEN: &str = "workroom-local-model-no-key";

/// What the program of a key account sends as its token. The proxy takes it out and writes the key's header.
pub const PLACEHOLDER_KEYED: &str = "workroom-placeholder-the-key-is-added-outside-the-sandbox";

/// A provider a key account can name with `api`: where its API is, which header takes the key, and the program
/// that speaks it. A new provider is a new row, with the program that speaks its API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Api {
    /// The word in the settings file.
    pub word: &'static str,
    pub name: &'static str,
    pub host: &'static str,
    pub port: u16,
    /// The header that takes the key, in lower case.
    pub header: &'static str,
    /// The kind of agent program that speaks this API.
    pub kind: crate::kinds::AgentKind,
}

/// The providers known by name.
pub const APIS: [Api; 1] = [Api {
    word: "anthropic",
    name: "the Claude API",
    host: "api.anthropic.com",
    port: 443,
    header: "x-api-key",
    kind: crate::kinds::AgentKind::Claude,
}];

/// The longest name of a header.
const MAX_HEADER: usize = 64;

/// Headers that say how a request is framed or where it goes. None of them can be the one that takes a key.
const NOT_A_KEY_HEADER: [&str; 12] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "upgrade",
    "te",
    "trailer",
    "expect",
    "keep-alive",
    "content-type",
    "accept",
    "user-agent",
];

/// The header of each request that takes a key account's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHeader {
    /// The provider's word when the account names one (`api`), none for a gateway named by its address.
    pub api: Option<&'static str>,
    /// The header's name, in lower case.
    pub header: String,
}

impl KeyHeader {
    /// The header's whole value for a key: the key itself, or `Bearer KEY` when the header is `authorization`.
    pub fn value(&self, key: &str) -> String {
        if self.header == "authorization" {
            format!("Bearer {key}")
        } else {
            key.to_string()
        }
    }
}

/// A header's name from what the settings say (`key_header`), in lower case, or why it is refused.
pub fn key_header_ok(text: &str) -> Result<String, String> {
    let name = text.to_ascii_lowercase();
    let token = !name.is_empty()
        && name.len() <= MAX_HEADER
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-');
    if !token {
        return Err(format!(
            "key_header {text:?}: a header is named with at most {MAX_HEADER} letters, digits and dashes, such as \
             x-api-key or authorization"
        ));
    }
    if NOT_A_KEY_HEADER.contains(&name.as_str()) {
        return Err(format!(
            "key_header {text:?}: that header says how a request is sent, and cannot take a key"
        ));
    }
    Ok(name)
}

/// The longest model name.
pub const MAX_MODEL: usize = 200;
/// The longest address, as written.
const MAX_URL: usize = 300;

/// The fewest and the most tokens an account's `context_tokens` may say. Under the first no agent program can work;
/// over the second no model is known.
pub const MIN_CONTEXT_TOKENS: u32 = 1024;
pub const MAX_CONTEXT_TOKENS: u32 = 10_000_000;

/// The variable that tells Claude Code how many tokens its model takes.
pub const CONTEXT_TOKENS_VAR: &str = "CLAUDE_CODE_MAX_CONTEXT_TOKENS";

/// The variable that turns Claude Code's tool search off, and its value: on a model server of the person's own
/// (`ENABLE_TOOL_SEARCH=false`, every tool's definition sent with each request).
pub const TOOL_SEARCH_OFF: (&str, &str) = ("ENABLE_TOOL_SEARCH", "false");

/// How many tokens a model takes, from what the settings say (`context_tokens`), or why it is refused: a whole
/// number written in digits only, from [`MIN_CONTEXT_TOKENS`] to [`MAX_CONTEXT_TOKENS`].
pub fn context_tokens_ok(text: &str) -> Result<NonZeroU32, String> {
    let digits = !text.is_empty() && text.len() <= 10 && text.bytes().all(|b| b.is_ascii_digit());
    let number = text
        .parse::<u32>()
        .ok()
        .filter(|n| digits && (MIN_CONTEXT_TOKENS..=MAX_CONTEXT_TOKENS).contains(n))
        .and_then(NonZeroU32::new);
    match number {
        Some(n) => Ok(n),
        None => Err(format!(
            "context_tokens {text:?}: how many tokens the model takes is a whole number from \
             {MIN_CONTEXT_TOKENS} to {MAX_CONTEXT_TOKENS}, such as 131072"
        )),
    }
}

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
    /// The model's name as the server knows it. Empty only for a key account that leaves the choice to the program.
    pub model: String,
    /// The header that takes the account's key, for a key account. None: a server that wants no key.
    pub key: Option<KeyHeader>,
    /// How many tokens the model takes, when the account says so (`context_tokens`): the program is told, in place
    /// of the size it assumes for a model it does not know. Only a local-model account has one.
    pub context_tokens: Option<NonZeroU32>,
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
            key: None,
            context_tokens: None,
        })
    }

    /// A key account's place: the provider named by `api`, or the gateway at `base_url` with `key_header`. One of
    /// the two, never both. `model` may be empty: the program then asks for its own models.
    ///
    /// A gateway is HTTPS only: a key is not sent where anyone on the way can read it.
    pub fn keyed(
        api: &str,
        base_url: &str,
        key_header: &str,
        model: &str,
    ) -> Result<ModelServer, String> {
        if !model.is_empty() {
            model_ok(model)?;
        }
        let (host, port, key) = if !api.is_empty() {
            let Some(known) = APIS.iter().find(|a| a.word == api) else {
                return Err(format!(
                    "api {api:?}: the providers known by name are: {}. For another place that speaks the same API, \
                     give base_url and key_header instead",
                    APIS.map(|a| a.word).join(", ")
                ));
            };
            if !base_url.is_empty() || !key_header.is_empty() {
                return Err(format!(
                    "api = {api:?} names the place and the header ({}:{}, {}); base_url and key_header are for a \
                     gateway of your own, in place of api",
                    known.host, known.port, known.header
                ));
            }
            let key = KeyHeader {
                api: Some(known.word),
                header: known.header.to_string(),
            };
            (known.host.to_string(), known.port, key)
        } else {
            if base_url.is_empty() {
                return Err(
                    "key_header is the header that takes a key account's key, which also needs base_url (the \
                     gateway's address) or, in place of both, api"
                        .into(),
                );
            }
            let (scheme, host, port) = parse_base_url(base_url)?;
            if scheme != Scheme::Https {
                return Err(format!(
                    "base_url {base_url:?}: a key is sent over HTTPS only; a plain HTTP server is one that wants no \
                     key (leave key_header out)"
                ));
            }
            let key = KeyHeader {
                api: None,
                header: key_header_ok(key_header)?,
            };
            (host, port, key)
        };
        Ok(ModelServer {
            scheme: Scheme::Https,
            host,
            port,
            model: model.to_string(),
            key: Some(key),
            context_tokens: None,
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

    /// Is this server reached through the bridge, which the proxy joins to it? A plain HTTP server is, and so is
    /// every place with a key, whose TLS the proxy speaks itself.
    pub fn bridged(&self) -> bool {
        self.scheme == Scheme::Http || self.key.is_some()
    }

    /// The server as the proxy joins plain requests to it with nothing added: only a plain HTTP server without a
    /// key is reached that way.
    pub fn joined(&self) -> Option<(String, u16)> {
        (self.scheme == Scheme::Http && self.key.is_none()).then(|| (self.host.clone(), self.port))
    }

    /// The whole list of places a program of this account may open a tunnel to: the server itself when it speaks
    /// HTTPS and wants no key, and nothing when it is reached through the bridge. Never the kind's own list: a
    /// local-model account reaches its server and no other place. A place with a key has no tunnel: inside one the
    /// proxy could add nothing, and the program has no key to send.
    pub fn tunnels(&self) -> Vec<(String, u16)> {
        if self.bridged() {
            vec![]
        } else {
            vec![(self.host.clone(), self.port)]
        }
    }

    /// The variables that point Claude Code at this server inside the sandbox. `bridge` is the fence's own address
    /// there (`http://127.0.0.1:8080`), which stands for a plain HTTP server.
    ///
    /// - `ANTHROPIC_BASE_URL`: the bridge for a plain HTTP server and for a place with a key, the server's own
    ///   address for an HTTPS one that wants no key.
    /// - `ANTHROPIC_AUTH_TOKEN`: a placeholder, also for a key account, whose key the proxy adds outside. Never
    ///   `ANTHROPIC_API_KEY`: Claude Code in `-p` mode prefers a key whenever one is set, and no account of
    ///   Workroom's is given one.
    /// - `ANTHROPIC_MODEL` and the names Claude Code maps its own model words to (its small, fast model included):
    ///   all the one model, so no request names a model the server does not have. None of them when a key account
    ///   names no model.
    /// - `CLAUDE_CODE_MAX_CONTEXT_TOKENS` when the account says how many tokens its model takes (`context_tokens`).
    ///   Claude Code does not ask a server for that: for a model it does not know it assumes a size of its own,
    ///   which was far more than a local server allowed when this was written, so a long conversation was sent
    ///   whole and refused by the server in place of being shortened by the program first.
    /// - `ENABLE_TOOL_SEARCH=false` for a server of the person's own (no key). Claude Code searches for tools by
    ///   default behind any base URL, and answers with `tool_reference` parts, which only Anthropic's API reads: a
    ///   llama.cpp server's chat template refused them with a 500 ("Unexpected content part type tool_reference"),
    ///   and every later request of the conversation carried them, so the turn failed after minutes of retries. A
    ///   key account's service is Anthropic's API or a gateway to it, and keeps the program's default.
    /// - For a server behind the bridge, `NO_PROXY` for the bridge's address, and the proxy variables for `http://` empty:
    ///   the program then speaks to the bridge itself. Asked to go through a proxy it would send the address to the
    ///   proxy, which refuses a request that names a place.
    pub fn env(&self, bridge: &str) -> Vec<(&'static str, String)> {
        let mut out = vec![
            (
                "ANTHROPIC_BASE_URL",
                if self.bridged() {
                    bridge.to_string()
                } else {
                    self.base_url()
                },
            ),
            (
                "ANTHROPIC_AUTH_TOKEN",
                if self.key.is_some() {
                    PLACEHOLDER_KEYED
                } else {
                    PLACEHOLDER_TOKEN
                }
                .to_string(),
            ),
        ];
        let models: &[&'static str] = if self.model.is_empty() {
            &[]
        } else {
            &[
                "ANTHROPIC_MODEL",
                "ANTHROPIC_SMALL_FAST_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
            ]
        };
        for name in models {
            out.push((*name, self.model.clone()));
        }
        if let Some(tokens) = self.context_tokens {
            out.push((CONTEXT_TOKENS_VAR, tokens.to_string()));
        }
        if self.key.is_none() {
            out.push((TOOL_SEARCH_OFF.0, TOOL_SEARCH_OFF.1.to_string()));
        }
        if self.bridged() {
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

    #[test]
    fn the_context_size_is_a_whole_number_within_its_bounds() {
        for (text, want) in [
            ("1024", 1024),
            ("65536", 65536),
            ("131072", 131072),
            ("10000000", 10_000_000),
        ] {
            assert_eq!(
                context_tokens_ok(text).map(NonZeroU32::get),
                Ok(want),
                "{text}"
            );
        }
        for bad in [
            "",
            "0",
            "1023",
            "10000001",
            "4294967296",
            "99999999999999999999",
            "-131072",
            "+131072",
            "131072.0",
            "131_072",
            "131k",
            "1e6",
            " 131072",
            "0x20000",
        ] {
            let said = context_tokens_ok(bad).unwrap_err();
            assert!(
                said.contains("a whole number from 1024 to 10000000"),
                "{bad}: {said}"
            );
        }
    }

    #[test]
    fn the_program_is_told_the_context_size_only_when_the_account_says_one() {
        let get = |env: &[(&str, String)]| {
            env.iter()
                .find(|(n, _)| *n == CONTEXT_TOKENS_VAR)
                .map(|(_, v)| v.clone())
        };
        for url in ["http://127.0.0.1:8010", "https://llm.example.org"] {
            let mut server = ModelServer::parse(url, "qwen").unwrap();
            assert_eq!(server.context_tokens, None);
            let before = server.env(BRIDGE);
            assert_eq!(get(&before), None, "{url}");
            server.context_tokens = NonZeroU32::new(131_072);
            let after = server.env(BRIDGE);
            assert_eq!(get(&after).as_deref(), Some("131072"), "{url}");
            // Nothing else changes.
            let rest: Vec<_> = after
                .into_iter()
                .filter(|(n, _)| *n != CONTEXT_TOKENS_VAR)
                .collect();
            assert_eq!(rest, before, "{url}");
        }
        assert_eq!(CONTEXT_TOKENS_VAR, "CLAUDE_CODE_MAX_CONTEXT_TOKENS");
        let keyed = ModelServer::keyed("anthropic", "", "", "").unwrap();
        assert_eq!(
            (keyed.context_tokens, get(&keyed.env(BRIDGE))),
            (None, None)
        );
    }

    #[test]
    fn a_server_of_ones_own_is_asked_with_no_tool_search_and_a_key_account_keeps_it() {
        let search = |env: Vec<(&'static str, String)>| {
            env.into_iter()
                .find(|(n, _)| *n == TOOL_SEARCH_OFF.0)
                .map(|(_, v)| v)
        };
        for url in ["http://127.0.0.1:8010", "https://llm.example.org"] {
            let server = ModelServer::parse(url, "m").unwrap();
            assert_eq!(
                search(server.env(BRIDGE)).as_deref(),
                Some("false"),
                "{url}"
            );
        }
        assert_eq!(TOOL_SEARCH_OFF, ("ENABLE_TOOL_SEARCH", "false"));
        let api = ModelServer::keyed("anthropic", "", "", "").unwrap();
        let gate =
            ModelServer::keyed("", "https://llm.example.org:8443", "Authorization", "m1").unwrap();
        assert_eq!(search(api.env(BRIDGE)), None);
        assert_eq!(search(gate.env(BRIDGE)), None);
    }

    #[test]
    fn a_key_account_names_a_provider_or_an_https_gateway_with_its_header() {
        let api = ModelServer::keyed("anthropic", "", "", "").unwrap();
        assert_eq!(
            (api.place().as_str(), api.scheme, api.model.as_str()),
            ("api.anthropic.com:443", Scheme::Https, "")
        );
        assert_eq!(
            api.key,
            Some(KeyHeader {
                api: Some("anthropic"),
                header: "x-api-key".into()
            })
        );
        let gate =
            ModelServer::keyed("", "https://llm.example.org:8443", "Authorization", "m1").unwrap();
        assert_eq!(gate.place(), "llm.example.org:8443");
        let header = gate.key.clone().unwrap();
        assert_eq!(
            (header.api, header.header.as_str()),
            (None, "authorization")
        );
        // The header's value: the key itself, or a bearer token for `authorization`.
        assert_eq!(header.value("k1"), "Bearer k1");
        assert_eq!(api.key.as_ref().unwrap().value("k1"), "k1");
        for (api, url, header, model, why) in [
            ("openai", "", "", "", "known by name"),
            (
                "anthropic",
                "https://llm.example.org",
                "",
                "",
                "in place of api",
            ),
            ("anthropic", "", "x-api-key", "", "in place of api"),
            ("", "", "x-api-key", "", "also needs base_url"),
            ("", "http://llm.example.org", "x-api-key", "", "HTTPS only"),
            ("", "https://llm.example.org/v1", "x-api-key", "", "no path"),
            (
                "",
                "https://key@llm.example.org",
                "x-api-key",
                "",
                "name or password",
            ),
            ("", "https://llm.example.org", "", "", "a header is named"),
            (
                "",
                "https://llm.example.org",
                "x api key",
                "",
                "a header is named",
            ),
            (
                "",
                "https://llm.example.org",
                "x-api-key: v",
                "",
                "a header is named",
            ),
            (
                "",
                "https://llm.example.org",
                "x-key\r\nhost",
                "",
                "a header is named",
            ),
            (
                "",
                "https://llm.example.org",
                "Host",
                "",
                "cannot take a key",
            ),
            (
                "",
                "https://llm.example.org",
                "transfer-encoding",
                "",
                "cannot take a key",
            ),
            ("anthropic", "", "", "two words", "a model is named"),
        ] {
            let said = ModelServer::keyed(api, url, header, model).unwrap_err();
            assert!(said.contains(why), "{api} {url} {header}: {said}");
        }
    }

    #[test]
    fn a_place_with_a_key_is_behind_the_bridge_with_no_tunnel_and_a_placeholder() {
        for server in [
            ModelServer::keyed("anthropic", "", "", "").unwrap(),
            ModelServer::keyed("", "https://llm.example.org", "x-api-key", "m1").unwrap(),
        ] {
            // No tunnel: inside one the proxy could add nothing. And not the plain join, which adds nothing.
            assert!(server.bridged() && server.tunnels().is_empty() && server.joined().is_none());
            let env = server.env(BRIDGE);
            let get = |name: &str| {
                env.iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v.as_str())
            };
            assert_eq!(get("ANTHROPIC_BASE_URL"), Some(BRIDGE));
            assert_eq!(get("ANTHROPIC_AUTH_TOKEN"), Some(PLACEHOLDER_KEYED));
            assert_eq!(get("NO_PROXY"), Some("127.0.0.1,localhost"));
            assert_eq!(get("HTTP_PROXY"), Some(""));
            assert!(env.iter().all(|(n, _)| !n.contains("API_KEY")));
            // The program is not told where its requests go.
            assert!(env.iter().all(|(_, v)| !v.contains(&server.host)));
            assert_eq!(
                get("ANTHROPIC_MODEL"),
                Some(server.model.as_str()).filter(|m| !m.is_empty())
            );
        }
    }
}
