//! Guards by shape: a request that names the sign-in file, and text that looks like a sign-in token. They catch plain
//! cases. A command can reach a file without naming it, and a token can be written in another form.

use crate::entry::LOGIN_LINK_NAME;

/// Does a tool request name the agent's sign-in file? Such a request is refused by rule, whoever asks. This is a
/// guard for the plain cases, not a boundary: a command can reach the file without naming it.
pub fn names_sign_in(input: &serde_json::Value) -> bool {
    let text = input.to_string();
    text.contains("workroom-login") || text.contains(LOGIN_LINK_NAME)
}

/// What stands in for a sign-in token wherever this program would have kept or shown one.
pub const TOKEN_REMOVED: &str = "[a sign-in token was here and was removed]";

/// Where token-shaped text starts and ends: `sk-ant-` and at least 20 more characters of the kind tokens are
/// made of. This program never reads the sign-in file, so this goes by the public shape of the vendor's tokens.
fn token_spans(text: &str) -> Vec<(usize, usize)> {
    const HEAD: &str = "sk-ant-";
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(HEAD) {
        let start = from + i;
        let mut end = start + HEAD.len();
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
        {
            end += 1;
        }
        if end - start >= HEAD.len() + 20 {
            out.push((start, end));
        }
        from = end;
    }
    out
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
}
