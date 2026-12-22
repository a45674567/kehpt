//! Existing receipt checksums and approval tokens use Python's sorted JSON
//! strings. Preserve that byte representation across language boundaries.
use crate::files;
use serde_json::Value;
use std::fmt::Write;

fn quoted(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for n in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{n:04x}").expect("String write");
                }
            }
        }
    }
    out.push('"');
}

pub fn number(value: &serde_json::Number) -> String {
    if value.is_f64() {
        let repr = format!("{:?}", value.as_f64().expect("JSON float"));
        if let Some((mantissa, power)) = repr.split_once('e')
            && let Ok(power) = power.parse::<i32>()
        {
            return format!("{mantissa}e{power:+03}");
        }
        return repr;
    }
    value.to_string()
}

pub(crate) fn encode(value: &Value, compact: bool, out: &mut String) {
    let sep = if compact { "," } else { ", " };
    match value {
        Value::String(s) => quoted(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, v) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                encode(v, compact, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort_unstable();
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                quoted(key, out);
                out.push_str(if compact { ":" } else { ": " });
                encode(&m[key], compact, out);
            }
            out.push('}');
        }
        Value::Number(n) => out.push_str(&number(n)),
        _ => out.push_str(&value.to_string()),
    }
}

pub fn digest(value: &Value, compact: bool) -> String {
    let mut data = String::new();
    encode(value, compact, &mut data);
    files::sha(data.as_bytes())
}
