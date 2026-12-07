//! The record's JSON: a strict reader and the canonical writer.
//!
//! The canonical form is what Python writes with `json.dumps(v, sort_keys=True, separators=(",", ":"),
//! ensure_ascii=True)`: keys sorted (by code point, which for UTF-8 is byte order), no blanks, every character
//! outside space to `~` escaped (`\b \f \n \r \t \" \\` short, the rest `\u` with four lowercase hex digits, a
//! surrogate pair above U+FFFF), `<`, `>`, `&` and `/` left as they are, floats as Python's `repr`, integers as
//! their digits. No JSON crate is used, because the hash depends on every byte and none was found to write this form.
//!
//! The reader follows Python's `json.loads` where a record line can differ: the last of two equal keys wins, an
//! integer keeps all its digits (`-0` is 0), a number with a fraction or an exponent is a double. Where Python
//! accepts what JSON does not (`NaN`, `Infinity`, a number too large for a double, a lone surrogate), this reader
//! refuses: such a line cannot be written back as JSON, so it is not a record line.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// An object: keys in byte order, which is the canonical order.
pub type Map = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// An integer as its decimal digits, with `-` if negative; never `-0`, never a leading zero.
    Int(String),
    /// A finite double.
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Object(Map),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_object(&self) -> Option<&Map> {
        match self {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }
}

/// How deep objects and lists may nest. Python stops at its recursion limit (about 1,000); this stops sooner,
/// so a hostile line cannot overflow the stack.
const MAX_DEPTH: usize = 256;

/// Read one JSON text (blanks around it allowed, nothing else after it).
pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = Parser {
        b: text.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("extra data at byte {}", p.i));
    }
    Ok(v)
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.i))
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn lit(&mut self, word: &str, v: Value) -> Result<Value, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            self.err("not JSON")
        }
    }
    fn value(&mut self) -> Result<Value, String> {
        match self.peek() {
            None => self.err("unexpected end"),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b't') => self.lit("true", Value::Bool(true)),
            Some(b'f') => self.lit("false", Value::Bool(false)),
            Some(b'n') => self.lit("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => self.err("not JSON"),
        }
    }
    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("nested too deep");
        }
        self.i += 1;
        self.ws();
        Ok(())
    }
    fn object(&mut self) -> Result<Value, String> {
        self.enter()?;
        let mut m = Map::new();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Value::Object(m));
        }
        loop {
            if self.peek() != Some(b'"') {
                return self.err("expected a key");
            }
            let k = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return self.err("expected ':'");
            }
            self.i += 1;
            self.ws();
            let v = self.value()?;
            m.insert(k, v); // the last of two equal keys wins, as in Python's dict
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.ws();
                }
                Some(b'}') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Value::Object(m));
                }
                _ => return self.err("expected ',' or '}'"),
            }
        }
    }
    fn array(&mut self) -> Result<Value, String> {
        self.enter()?;
        let mut a = Vec::new();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Value::Array(a));
        }
        loop {
            a.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.ws();
                }
                Some(b']') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Value::Array(a));
                }
                _ => return self.err("expected ',' or ']'"),
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let s = self
            .b
            .get(self.i..self.i + 4)
            .ok_or_else(|| format!("short \\u escape at byte {}", self.i))?;
        let s = std::str::from_utf8(s).map_err(|_| format!("bad \\u escape at byte {}", self.i))?;
        if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return self.err("bad \\u escape");
        }
        self.i += 4;
        Ok(u32::from_str_radix(s, 16).expect("four hex digits"))
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        loop {
            let start = self.i;
            while self.i < self.b.len() && !matches!(self.b[self.i], b'"' | b'\\' | 0..=0x1f) {
                self.i += 1;
            }
            // The input is a &str and the run stops only at ASCII bytes, so the run is whole UTF-8.
            out.push_str(std::str::from_utf8(&self.b[start..self.i]).expect("utf-8 run"));
            match self.peek() {
                None => return self.err("unterminated string"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let c = self
                        .peek()
                        .ok_or_else(|| "unterminated escape".to_string())?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u = self.hex4()?;
                            let cp = if (0xD800..0xDC00).contains(&u) {
                                // A high surrogate must be followed by `\u` and a low one (Python joins the pair).
                                if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return self.err("lone surrogate");
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return self.err("lone surrogate");
                                }
                                0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00)
                            } else if (0xDC00..0xE000).contains(&u) {
                                return self.err("lone surrogate");
                            } else {
                                u
                            };
                            out.push(char::from_u32(cp).expect("a scalar value"));
                        }
                        _ => return self.err("bad escape"),
                    }
                }
                Some(_) => return self.err("control character in a string"),
            }
        }
    }
    fn number(&mut self) -> Result<Value, String> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return self.err("bad number"),
        }
        let mut float = false;
        if self.peek() == Some(b'.') {
            float = true;
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.err("bad number");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            float = true;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.err("bad number");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).expect("ascii");
        if float {
            // Rust's parse is correctly rounded, as Python's float() is.
            let x: f64 = text
                .parse()
                .map_err(|_| format!("bad number at byte {start}"))?;
            if !x.is_finite() {
                return Err(format!("number too large for a double at byte {start}"));
            }
            Ok(Value::Float(x))
        } else if text == "-0" {
            Ok(Value::Int("0".into()))
        } else {
            Ok(Value::Int(text.into()))
        }
    }
}

