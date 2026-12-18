use super::*;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::unix::fs::PermissionsExt;

fn temp(name: &str) -> testdir::TestDir {
    testdir::TestDir::new("wr-https", name)
}

fn settings_with(dir: &Path, text: &str) -> Settings {
    let file = dir.join("settings.toml");
    std::fs::write(&file, text).unwrap();
    Settings::load_from(Some(file)).unwrap()
}

fn day(text: &str) -> jiff::civil::Date {
    text.parse().unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Shake hands, in memory, between a client that trusts `authority` alone and asks for `name`, and `server`.
#[allow(deprecated)]
fn handshake(
    server: &Arc<rustls::ServerConfig>,
    authority: &[u8],
    name: &str,
) -> Result<(), rustls::Error> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(authority.to_vec())).unwrap();
    let client = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(name.to_string()).unwrap();
    let mut c = rustls::ClientConnection::new(Arc::new(client), name)?;
    let mut s = rustls::ServerConnection::new(server.clone())?;
    for _ in 0..10 {
        let mut wire = Vec::new();
        c.write_tls(&mut wire).unwrap();
        s.read_tls(&mut wire.as_slice()).unwrap();
        s.process_new_packets()?;
        let mut wire = Vec::new();
        s.write_tls(&mut wire).unwrap();
        c.read_tls(&mut wire.as_slice()).unwrap();
        c.process_new_packets()?;
        if !c.is_handshaking() && !s.is_handshaking() {
            return Ok(());
        }
    }
    panic!("the handshake did not end");
}

fn names_of(source: &Source) -> (&Vec<u8>, &String, &String) {
    match source {
        Source::Local {
            authority,
            name,
            fingerprint,
            ..
        } => (authority, name, fingerprint),
        Source::Own { .. } => panic!("expected the local authority"),
    }
}

#[test]
fn wanted_by_default_only_beyond_this_machine() {
    let dir = temp("wanted");
    let any = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let here = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let s = settings_with(&dir, "");
    assert!(wanted(&s, any).unwrap());
    assert!(!wanted(&s, here).unwrap());
    assert!(!wanted(&s, IpAddr::V6(Ipv6Addr::LOCALHOST)).unwrap());
    assert!(wanted(&settings_with(&dir, "[https]\nserve = \"on\"\n"), here).unwrap());
    assert!(!wanted(&settings_with(&dir, "[https]\nserve = \"off\"\n"), any).unwrap());
    assert!(wanted(&settings_with(&dir, "[https]\nserve = \"auto\"\n"), any).unwrap());
    assert!(
        load(&settings_with(&dir, "[https]\nserve = \"off\"\n"), any)
            .unwrap()
            .is_none()
    );
}

#[test]
fn names_cover_this_machine_and_what_the_person_adds() {
    let n = names(
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 3)),
        &["workroom.lan".into(), "localhost".into()],
    );
    for want in ["localhost", "127.0.0.1", "::1", "192.0.2.3", "workroom.lan"] {
        assert!(n.iter().any(|x| x == want), "{want} missing from {n:?}");
    }
    assert_eq!(
        n.iter().filter(|x| *x == "localhost").count(),
        1,
        "names are not repeated: {n:?}"
    );
    assert!(!names(IpAddr::V4(Ipv4Addr::UNSPECIFIED), &[])
        .iter()
        .any(|x| x == "0.0.0.0"));
}

#[test]
fn the_local_authority_is_made_once_kept_private_and_signs_for_the_names() {
    let dir = temp("authority");
    let folder = dir.join("https");
    let names = vec![
        "localhost".to_string(),
        "127.0.0.1".into(),
        "box.local".into(),
        "192.0.2.7".into(),
    ];
    let (chain, key, source) = local(&folder, &names, &day("2026-12-18")).unwrap();
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&folder.join("authority.key")), 0o600);
    assert_eq!(mode(&folder.join("server.key")), 0o600);
    let (authority, name, print) = names_of(&source);
    assert!(
        name.starts_with("Workroom local authority, box ("),
        "{name}"
    );
    assert_eq!(chain.len(), 2);
    assert_eq!(
        chain[1].as_ref(),
        authority.as_slice(),
        "the chain ends with the authority"
    );
    assert_eq!(*print, fingerprint(authority));
    assert_eq!(print.len(), 32 * 3 - 1);

    let config = server_config(chain.clone(), key).unwrap();
    for name in ["localhost", "box.local", "127.0.0.1", "192.0.2.7"] {
        handshake(&config, authority, name).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let err = handshake(&config, authority, "elsewhere.example").unwrap_err();
    assert!(err.to_string().contains("not valid for name"), "{err}");

    // A device that trusts some other authority does not trust this one.
    let other = temp("authority-other");
    let (other_chain, _, _) = local(&other.join("https"), &names, &day("2026-12-18")).unwrap();
    assert!(handshake(&config, other_chain[1].as_ref(), "localhost").is_err());

    // The next start, the same names, a day later: the same authority and the same certificate.
    let server_before = std::fs::read(folder.join("server.crt")).unwrap();
    let (chain2, _, source2) = local(&folder, &names, &day("2026-12-19")).unwrap();
    assert_eq!(names_of(&source2).0, authority);
    assert_eq!(names_of(&source2).1, name);
    assert_eq!(chain2[0], chain[0]);
    assert_eq!(
        std::fs::read(folder.join("server.crt")).unwrap(),
        server_before
    );
}

