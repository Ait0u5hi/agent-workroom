//! The part of YAML a file of Workroom's may be written in: maps, lists and plain values, in one document.
//!
//! A workflow file is read by people and written by hand, so what it says must be what it shows. Refused, each
//! with the line it is on:
//!
//! - an anchor (`&name`) and an alias (`*name`): a value that is written in one place and acts in another;
//! - a tag (`!!str`, `!mine`): a value whose kind is not what it looks like;
//! - a second document (`---` after the first);
//! - a key that is not plain text, and a key written twice in one map.
//!
//! A value that is not in quotes is read as YAML 1.2 reads it and no other way: `true` and `false` are yes and
//! no, digits are a number, `null`, `~` and nothing are no value, and everything else is text. So `on`, `yes` and
//! `no` are text here, as they look.
//!
//! The reading itself is the crate `yaml-rust2`, through its event parser, which says where each anchor, alias
//! and tag is; this file refuses them and builds the tree.

use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::{Marker, TScalarStyle};

/// The deepest a value may be nested.
const MAX_DEPTH: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Int(i64),
    /// A number that is not a whole one. Nothing in a file of Workroom's takes one but a place on a canvas.
    Float(f64),
    Str(String),
    Seq(Vec<Item>),
    Map(Vec<Entry>),
}

/// A value and the line it starts on.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub node: Node,
    pub line: usize,
}

/// One key of a map, with the line the key is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: String,
    pub line: usize,
    pub value: Item,
}

impl Node {
    /// What kind of value this is, in words for a person.
    pub fn kind(&self) -> &'static str {
        match self {
            Node::Null => "nothing",
            Node::Bool(_) => "true or false",
            Node::Int(_) | Node::Float(_) => "a number",
            Node::Str(_) => "text",
            Node::Seq(_) => "a list",
            Node::Map(_) => "a map",
        }
    }
}

enum Frame {
    Seq(Vec<Item>, usize),
    /// The entries so far, the key that waits for its value, and the line the map starts on.
    Map(Vec<Entry>, Option<(String, usize)>, usize),
}

#[derive(Default)]
struct Builder {
    stack: Vec<Frame>,
    root: Option<Item>,
    documents: usize,
    error: Option<String>,
}

impl Builder {
    fn fail(&mut self, line: usize, why: &str) {
        if self.error.is_none() {
            self.error = Some(format!("line {line}: {why}"));
        }
    }

    /// Is the next thing in the map on top a key?
    fn wants_key(&self) -> bool {
        matches!(self.stack.last(), Some(Frame::Map(_, None, _)))
    }

    fn put(&mut self, item: Item) {
        match self.stack.last_mut() {
            None => self.root = Some(item),
            Some(Frame::Seq(items, _)) => items.push(item),
            Some(Frame::Map(entries, key, _)) => {
                if let Some((key, line)) = key.take() {
                    entries.push(Entry {
                        key,
                        line,
                        value: item,
                    });
                }
            }
        }
    }

    fn open(&mut self, frame: Frame, line: usize) {
        if self.wants_key() {
            return self.fail(line, "a key is plain text, not a list or a map");
        }
        if self.stack.len() >= MAX_DEPTH {
            return self.fail(line, "nested too deep");
        }
        self.stack.push(frame);
    }
}

/// A value that is not in quotes, as YAML 1.2 reads it.
fn plain(text: &str) -> Node {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Node::Null,
        "true" | "True" | "TRUE" => return Node::Bool(true),
        "false" | "False" | "FALSE" => return Node::Bool(false),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return Node::Float(f64::INFINITY)
        }
        "-.inf" | "-.Inf" | "-.INF" => return Node::Float(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Node::Float(f64::NAN),
        _ => {}
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        // A whole number too long to hold is no number Workroom takes: it stays a number, and is refused as one.
        return text
            .parse::<i64>()
            .map_or(Node::Float(f64::INFINITY), Node::Int);
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8)] {
        if let Some(n) = text
            .strip_prefix(prefix)
            .and_then(|rest| i64::from_str_radix(rest, radix).ok())
        {
            return Node::Int(n);
        }
    }
    let numeric = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.bytes().any(|b| b.is_ascii_digit())
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    match text.parse::<f64>() {
        Ok(x) if numeric => Node::Float(x),
        _ => Node::Str(text.to_string()),
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, ev: Event, mark: Marker) {
        if self.error.is_some() {
            return;
        }
        let line = mark.line();
        const ANCHOR: &str =
            "an anchor (&name) is not read here: write the value out where it is used";
        const TAG: &str = "a tag (!name) is not read here: write the value plainly";
        match ev {
            Event::DocumentStart => {
                self.documents += 1;
                if self.documents > 1 {
                    self.fail(
                        line,
                        "a second document (---) is not read here: one file is one document",
                    );
                }
            }
            Event::Alias(_) => self.fail(
                line,
                "an alias (*name) is not read here: write the value out where it is used",
            ),
            Event::Scalar(_, _, anchor, _) if anchor != 0 => self.fail(line, ANCHOR),
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) if anchor != 0 => {
                self.fail(line, ANCHOR)
            }
            Event::Scalar(_, _, _, Some(_))
            | Event::SequenceStart(_, Some(_))
            | Event::MappingStart(_, Some(_)) => self.fail(line, TAG),
            Event::Scalar(text, style, _, None) => {
                if let Some(Frame::Map(entries, key @ None, _)) = self.stack.last_mut() {
                    if entries.iter().any(|e| e.key == text) {
                        return self.fail(line, &format!("the key {text:?} is there twice"));
                    }
                    *key = Some((text, line));
                    return;
                }
                let node = if style == TScalarStyle::Plain {
                    plain(&text)
                } else {
                    Node::Str(text)
                };
                self.put(Item { node, line });
            }
            Event::SequenceStart(_, None) => self.open(Frame::Seq(Vec::new(), line), line),
            Event::MappingStart(_, None) => self.open(Frame::Map(Vec::new(), None, line), line),
            Event::SequenceEnd | Event::MappingEnd => match self.stack.pop() {
                Some(Frame::Seq(items, line)) => self.put(Item {
                    node: Node::Seq(items),
                    line,
                }),
                Some(Frame::Map(entries, _, line)) => self.put(Item {
                    node: Node::Map(entries),
                    line,
                }),
                None => {}
            },
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => {}
        }
    }
}