/// A double as Python's `repr` writes it: the shortest digits that read back to the same double; plain notation
/// with at least one digit after the point, unless the point would sit more than 16 places right of the first
/// digit or 4 or more places left of it, where it is `d.ddde+XX` (at least two exponent digits). None for NaN and
/// the infinities, which JSON cannot hold.
pub fn py_float(x: f64) -> Option<String> {
    if !x.is_finite() {
        return None;
    }
    if x == 0.0 {
        return Some(if x.is_sign_negative() { "-0.0" } else { "0.0" }.into());
    }
    // `{:e}` gives the shortest round-trip digit count. When two strings of that length both read back, Python
    // takes the one nearer the exact value, and on a tie the even one (1340984292395245.25 is written ...245.2);
    // Rust's shortest form can take the other. So the digits are formatted again, exactly rounded, at that count.
    let shortest = format!("{x:e}");
    let n = shortest
        .split('e')
        .next()
        .expect("mantissa")
        .chars()
        .filter(char::is_ascii_digit)
        .count();
    let e = format!("{x:.*e}", n - 1);
    let (mant, exp) = e.split_once('e').expect("exponent form");
    let exp: i32 = exp.parse().expect("exponent");
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let decpt = exp + 1; // the value is 0.<digits> times 10^decpt
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if decpt <= -4 || decpt > 16 {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(
            out,
            "e{}{:02}",
            if exp < 0 { '-' } else { '+' },
            exp.unsigned_abs()
        );
    } else if decpt <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-decpt) as usize));
        out.push_str(&digits);
    } else if decpt as usize >= digits.len() {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', decpt as usize - digits.len()));
        out.push_str(".0");
    } else {
        out.push_str(&digits[..decpt as usize]);
        out.push('.');
        out.push_str(&digits[decpt as usize..]);
    }
    Some(out)
}

/// A string in the canonical form (Python's `ensure_ascii`).
pub fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let cp = c as u32;
                if cp >= 0x10000 {
                    let v = cp - 0x10000;
                    let _ = write!(
                        out,
                        "\\u{:04x}\\u{:04x}",
                        0xD800 | (v >> 10),
                        0xDC00 | (v & 0x3FF)
                    );
                } else {
                    let _ = write!(out, "\\u{cp:04x}");
                }
            }
        }
    }
    out.push('"');
}

/// The canonical form of a value. Fails only on a non-finite double, which `parse` never gives.
pub fn canonical(v: &Value) -> Result<String, String> {
    let mut out = String::new();
    write_canonical(&mut out, v)?;
    Ok(out)
}

