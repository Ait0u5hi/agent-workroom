//! HTTPS for the page, served by Workroom itself on its own port. Browsers give the microphone, the clipboard and the
//! like only to a secure page, so a page reached from another machine over plain HTTP cannot use them.
//!
//! The certificate is either the person's own (`https.cert` and `https.key`, PEM files: what a company's own
//! authority signed, or one made by hand), or one Workroom signs with a local certificate authority of its own, made
//! the first time it is needed and kept beside the settings file in `https/`. A device trusts that authority once
//! (the page `/https` says how, and serves its certificate at `/workroom-ca.crt`); from then on every certificate it
//! signs for this machine is trusted there. Its key never leaves the folder, which only this user can read: whoever
//! holds it could make a certificate any device that trusts the authority would believe, for any name.
//!
//! `https = auto` (the default) serves HTTPS when the page listens beyond this machine, `on` always, `off` never.
//! Plain HTTP still answers on the same port: to this machine's own browser at its own address, to a webhook, and for
//! the pages that help a device trust the authority. Any other plain request is sent to the HTTPS address.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

use crate::fsutil::{private_dir, write_atomic, WriteOpts};
use crate::settings::Settings;

/// How long a certificate Workroom signs for this machine is good for. Apple's devices take no longer than 398 days
/// from an authority they trust, whoever made it.
const SERVER_DAYS: i64 = 397;
/// A certificate with fewer days than this left is signed again at the next start.
const RENEW_DAYS: i64 = 30;
/// How long the local authority is good for.
const AUTHORITY_YEARS: i16 = 10;

/// Where the certificate came from, for the start's words and the page `/https`.
#[derive(Debug, Clone)]
pub enum Source {
    /// The person's own files.
    Own { cert: PathBuf },
    /// Workroom's local authority: its certificate (DER), its name, the SHA-256 of that certificate, and the names
    /// the certificate for this machine covers.
    Local {
        authority: Vec<u8>,
        name: String,
        fingerprint: String,
        names: Vec<String>,
    },
}

/// HTTPS as this start serves it.
#[derive(Clone)]
pub struct Served {
    pub config: Arc<rustls::ServerConfig>,
    pub source: Source,
}

/// Is HTTPS wanted for a page that listens on `host`? `auto` (or no value): when it listens beyond this machine.
pub fn wanted(settings: &Settings, host: IpAddr) -> Result<bool, String> {
    match settings
        .get("https.serve")
        .map(|(v, _)| v)
        .filter(|v| !v.is_empty())
        .as_deref()
    {
        None | Some("auto") => Ok(!host.is_loopback()),
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        Some(other) => Err(format!("https.serve is auto, on or off, not {other}")),
    }
}

/// The folder of the local authority: `https/`, beside the settings file.
pub fn folder_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("https"))
}

