//! What the agent programs and model servers last said, kept a short while, so Accounts and Agents open at once.
//!
//! Each answer is kept under a key that names everything it depends on (the program, its file's size and time, the
//! account's folder, its sign-in file's time), so a new version or a new sign-in is a new key and is asked at once.
//! Within its age an answer is used as it is. Past its age it is still shown, and asked again in the background, so
//! the page never waits on a slow program twice (`agy usage --json` takes over a second). "Check again" on the page
//! asks everything again and waits for the answers. Nothing is kept on disk: a restart asks again.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

/// How long a version is used as it is: its key changes with the program's file anyway.
pub(super) const VERSION_AGE: Duration = Duration::from_secs(600);
/// How long a sign-in's state is used as it is: its key changes with the sign-in file's time anyway.
pub(super) const SIGN_IN_AGE: Duration = Duration::from_secs(30);
/// How long what an account says of its use, or whether its server answers, is used as it is.
pub(super) const USAGE_AGE: Duration = Duration::from_secs(60);
/// An answer not used for this long is let go.
const FORGET_AFTER: Duration = Duration::from_secs(3600);

struct Kept {
    at: Instant,
    used: Instant,
    value: Value,
    /// Being asked again in the background: a second ask does not start.
    asking: bool,
}

static KEPT: LazyLock<Mutex<HashMap<String, Kept>>> = LazyLock::new(Default::default);

fn kept() -> std::sync::MutexGuard<'static, HashMap<String, Kept>> {
    KEPT.lock().unwrap_or_else(|p| p.into_inner())
}

/// A file's size and time, for a key: empty when it is not there.
pub(super) fn stamp(path: Option<&Path>) -> String {
    let Some(m) = path.and_then(|p| std::fs::metadata(p).ok()) else {
        return String::new();
    };
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{}@{t}", m.len())
}

fn keep(key: &str, value: &Value) {
    let now = Instant::now();
    let mut k = kept();
    k.retain(|_, v| now.duration_since(v.used) < FORGET_AFTER);
    k.insert(
        key.to_string(),
        Kept {
            at: now,
            used: now,
            value: value.clone(),
            asking: false,
        },
    );
}

/// The answer under `key`: kept, when it is younger than `age` and `fresh` is not asked for; else asked now with
/// `ask`, and kept.
pub(super) fn now_or_kept(
    key: &str,
    age: Duration,
    fresh: bool,
    ask: impl FnOnce() -> Value,
) -> Value {
    if !fresh {
        let mut k = kept();
        if let Some(v) = k.get_mut(key).filter(|v| v.at.elapsed() < age) {
            v.used = Instant::now();
            return v.value.clone();
        }
    }
    let value = ask();
    keep(key, &value);
    value
}

/// The answer under `key`, as [`now_or_kept`], except that one older than `age` is used as it is while it is asked
/// again in the background. Only a key never asked before, or `fresh`, waits for the answer.
pub(super) fn kept_then_again(
    key: &str,
    age: Duration,
    fresh: bool,
    ask: impl FnOnce() -> Value + Send + 'static,
) -> Value {
    if !fresh {
        let mut k = kept();
        if let Some(v) = k.get_mut(key) {
            v.used = Instant::now();
            let value = v.value.clone();
            if v.at.elapsed() >= age && !v.asking {
                v.asking = true;
                let key = key.to_string();
                let started = std::thread::Builder::new()
                    .name("asked-again".into())
                    .spawn(move || {
                        let value = ask();
                        keep(&key, &value);
                    });
                if started.is_err() {
                    v.asking = false;
                }
            }
            return value;
        }
    }
    let value = ask();
    keep(key, &value);
    value
}

/// Lets every kept answer go: a program was signed in, updated or installed from the page.
pub(super) fn forget() {
    kept().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn an_answer_is_kept_for_its_age_and_fresh_asks_again() {
        let asked = Arc::new(AtomicUsize::new(0));
        let ask = || {
            let n = asked.fetch_add(1, Ordering::SeqCst) + 1;
            json!(n)
        };
        let key = "said-test-kept";
        assert_eq!(
            now_or_kept(key, Duration::from_secs(60), false, ask),
            json!(1)
        );
        assert_eq!(
            now_or_kept(key, Duration::from_secs(60), false, ask),
            json!(1)
        );
        assert_eq!(
            now_or_kept(key, Duration::from_secs(60), true, ask),
            json!(2)
        );
        // Past its age, it is asked again before the answer is given.
        assert_eq!(now_or_kept(key, Duration::ZERO, false, ask), json!(3));
    }

    #[test]
    fn an_old_answer_is_shown_while_it_is_asked_again_in_the_background() {
        let asked = Arc::new(AtomicUsize::new(0));
        let key = "said-test-again";
        let ask = |asked: &Arc<AtomicUsize>| {
            let asked = asked.clone();
            move || json!(asked.fetch_add(1, Ordering::SeqCst) + 1)
        };
        assert_eq!(
            kept_then_again(key, Duration::ZERO, false, ask(&asked)),
            json!(1)
        );
        // Old at once: the kept answer comes back without waiting, and a new one is asked for.
        assert_eq!(
            kept_then_again(key, Duration::ZERO, false, ask(&asked)),
            json!(1)
        );
        let until = Instant::now() + Duration::from_secs(5);
        while asked.load(Ordering::SeqCst) < 2 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            kept_then_again(key, Duration::from_secs(60), false, ask(&asked)),
            json!(2)
        );
        assert_eq!(
            kept_then_again(key, Duration::from_secs(60), true, ask(&asked)),
            json!(3)
        );
    }

    #[test]
    fn a_stamp_changes_with_the_file() {
        let dir = testdir::TestDir::new("workroom-said", "stamp");
        let f = dir.join("f");
        assert_eq!(stamp(Some(&f)), "");
        std::fs::write(&f, "a").unwrap();
        let one = stamp(Some(&f));
        std::fs::write(&f, "ab").unwrap();
        assert_ne!(stamp(Some(&f)), one);
    }
}
