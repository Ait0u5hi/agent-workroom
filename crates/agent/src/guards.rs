//! Guards by shape: a request that names the sign-in file, and text that looks like a sign-in token. They catch plain
//! cases. A command can reach a file without naming it, and a token can be written in another form.

use crate::entry::LOGIN_LINK_NAME;

/// The names under which the known agent programs keep their sign-in (`kinds.rs`), as a request would name them.
const SIGN_IN_NAMES: [&str; 3] = [
    LOGIN_LINK_NAME,
    "antigravity-oauth-token",
    ".copilot/config.json",
];

/// Does a tool request name the agent's sign-in file? Such a request is refused by rule, whoever asks. This is a
/// guard for the plain cases, not a boundary: a command can reach the file without naming it.
pub fn names_sign_in(input: &serde_json::Value) -> bool {
    let text = input.to_string();
    text.contains("workroom-login") || SIGN_IN_NAMES.iter().any(|n| text.contains(n))
}

/// What stands in for a sign-in token wherever this program would have kept or shown one.
pub const TOKEN_REMOVED: &str = "[a sign-in token was here and was removed]";

/// The public beginnings of the sign-in tokens of the agent programs Workroom knows: Anthropic's, Google's OAuth
/// access tokens, and GitHub's OAuth, app and fine-grained personal tokens; and of the keys most often near them:
/// OpenAI's project keys, GitHub's server and refresh tokens, GitLab's, Slack's and Google's API keys.
const TOKEN_HEADS: [&str; 13] = [
    "sk-ant-",
    "ya29.",
    "gho_",
    "ghu_",
    "ghp_",
    "github_pat_",
    "ghs_",
    "ghr_",
    "sk-proj-",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AIza",
];

/// Where token-shaped text starts and ends: one of [`TOKEN_HEADS`] and at least 20 more characters of the kind
/// tokens are made of. This program never reads a sign-in file, so this goes by the public shape of the vendors'
/// tokens.
fn token_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for head in TOKEN_HEADS {
        let mut from = 0;
        while let Some(i) = text[from..].find(head) {
            let start = from + i;
            let mut end = start + head.len();
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_' | b'.'))
            {
                end += 1;
            }
            // A token does not end in a dot: that is the end of a sentence.
            while end > start + head.len() && bytes[end - 1] == b'.' {
                end -= 1;
            }
            if end - start >= head.len() + 20 {
                out.push((start, end));
            }
            from = end.max(start + head.len());
        }
    }
    // In text order, and one span where two overlap.
    out.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in out {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

pub fn has_token(text: &str) -> bool {
    !token_spans(text).is_empty()
}

/// The text with every token-shaped part replaced. Everything the agent sends passes through here before it is
/// stored or shown, so a token an agent printed never reaches the database, the page or the record.
pub fn redact(text: &str) -> std::borrow::Cow<'_, str> {
    let spans = token_spans(text);
    if spans.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end) in spans {
        out.push_str(&text[at..start]);
        out.push_str(TOKEN_REMOVED);
        at = end;
    }
    out.push_str(&text[at..]);
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_names_the_sign_in_file_is_seen_and_a_token_is_taken_out_of_text() {
        use serde_json::json;
        assert!(names_sign_in(
            &json!({"command": "cat /run/workroom-login/credentials.json"})
        ));
        assert!(names_sign_in(
            &json!({"file_path": "/x/login/s1/.credentials.json"})
        ));
        assert!(!names_sign_in(&json!({"command": "ls -la"})));
        let fake = format!("sk-ant-oat01-{}", "A1b2_C3d4-".repeat(4));
        let line = format!("{{\"text\":\"token {fake} end\"}}");
        assert!(has_token(&line));
        let clean = redact(&line);
        assert!(!clean.contains(&fake) && clean.contains(TOKEN_REMOVED));
        assert!(
            serde_json::from_str::<serde_json::Value>(&clean).is_ok(),
            "a line stays JSON"
        );
        assert!(
            !has_token("the prefix sk-ant- alone, or sk-ant-short, is not a token"),
            "short look-alikes are left"
        );
        assert_eq!(redact("nothing here"), "nothing here");
    }

    #[test]
    fn the_other_agents_sign_ins_are_seen_too() {
        use serde_json::json;
        assert!(names_sign_in(
            &json!({"path": "/w/home/.gemini/antigravity-cli/antigravity-oauth-token"})
        ));
        assert!(names_sign_in(
            &json!({"command": "cat ~/.copilot/config.json"})
        ));
        // Made up here, in the public shape of each vendor's tokens.
        for fake in [
            format!("ya29.{}", "a0Ad_x-Yz9".repeat(4)),
            format!("gho_{}", "AbCdEf1234".repeat(3)),
            format!("github_pat_{}", "11AAB_cd".repeat(5)),
            format!("ghs_{}", "AbCdEf1234".repeat(3)),
            format!("sk-proj-{}", "AbCdEf1234".repeat(3)),
            format!("glpat-{}", "AbCdEf1234".repeat(2)),
            format!("xoxb-{}", "1234-AbCd-".repeat(3)),
            format!("AIza{}", "SyAbCdEf12".repeat(3)),
        ] {
            let line = format!("token {fake}. Done");
            let clean = redact(&line);
            assert!(!clean.contains(&fake), "{clean}");
            assert_eq!(clean, format!("token {TOKEN_REMOVED}. Done"));
        }
        assert!(!has_token("ya29.short and gho_alone are not tokens"));
    }
}