#[test]
fn a_new_name_or_an_ending_certificate_is_signed_again_by_the_same_authority() {
    let dir = temp("renew");
    let folder = dir.join("https");
    let names = vec!["localhost".to_string(), "box.local".into()];
    let (first, _, source) = local(&folder, &names, &day("2026-12-18")).unwrap();
    let authority = names_of(&source).0.clone();

    let more = vec![
        "localhost".to_string(),
        "box.local".into(),
        "workroom.lan".into(),
    ];
    let (chain, key, source) = local(&folder, &more, &day("2026-12-18")).unwrap();
    assert_ne!(chain[0], first[0], "a new name means a new certificate");
    assert_eq!(names_of(&source).0, &authority);
    handshake(
        &server_config(chain.clone(), key).unwrap(),
        &authority,
        "workroom.lan",
    )
    .unwrap();

    // 397 days good; within 30 days of the end it is signed again.
    let (same, _, _) = local(&folder, &more, &day("2027-12-18")).unwrap();
    assert_eq!(same[0], chain[0]);
    let (renewed, _, _) = local(&folder, &more, &day("2028-01-01")).unwrap();
    assert_ne!(renewed[0], chain[0]);
    assert_eq!(
        std::fs::read_to_string(folder.join("server.until"))
            .unwrap()
            .trim(),
        "2029-02-01"
    );
}

#[test]
fn an_authority_made_again_signs_this_machine_again() {
    let dir = temp("remade");
    let folder = dir.join("https");
    let names = vec!["localhost".to_string()];
    let (first, _, _) = local(&folder, &names, &day("2026-12-18")).unwrap();
    std::fs::remove_file(folder.join("authority.key")).unwrap();
    let (chain, key, source) = local(&folder, &names, &day("2026-12-18")).unwrap();
    assert_ne!(chain[1], first[1]);
    handshake(
        &server_config(chain, key).unwrap(),
        names_of(&source).0,
        "localhost",
    )
    .unwrap();
}

#[test]
fn the_persons_own_certificate_is_served_as_it_is() {
    let dir = temp("own");
    let (chain, _, source) = local(
        &dir.join("made"),
        &["own.example".to_string()],
        &day("2026-12-18"),
    )
    .unwrap();
    let cert = dir.join("made/server.crt");
    let key = dir.join("made/server.key");
    let s = settings_with(
        &dir,
        &format!(
            "[https]\nserve = \"on\"\ncert = \"{}\"\nkey = \"{}\"\n",
            cert.display(),
            key.display()
        ),
    );
    let served = load(&s, IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap().unwrap();
    assert!(matches!(&served.source, Source::Own { cert: c } if c == &cert));
    handshake(&served.config, names_of(&source).0, "own.example").unwrap();
    assert!(!dir.join("https").exists(), "no local authority is made");
    let _ = chain;

    let lone = settings_with(
        &dir,
        &format!("[https]\nserve = \"on\"\ncert = \"{}\"\n", cert.display()),
    );
    assert!(load(&lone, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .err()
        .unwrap()
        .contains("go together"));
    let missing = settings_with(
        &dir,
        "[https]\nserve = \"on\"\ncert = \"/nowhere/a.crt\"\nkey = \"/nowhere/a.key\"\n",
    );
    assert!(load(&missing, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .err()
        .unwrap()
        .contains("https.cert: cannot read"));
    // A key that is not the certificate's.
    let (_, _, _) = local(
        &dir.join("other"),
        &["own.example".to_string()],
        &day("2026-12-18"),
    )
    .unwrap();
    let wrong = settings_with(
        &dir,
        &format!(
            "[https]\nserve = \"on\"\ncert = \"{}\"\nkey = \"{}\"\n",
            cert.display(),
            dir.join("other/server.key").display()
        ),
    );
    assert!(load(&wrong, IpAddr::V4(Ipv4Addr::LOCALHOST))
        .err()
        .unwrap()
        .contains("do not go together"));
}

#[test]
fn the_local_authority_lives_beside_the_settings_file() {
    let dir = temp("beside");
    let s = settings_with(
        &dir,
        "[https]\nserve = \"on\"\nnames = \"workroom.lan, 192.0.2.9\"\n",
    );
    let served = load(&s, IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap().unwrap();
    assert!(dir.join("https/authority.crt").exists());
    match &served.source {
        Source::Local {
            names, authority, ..
        } => {
            assert!(
                names.contains(&"workroom.lan".to_string())
                    && names.contains(&"192.0.2.9".to_string()),
                "{names:?}"
            );
            handshake(&served.config, authority, "192.0.2.9").unwrap();
        }
        Source::Own { .. } => panic!("expected the local authority"),
    }
}
