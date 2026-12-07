//! The environment a child process starts with: an allowed list of variables, never a copy of the
//! program's own environment.
//!
//! What passes, in this order:
//!
//! 1. the fixed list ([`FIXED`]) and a name beginning `LC_` that does not look like a credential;
//! 2. names a caller keeps by name (`keep`), and names on a pass list (`passed`), each judged by
//!    [`pass_refusal`] first;
//! 3. then `removed` names are taken out, and every name declared as holding a credential, unless kept by name;
//! 4. then what Workroom sets itself (`harness`) is put in last, so nothing inherited can replace it.
//!
//! Declared, removed and owned names are compared in upper case, so a name that differs from a declared or owned one
//! only by case is treated as that name.
//!
//! What this is not: a fence. On the host a process of the same user can read another's starting environment
//! through `/proc`. This stops a credential riding along by default. Values are not inspected: a secret under a
//! plain name passes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Always passed when set. Short on purpose: no socket, agent, proxy or tool-specific name is here.
pub const FIXED: [&str; 10] = [
    "PATH", "HOME", "LANG", "LANGUAGE", "USER", "LOGNAME", "SHELL", "TERM", "TMPDIR", "TZ",
];
/// Passed when set, unless the name looks like a credential.
pub const FIXED_PREFIXES: [&str; 1] = ["LC_"];
/// A name with a part that ends in one of these looks like a credential ([`looks_like_credential`]).
pub const WORDS: [&str; 12] = [
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "KEY",
    "AUTH",
    "COOKIE",
    "CREDENTIAL",
    "PASS",
    "PASSPHRASE",
    "CRED",
    "JWT",
];
/// Names Workroom owns: it sets them itself. A pass list may not name one.
pub const OWNED_PREFIXES: [&str; 4] = ["WORKROOM_", "GIT_AUTHOR_", "GIT_COMMITTER_", "GIT_CONFIG_"];

/// Why a name may not be on a pass list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not a plain variable name (exact names only: no pattern, no value).
    Form,
    /// Declared as the variable that holds a credential.
    Declared,
    /// Workroom sets or removes it itself.
    Owned,
    /// It looks like a credential by its name.
    Credential,
}

impl Refusal {
    /// This refusal in one word.
    pub fn word(self) -> &'static str {
        match self {
            Refusal::Form => "form",
            Refusal::Declared => "declared",
            Refusal::Owned => "owned",
            Refusal::Credential => "credential",
        }
    }
}

/// A refused name with its reason, as a sentence for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub name: String,
    pub why: Refusal,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = &self.name;
        match self.why {
            Refusal::Form => write!(
                f,
                "the pass list entry {name:?} is not a plain variable name (exact names only: no pattern, no value)"
            ),
            Refusal::Declared => write!(
                f,
                "the pass list names {name}, which is declared as the variable that holds a credential"
            ),
            Refusal::Owned => write!(
                f,
                "the pass list names {name}, which Workroom sets or removes itself"
            ),
            Refusal::Credential => write!(
                f,
                "the pass list names {name}, which looks like a credential by its name; a fenced program or a command gets no credential through its environment"
            ),
        }
    }
}

/// True when, in upper case and split at underscores, a part (trailing digits and one final S dropped) ENDS with a
/// credential word. The word must end the part, so `GIT_AUTHOR_NAME` and `KEYBOARD_LAYOUT` are not hits. Known
/// misses: a word followed by more letters in the same part (`KEYFILE`), a credential word the list does not hold
/// (`SESSION`, `PAT`, `DSN`), a name that points at a file or an address which carries one (`KUBECONFIG`,
/// `DATABASE_URL`), and any secret under a plain name. Known wrong hits (`BYPASS`, `MONKEY`) cost a rename on a
/// pass list, nothing more.
pub fn looks_like_credential(name: &str) -> bool {
    let upper = name.to_uppercase();
    upper.split('_').any(|part| {
        let part = part.trim_end_matches(|c: char| c.is_ascii_digit());
        let ends_with_word =
            |form: &str| !form.is_empty() && WORDS.iter().any(|w| form.ends_with(w));
        ends_with_word(part) || part.strip_suffix('S').is_some_and(ends_with_word)
    })
}

/// A plain variable name: a letter or `_`, then letters, digits and `_` (ASCII only).
fn plain_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn upper_set<S: AsRef<str>>(names: &[S]) -> BTreeSet<String> {
    names.iter().map(|n| n.as_ref().to_uppercase()).collect()
}

/// Why `name` may not be on a pass list, or `None`. `declared` are the names declared as holding a credential,
/// `removed` the names a caller removes on purpose, `harness` the names Workroom sets itself, `owned_prefixes` the
/// prefixes Workroom owns (normally [`OWNED_PREFIXES`]).
pub fn pass_refusal<S: AsRef<str>>(
    name: &str,
    declared: &[S],
    removed: &[S],
    harness: &[S],
    owned_prefixes: &[&str],
) -> Option<Refusal> {
    if !plain_name(name) {
        return Some(Refusal::Form);
    }
    let upper = name.to_uppercase();
    if upper_set(declared).contains(&upper) {
        return Some(Refusal::Declared);
    }
    if owned_prefixes.iter().any(|p| upper.starts_with(p))
        || upper_set(removed).contains(&upper)
        || upper_set(harness).contains(&upper)
    {
        return Some(Refusal::Owned);
    }
    if looks_like_credential(name) {
        return Some(Refusal::Credential);
    }
    None
}