fn write_canonical(out: &mut String, v: &Value) -> Result<(), String> {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(d) => out.push_str(d),
        Value::Float(x) => {
            out.push_str(&py_float(*x).ok_or("a number JSON cannot hold (NaN or infinite)")?)
        }
        Value::Str(s) => write_str(out, s),
        Value::Array(a) => {
            out.push('[');
            for (n, x) in a.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                write_canonical(out, x)?;
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (n, (k, x)) in m.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                write_str(out, k);
                out.push(':');
                write_canonical(out, x)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canon(text: &str) -> String {
        canonical(&parse(text).unwrap()).unwrap()
    }

    #[test]
    fn non_ascii_is_escaped_as_python_does() {
        assert_eq!(canon("\"caf\u{e9} \u{2615}\""), "\"caf\\u00e9 \\u2615\"");
        // Above U+FFFF: a surrogate pair, lowercase hex.
        assert_eq!(canon("\"\u{1F600}\""), "\"\\ud83d\\ude00\"");
        assert_eq!(canon("\"\\uD83D\\uDE00\""), "\"\\ud83d\\ude00\"");
        // DEL and the C1 controls are outside space..~, so escaped.
        assert_eq!(canon("\"\u{7f}\u{85}\""), "\"\\u007f\\u0085\"");
    }

    #[test]
    fn html_characters_and_slash_are_not_escaped() {
        assert_eq!(canon("\"<>&/\\/\""), "\"<>&//\"");
    }

    #[test]
    fn controls_take_the_short_escapes_where_python_has_them() {
        assert_eq!(
            canon("\"\\b\\f\\n\\r\\t\\u0000\\u001f\\\"\\\\\""),
            "\"\\b\\f\\n\\r\\t\\u0000\\u001f\\\"\\\\\""
        );
    }

    #[test]
    // The extra digits are the point: the vectors hold a float that is written shorter than it is read.
    #[allow(clippy::excessive_precision)]
    fn floats_are_python_repr() {
        for (x, want) in [
            (1e-5, "1e-05"),
            (1e-4, "0.0001"),
            (0.000123, "0.000123"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (1e15, "1000000000000000.0"),
            (9999999999999998.0, "9999999999999998.0"),
            (1722600001.3000000004, "1722600001.3"),
            (1722600000.0, "1722600000.0"),
            (-0.0, "-0.0"),
            (0.0, "0.0"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (0.1, "0.1"),
            (1e100, "1e+100"),
            (123456789012345678.0, "1.2345678901234568e+17"),
            (1340984292395245.2, "1340984292395245.2"),
            (1340984292395245.3, "1340984292395245.2"),
        ] {
            assert_eq!(py_float(x).unwrap(), want, "for {x:e}");
        }
        assert_eq!(py_float(f64::NAN), None);
        assert_eq!(py_float(f64::INFINITY), None);
    }

    #[test]
    fn integers_keep_their_digits() {
        assert_eq!(canon("-0"), "0");
        assert_eq!(
            canon("123456789012345678901234567890"),
            "123456789012345678901234567890"
        );
        assert_eq!(canon("-18446744073709551617"), "-18446744073709551617");
        assert_eq!(canon("1E2"), "100.0");
        assert_eq!(canon("-0.0"), "-0.0");
    }

    #[test]
    fn keys_are_sorted_bytewise_and_the_last_duplicate_wins() {
        assert_eq!(
            canon(r#"{"b":1,"a":2,"é":3,"Z":4,"a":5}"#),
            r#"{"Z":4,"a":5,"b":1,"\u00e9":3}"#
        );
        assert_eq!(
            canon(r#" { "x" : [ 1 , { } , [ ] ] } "#),
            r#"{"x":[1,{},[]]}"#
        );
    }

    #[test]
    fn what_json_cannot_hold_is_refused() {
        for bad in [
            "NaN",
            "Infinity",
            "-Infinity",
            "1e400",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "\"\\ud800x\"",
            "01",
            "1.",
            ".5",
            "+1",
            "\"a\nb\"",
            "{\"a\":1,}",
            "[1,]",
            "{} x",
            "",
            "tru",
            "\"\\x\"",
            "{1:2}",
        ] {
            assert!(parse(bad).is_err(), "accepted {bad:?}");
        }
        assert!(parse(&"[".repeat(300)).is_err());
    }
}
