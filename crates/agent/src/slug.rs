//! The ids things are named with in files and requests (accounts, tools, named agents, organizations, workflows and
//! their steps, hooks, budgets): one rule, with what each kind allows.

/// What one kind of id allows, besides lower-case letters, digits and dashes, never starting with a dash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlugRule {
    /// The most bytes it may have.
    pub max: usize,
    /// It starts with a lower-case letter, not a digit.
    pub letter_first: bool,
    /// It may end with a dash.
    pub trailing_dash: bool,
    /// It may hold `_`.
    pub underscore: bool,
}

/// Is `id` one of this kind? Never empty.
pub fn slug_ok(id: &str, rule: SlugRule) -> bool {
    let first_ok = match id.bytes().next() {
        None => false,
        Some(b) if rule.letter_first => b.is_ascii_lowercase(),
        Some(b) => b != b'-',
    };
    first_ok
        && id.len() <= rule.max
        && id.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b == b'-'
                || (rule.underscore && b == b'_')
        })
        && (rule.trailing_dash || !id.ends_with('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: SlugRule = SlugRule {
        max: 10,
        letter_first: false,
        trailing_dash: true,
        underscore: false,
    };

    #[test]
    fn each_rule_allows_what_it_says_and_nothing_more() {
        let strict = SlugRule {
            trailing_dash: false,
            ..PLAIN
        };
        let word = SlugRule {
            letter_first: true,
            ..PLAIN
        };
        let under = SlugRule {
            underscore: true,
            trailing_dash: false,
            ..PLAIN
        };
        // (id, plain, strict, word, under)
        let table: &[(&str, bool, bool, bool, bool)] = &[
            ("", false, false, false, false),
            ("a", true, true, true, true),
            ("7", true, true, false, true),
            ("7up", true, true, false, true),
            ("a-b", true, true, true, true),
            ("-a", false, false, false, false),
            ("a-", true, false, true, false),
            ("-", false, false, false, false),
            ("a_b", false, false, false, true),
            ("_a", false, false, false, true),
            ("A", false, false, false, false),
            ("a.b", false, false, false, false),
            ("a b", false, false, false, false),
            ("é", false, false, false, false),
            ("abcdefghij", true, true, true, true),
            ("abcdefghijk", false, false, false, false),
        ];
        for &(id, p, s, w, u) in table {
            assert_eq!(slug_ok(id, PLAIN), p, "plain {id:?}");
            assert_eq!(slug_ok(id, strict), s, "strict {id:?}");
            assert_eq!(slug_ok(id, word), w, "word {id:?}");
            assert_eq!(slug_ok(id, under), u, "underscore {id:?}");
        }
    }
}