/// What goes into [`build`] besides the inherited environment.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Names a caller keeps by name in its own code (a model key an agent needs, for one).
    pub keep: Vec<String>,
    /// Names from a pass list. [`for_child`] judges them; [`build`] does not.
    pub passed: Vec<String>,
    /// Names taken out whatever lists them.
    pub removed: Vec<String>,
    /// Names declared as holding a credential: taken out unless kept by name.
    pub declared: Vec<String>,
    /// What Workroom sets itself: put in last.
    pub harness: BTreeMap<String, String>,
}

/// A NEW environment: the fixed list, `keep` and `passed` names that are set in `inherited`; then `removed` taken
/// out; then a declared credential name taken out unless it is kept by name; then `harness` put in last. Judging
/// `passed` is [`for_child`]'s job; the order here means a passed name cannot replace a harness value or bring back
/// a removed name even unjudged.
pub fn build(inherited: &BTreeMap<String, String>, plan: &Plan) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = inherited
        .iter()
        .filter(|(k, _)| {
            FIXED.contains(&k.as_str())
                || plan.keep.iter().any(|n| n == *k)
                || (FIXED_PREFIXES.iter().any(|p| k.starts_with(p)) && !looks_like_credential(k))
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for name in &plan.passed {
        if let Some(value) = inherited.get(name) {
            env.insert(name.clone(), value.clone());
        }
    }
    let kept = upper_set(&plan.keep);
    let mut gone = upper_set(&plan.removed);
    gone.extend(
        upper_set(&plan.declared)
            .into_iter()
            .filter(|n| !kept.contains(n)),
    );
    env.retain(|k, _| !gone.contains(&k.to_uppercase()));
    for (k, v) in &plan.harness {
        env.insert(k.clone(), v.clone());
    }
    env
}

/// THE call every child environment goes through: judge the pass list, then build. Every refused name is returned.
pub fn for_child(
    inherited: &BTreeMap<String, String>,
    plan: &Plan,
    owned_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, Vec<Refused>> {
    let harness: Vec<&str> = plan.harness.keys().map(String::as_str).collect();
    let declared: Vec<&str> = plan.declared.iter().map(String::as_str).collect();
    let removed: Vec<&str> = plan.removed.iter().map(String::as_str).collect();
    let refused: Vec<Refused> = plan
        .passed
        .iter()
        .filter_map(|name| {
            pass_refusal(name, &declared, &removed, &harness, owned_prefixes).map(|why| Refused {
                name: name.clone(),
                why,
            })
        })
        .collect();
    if refused.is_empty() {
        Ok(build(inherited, plan))
    } else {
        Err(refused)
    }
}

/// This process's own environment as text, leaving out any variable whose name or value is not valid UTF-8 (such
/// a name can be on no list here, so it is never passed).
pub fn inherited_from_process() -> BTreeMap<String, String> {
    std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn the_word_must_end_a_part() {
        assert!(looks_like_credential("OPENAI_API_KEY"));
        assert!(looks_like_credential("api_key"));
        assert!(looks_like_credential("TOKENS"));
        assert!(looks_like_credential("MY_KEY2"));
        assert!(!looks_like_credential("GIT_AUTHOR_NAME"));
        assert!(!looks_like_credential("KEYBOARD_LAYOUT"));
        assert!(!looks_like_credential("KEYFILE"));
        assert!(!looks_like_credential("S"));
        assert!(!looks_like_credential(""));
    }

    #[test]
    fn a_credential_does_not_ride_along_and_set_values_win() {
        let inherited = map(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/root"),
            ("API_KEY", "fake-key"),
            ("EDITOR", "vi"),
            ("LC_ALL", "C.UTF-8"),
            ("LC_TOKEN", "fake-lc"),
        ]);
        let plan = Plan {
            passed: vec!["EDITOR".into()],
            harness: map(&[("PATH", "/workroom/bin")]),
            ..Plan::default()
        };
        let env = for_child(&inherited, &plan, &OWNED_PREFIXES).expect("the pass list is fine");
        assert_eq!(
            env,
            map(&[
                ("PATH", "/workroom/bin"),
                ("HOME", "/root"),
                ("EDITOR", "vi"),
                ("LC_ALL", "C.UTF-8")
            ])
        );
    }

    #[test]
    fn a_pass_list_that_names_a_credential_or_an_owned_name_is_refused_whole() {
        let plan = Plan {
            passed: vec![
                "EDITOR".into(),
                "API_KEY".into(),
                "WORKROOM_HOME".into(),
                "A=B".into(),
            ],
            ..Plan::default()
        };
        let refused = for_child(&BTreeMap::new(), &plan, &OWNED_PREFIXES)
            .expect_err("three names are refused");
        let got: Vec<(&str, Refusal)> = refused.iter().map(|r| (r.name.as_str(), r.why)).collect();
        assert_eq!(
            got,
            vec![
                ("API_KEY", Refusal::Credential),
                ("WORKROOM_HOME", Refusal::Owned),
                ("A=B", Refusal::Form)
            ]
        );
        assert!(refused[0].to_string().contains("looks like a credential"));
    }
}
