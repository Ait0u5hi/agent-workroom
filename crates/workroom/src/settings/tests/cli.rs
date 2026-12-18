//! `workroom config account`: what it writes, says and refuses.

use super::*;

#[test]
fn account_set_writes_a_key_and_unset_takes_it_out() {
    let t = AccountCli::new();
    let mut s = t.settings();
    let code = account_field(&mut s, "local", &["set", "context_tokens", "131072"]).unwrap();
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(t.text().contains("context_tokens = 131072"), "{}", t.text());
    let again = t.settings().account_text("local").unwrap();
    assert_eq!(again.context_tokens, "131072");
    // The rest of the account is kept as it is.
    assert_eq!(again.model, "m");
    let code = account_field(&mut s, "local", &["unset", "context_tokens"]).unwrap();
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        t.settings().account_text("local").unwrap().context_tokens,
        ""
    );
    assert!(!t.text().contains("context_tokens"));
}

#[test]
fn account_list_and_get_say_what_the_file_has() {
    let t = AccountCli::new();
    let mut s = t.settings();
    assert_eq!(
        account_field(&mut s, "local", &["list"]).unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        account_field(&mut s, "local", &["get", "model"]).unwrap(),
        ExitCode::SUCCESS
    );
    // A key that is not set: nothing said, and it ends with 1, as `workroom config get` does.
    assert_eq!(
        account_field(&mut s, "local", &["get", "label"]).unwrap(),
        ExitCode::from(1)
    );
    // An account that is not in the file: no command works for it.
    for words in [
        vec!["list"],
        vec!["get", "model"],
        vec!["set", "label", "x"],
        vec!["unset", "label"],
    ] {
        assert_eq!(
            account_field(&mut s, "nope", &words).unwrap(),
            ExitCode::FAILURE,
            "{words:?}"
        );
    }
    // The key's own commands are left to `keys_cli`.
    assert!(account_field(&mut s, "local", &["key"]).is_none());
    assert!(account_field(&mut s, "local", &["key", "status"]).is_none());
}

#[test]
fn a_value_the_checks_refuse_leaves_the_file_as_it_was() {
    let t = AccountCli::new();
    let before = t.text();
    // A context size under the least, an address with a path in it, a sign-in beside a model server: each is
    // refused with the checks the file is read with, and the file is not written.
    for (key, value) in [
        ("context_tokens", "10"),
        ("base_url", "http://127.0.0.1:8010/v1"),
        ("login_dir", "/srv/logins/x"),
    ] {
        let mut s = t.settings();
        let code = account_field(&mut s, "local", &["set", key, value]).unwrap();
        assert_eq!(code, ExitCode::FAILURE, "{key} = {value}");
        assert_eq!(t.text(), before, "{key} = {value} was written anyway");
    }
}

#[test]
fn an_unknown_key_and_a_key_are_refused() {
    let t = AccountCli::new();
    let mut s = t.settings();
    let before = t.text();
    for words in [
        vec!["set", "colour", "red"],
        vec!["get", "colour"],
        vec!["unset", "colour"],
    ] {
        assert_eq!(
            account_field(&mut s, "local", &words).unwrap(),
            ExitCode::FAILURE,
            "{words:?}"
        );
    }
    // A key, under any name a person might try: refused, pointing at where a key is kept instead.
    for key in [
        "key", "api_key", "apikey", "token", "secret", "password", "API_KEY",
    ] {
        assert_eq!(
            account_field(&mut s, "local", &["set", key, "made-up"]).unwrap(),
            ExitCode::FAILURE,
            "{key}"
        );
        assert!(account_key_refused("local", key)
            .unwrap()
            .contains("workroom config account local key"));
    }
    assert_eq!(t.text(), before);
}