/// What this start serves over HTTPS, if it does: the person's own certificate when `https.cert` names one, else
/// one the local authority signs for `host` and this machine's names.
pub fn load(settings: &Settings, host: IpAddr) -> Result<Option<Served>, String> {
    if !wanted(settings, host)? {
        return Ok(None);
    }
    let value = |key: &str| {
        settings
            .get(key)
            .map(|(v, _)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let (chain, key, source) = match (value("https.cert"), value("https.key")) {
        (Some(cert), Some(key)) => {
            let chain = CertificateDer::pem_file_iter(&cert)
                .map_err(|e| format!("https.cert: cannot read {cert}: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("https.cert: {cert} holds no certificate that can be read: {e}"))?;
            if chain.is_empty() {
                return Err(format!("https.cert: {cert} holds no certificate"));
            }
            let key = PrivateKeyDer::from_pem_file(&key).map_err(|e| format!("https.key: cannot read a private key from {key}: {e}"))?;
            (chain, key, Source::Own { cert: PathBuf::from(cert) })
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err("https.cert and https.key go together: set both, or neither for Workroom's own authority".into())
        }
        (None, None) => {
            let dir = folder_for(settings.path.as_deref())
                .ok_or("there is no settings folder to keep the local authority in")?;
            let extra: Vec<String> = value("https.names")
                .map(|v| v.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect())
                .unwrap_or_default();
            local(&dir, &names(host, &extra), &today())?
        }
    };
    Ok(Some(Served {
        config: server_config(chain, key)?,
        source,
    }))
}

// ring's provider is marked old in rustls since 0.23.48 for want of post-quantum key exchange; the provider rustls
// prefers (aws-lc-rs) carries the OpenSSL licence, which `make licences` refuses. A page on a person's own network
// gives that up for now.
#[allow(deprecated)]
fn server_config(
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<Arc<rustls::ServerConfig>, String> {
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| e.to_string())?
    .with_no_client_auth()
    .with_single_cert(chain, key)
    .map_err(|e| format!("the certificate and its key do not go together: {e}"))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Today, as the certificates' dates are counted.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date()
}

/// A day as the certificates' dates are written.
macro_rules! at {
    ($d:expr) => {{
        let d: jiff::civil::Date = $d;
        rcgen::date_time_ymd(i32::from(d.year()), d.month() as u8, d.day() as u8)
    }};
}

/// The names a certificate for this machine covers: this machine's own (localhost and its loopback addresses), its
/// host name, with `.local` as other machines on the network find it, the address it listens on, every address of
/// its own on a network, and the names the person adds (`https.names`, such as a name their router gives it).
pub fn names(host: IpAddr, extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec!["localhost".into(), "127.0.0.1".into(), "::1".into()];
    if let Ok(name) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let name = name.trim().to_ascii_lowercase();
        if !name.is_empty() && name != "localhost" {
            out.push(format!("{name}.local"));
            out.push(name);
        }
    }
    if !host.is_unspecified() && !host.is_loopback() {
        out.push(host.to_string());
    }
    out.extend(own_addresses().into_iter().map(|a| a.to_string()));
    out.extend(extra.iter().cloned());
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(n.clone()));
    out
}

/// This machine's own addresses on its networks, as the kernel lists them: IPv4 from the routing table's local
/// entries, IPv6 from its interfaces, leaving out loopback and link-local addresses (a browser cannot name one of those
/// without its interface).
fn own_addresses() -> Vec<IpAddr> {
    let mut out = Vec::new();
    if let Ok(trie) = std::fs::read_to_string("/proc/net/fib_trie") {
        let lines: Vec<&str> = trie.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.trim() == "/32 host LOCAL" {
                if let Some(ip) = i.checked_sub(1).and_then(|j| {
                    lines[j]
                        .trim()
                        .trim_start_matches("|-- ")
                        .parse::<IpAddr>()
                        .ok()
                }) {
                    if !ip.is_loopback() && !out.contains(&ip) {
                        out.push(ip);
                    }
                }
            }
        }
    }
    if let Ok(table) = std::fs::read_to_string("/proc/net/if_inet6") {
        for line in table.lines() {
            let Some(hex) = line.split_whitespace().next().filter(|h| h.len() == 32) else {
                continue;
            };
            let Ok(n) = u128::from_str_radix(hex, 16) else {
                continue;
            };
            let ip = std::net::Ipv6Addr::from(n);
            let link_local = (ip.segments()[0] & 0xffc0) == 0xfe80;
            if !ip.is_loopback() && !link_local && !out.contains(&IpAddr::V6(ip)) {
                out.push(IpAddr::V6(ip));
            }
        }
    }
    out
}

/// The certificate chain and key for this machine, from the local authority in `dir`, made or signed again when
/// needed: an authority the first time; a certificate for this machine when there is none, when the names it covers
/// differ from `names`, or when it has fewer than [`RENEW_DAYS`] left.
fn local(
    dir: &Path,
    names: &[String],
    today: &jiff::civil::Date,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>, Source), String> {
    private_dir(dir)?;
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
    let save = |f: &str, text: &str, private: bool| {
        write_atomic(
            &dir.join(f),
            text.as_bytes(),
            if private {
                WriteOpts::PRIVATE
            } else {
                WriteOpts::PLAIN
            },
        )
        .map_err(|e| format!("cannot write {}: {e}", dir.join(f).display()))
    };
    // The authority: its key, its name and its certificate, made together once.
    let (ca_key, ca_name, ca_pem) = match (
        read("authority.key"),
        read("authority.name"),
        read("authority.crt"),
    ) {
        (Some(k), Some(n), Some(c)) => (
            KeyPair::from_pem(&k)
                .map_err(|e| format!("the local authority's key cannot be read: {e}"))?,
            n.trim().to_string(),
            c,
        ),
        _ => {
            let key = KeyPair::generate().map_err(|e| e.to_string())?;
            let host = names
                .iter()
                .find(|n| n.ends_with(".local"))
                .map_or("this machine".to_string(), |n| {
                    n.trim_end_matches(".local").to_string()
                });
            let id = crate::password::random_hex::<4>()?;
            let name = format!("Workroom local authority, {host} ({id})");
            let mut p = authority_params(&name);
            p.not_before = at!(*today - jiff::Span::new().days(1));
            p.not_after = at!(today.saturating_add(jiff::Span::new().years(AUTHORITY_YEARS)));
            let cert = p.self_signed(&key).map_err(|e| e.to_string())?;
            save("authority.key", &key.serialize_pem(), true)?;
            save("authority.name", &format!("{name}\n"), false)?;
            save("authority.crt", &cert.pem(), false)?;
            // A certificate signed by an authority made before this one would not be trusted where this one is.
            let _ = std::fs::remove_file(dir.join("server.crt"));
            (key, name, cert.pem())
        }
    };
    let authority = CertificateDer::from_pem_slice(ca_pem.as_bytes())
        .map_err(|e| format!("the local authority's certificate cannot be read: {e}"))?;
    let wanted_names = format!("{}\n", names.join(","));
    let until = read("server.until").and_then(|t| t.trim().parse::<jiff::civil::Date>().ok());
    let fresh = until.is_some_and(|u| *today + jiff::Span::new().days(RENEW_DAYS) < u);
    let (server_pem, server_key) =
        match (read("server.crt"), read("server.key"), read("server.names")) {
            (Some(c), Some(k), Some(n)) if fresh && n == wanted_names => (c, k),
            _ => {
                let key = KeyPair::generate().map_err(|e| e.to_string())?;
                let mut p = CertificateParams::new(names.to_vec()).map_err(|e| {
                    format!("a name in https.names cannot be in a certificate: {e}")
                })?;
                p.distinguished_name = DistinguishedName::new();
                p.distinguished_name.push(
                    DnType::CommonName,
                    names
                        .iter()
                        .find(|n| n.ends_with(".local"))
                        .cloned()
                        .unwrap_or_else(|| "localhost".into()),
                );
                p.is_ca = IsCa::ExplicitNoCa;
                p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
                p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
                p.use_authority_key_identifier_extension = true;
                let end = *today + jiff::Span::new().days(SERVER_DAYS);
                p.not_before = at!(*today - jiff::Span::new().days(1));
                p.not_after = at!(end);
                let issuer = Issuer::new(authority_params(&ca_name), &ca_key);
                let cert = p.signed_by(&key, &issuer).map_err(|e| e.to_string())?;
                save("server.key", &key.serialize_pem(), true)?;
                save("server.crt", &cert.pem(), false)?;
                save("server.names", &wanted_names, false)?;
                save("server.until", &format!("{end}\n"), false)?;
                (cert.pem(), key.serialize_pem())
            }
        };
    let server = CertificateDer::from_pem_slice(server_pem.as_bytes())
        .map_err(|e| format!("this machine's certificate cannot be read: {e}"))?;
    let key = PrivatePkcs8KeyDer::from_pem_slice(server_key.as_bytes())
        .map_err(|e| format!("this machine's key cannot be read: {e}"))?;
    let source = Source::Local {
        fingerprint: fingerprint(&authority),
        authority: authority.to_vec(),
        name: ca_name,
        names: names.to_vec(),
    };
    Ok((vec![server, authority], PrivateKeyDer::Pkcs8(key), source))
}

/// What the local authority's certificate says of itself: its name, that it may sign certificates and nothing below
/// it may, what its key is for. The same every time, so that a start after the first signs as the same authority.
fn authority_params(name: &str) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.distinguished_name = DistinguishedName::new();
    p.distinguished_name.push(DnType::CommonName, name);
    p.distinguished_name
        .push(DnType::OrganizationName, "Workroom");
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    p
}

/// A certificate's SHA-256, as devices show it: pairs of hex digits split by colons.
pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests;