/// Read one document. An empty file is `Null`.
pub fn load(text: &str) -> Result<Item, String> {
    let mut builder = Builder::default();
    let mut parser = Parser::new_from_str(text);
    let read = parser.load(&mut builder, true);
    if let Some(why) = builder.error {
        return Err(why);
    }
    read.map_err(|e| format!("line {}: not YAML: {}", e.marker().line(), e.info()))?;
    Ok(builder.root.unwrap_or(Item {
        node: Node::Null,
        line: 1,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(item: &Item) -> Vec<(&str, &Node)> {
        match &item.node {
            Node::Map(entries) => entries
                .iter()
                .map(|e| (e.key.as_str(), &e.value.node))
                .collect(),
            other => panic!("not a map: {other:?}"),
        }
    }

    #[test]
    fn maps_lists_and_plain_values_are_read_with_their_lines() {
        let doc =
            load("a: 1\nb: [x, \"2\"]\nc:\n  d: true\n  e: ~\n# a comment\nf: 1.5\n").unwrap();
        let top = map(&doc);
        assert_eq!(top[0], ("a", &Node::Int(1)));
        match top[1].1 {
            Node::Seq(items) => {
                assert_eq!(items[0].node, Node::Str("x".into()));
                // In quotes it is text, whatever it looks like.
                assert_eq!(items[1].node, Node::Str("2".into()));
            }
            other => panic!("{other:?}"),
        }
        match &doc.node {
            Node::Map(entries) => {
                assert_eq!(entries[2].line, 3);
                assert_eq!(
                    map(&entries[2].value),
                    [("d", &Node::Bool(true)), ("e", &Node::Null)]
                );
            }
            _ => unreachable!(),
        }
        assert_eq!(top[3], ("f", &Node::Float(1.5)));
        assert_eq!(load("").unwrap().node, Node::Null);
        // One document may say that it starts.
        assert_eq!(map(&load("---\na: b\n").unwrap()).len(), 1);
    }

    #[test]
    fn a_word_is_text_unless_yaml_1_2_says_otherwise() {
        // `on` is the key of a step's triggers: an older YAML reads it as "true".
        let doc =
            load("on: yes\noff: No\nt: True\nn: null\nv: 1.0.2\nd: 2026-01-02\nh: 0x10\nneg: -3\n")
                .unwrap();
        assert_eq!(
            map(&doc),
            [
                ("on", &Node::Str("yes".into())),
                ("off", &Node::Str("No".into())),
                ("t", &Node::Bool(true)),
                ("n", &Node::Null),
                ("v", &Node::Str("1.0.2".into())),
                ("d", &Node::Str("2026-01-02".into())),
                ("h", &Node::Int(16)),
                ("neg", &Node::Int(-3)),
            ]
        );
    }

    #[test]
    fn what_hides_a_value_is_refused_with_its_line() {
        for (text, why) in [
            ("a: &x 1\nb: 2\n", "line 1: an anchor"),
            ("a: 1\nb: &all\n  c: 1\n", "an anchor"),
            ("a: &x [1]\n", "an anchor"),
            ("a: 1\nb: *x\n", "unknown anchor"),
            ("base: &b {k: v}\nuse:\n  <<: *b\n", "an anchor"),
            ("a: !!str 1\n", "line 1: a tag"),
            ("a: !mine\n  b: 1\n", "a tag"),
            ("a: !!seq [1]\n", "a tag"),
            ("a: 1\n---\nb: 2\n", "line 2: a second document"),
            ("a: 1\nb: 2\na: 3\n", "line 3: the key \"a\" is there twice"),
            ("? [a, b]\n: 1\n", "a key is plain text"),
            ("a: [1, 2\n", "not YAML"),
            ("a: 'x\n", "not YAML"),
        ] {
            let said = load(text).unwrap_err();
            assert!(said.contains(why), "{text:?}: {said}");
        }
        let deep = format!("{}1{}", "[".repeat(40), "]".repeat(40));
        assert!(load(&deep).unwrap_err().contains("too deep"));
    }
}
