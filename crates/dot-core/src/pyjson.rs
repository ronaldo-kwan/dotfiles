//! JSON written the way Python's `json.dump` writes it, so files the bash and Python scripts
//! wrote before (setup/apps/brave-settings.json, in the repo) don't change when the app
//! writes them: keys sorted (serde_json's maps are, here), every character outside ASCII as
//! `\uXXXX`, and Python's way of writing a float (`1e+16`, `1.5e-07`, `16.0`).

use serde_json::Value;

/// `json.dumps(v, indent=indent, sort_keys=True)`; no indent: compact, as with
/// `separators=(",", ":")`.
pub fn dumps(v: &Value, indent: Option<usize>) -> String {
    let mut out = String::new();
    write(&mut out, v, indent, 0);
    out
}

fn write(out: &mut String, v: &Value, indent: Option<usize>, level: usize) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                out.push_str(&n.to_string());
            } else {
                out.push_str(&float(n.as_f64().unwrap_or(f64::NAN)));
            }
        }
        Value::String(s) => string(out, s),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Object(o) if o.is_empty() => out.push_str("{}"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                separator(out, i, indent, level + 1);
                write(out, x, indent, level + 1);
            }
            close(out, ']', indent, level);
        }
        Value::Object(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                separator(out, i, indent, level + 1);
                string(out, k);
                out.push_str(if indent.is_some() { ": " } else { ":" });
                write(out, x, indent, level + 1);
            }
            close(out, '}', indent, level);
        }
    }
}

fn separator(out: &mut String, i: usize, indent: Option<usize>, level: usize) {
    if i > 0 {
        out.push(',');
    }
    if let Some(n) = indent {
        out.push('\n');
        out.push_str(&" ".repeat(n * level));
    }
}

fn close(out: &mut String, c: char, indent: Option<usize>, level: usize) {
    if let Some(n) = indent {
        out.push('\n');
        out.push_str(&" ".repeat(n * level));
    }
    out.push(c);
}

/// A string as Python's json writes it with ensure_ascii (its default).
fn string(out: &mut String, s: &str) {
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
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// A float as Python's repr writes it: the shortest digits that read back the same, in
/// positional form from 1e-4 up to 1e16, else as `<digits>e<sign><two or more digits>`.
fn float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    // Rust's {:e} gives the shortest digits too: "1.5e-7", "1e16", "-2.5e0".
    let sci = format!("{f:e}");
    let (mantissa, exp) = sci.split_once('e').expect("{:e} has an exponent");
    let exp: i32 = exp.parse().expect("an exponent");
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    if (-4..16).contains(&exp) {
        if exp >= 0 {
            let point = exp as usize + 1;
            let (int, frac) = if digits.len() > point {
                (digits[..point].to_owned(), digits[point..].to_owned())
            } else {
                (format!("{digits:0<point$}"), String::new())
            };
            let frac = if frac.is_empty() {
                "0".to_owned()
            } else {
                frac
            };
            format!("{sign}{int}.{frac}")
        } else {
            let zeros = "0".repeat((-exp - 1) as usize);
            format!("{sign}0.{zeros}{digits}")
        }
    } else {
        let rest = &digits[1..];
        let point = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let esign = if exp < 0 { '-' } else { '+' };
        format!("{sign}{}{point}e{esign}{:02}", &digits[..1], exp.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn floats_as_python_writes_them() {
        for (f, want) in [
            (1e16, "1e+16"),
            (1.5e-7, "1.5e-07"),
            (0.1, "0.1"),
            (123456789.25, "123456789.25"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (16.0, "16.0"),
            (-2.5, "-2.5"),
            (1e15, "1000000000000000.0"),
            (1.25e100, "1.25e+100"),
            (0.0, "0.0"),
        ] {
            assert_eq!(float(f), want, "{f}");
        }
    }

    #[test]
    fn indented_sorted_and_ascii_only() {
        let v = json!({"b": 1.0, "a": [1, {}], "é": "x\u{7f}é😀\"\n", "c": []});
        assert_eq!(
            dumps(&v, Some(1)),
            "{\n \"a\": [\n  1,\n  {}\n ],\n \"b\": 1.0,\n \"c\": [],\n \"\\u00e9\": \"x\\u007f\\u00e9\\ud83d\\ude00\\\"\\n\"\n}"
        );
        assert_eq!(dumps(&v, None).lines().count(), 1);
        assert!(dumps(&v, None).starts_with("{\"a\":[1,{}],\"b\":1.0,"));
    }
}
