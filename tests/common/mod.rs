#![forbid(unsafe_code)]

use sds_rs::{FormatArg, Sds};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".into();
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 15) as usize] as char);
    }
    output
}

fn unhex(text: &str) -> Vec<u8> {
    if text == "-" {
        return Vec::new();
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => panic!("invalid hex"),
            };
            (digit(pair[0]) << 4) | digit(pair[1])
        })
        .collect()
}

fn unhex_str(text: &str) -> String {
    String::from_utf8(unhex(text)).expect("UTF-8 test argument")
}

fn oracle() -> &'static PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert!(
            Command::new("make")
                .args(["-j", "2", "target/c-oracle"])
                .current_dir(&root)
                .status()
                .unwrap()
                .success()
        );
        root.join("target/c-oracle")
    })
}

pub fn run_c(inputs: &[String]) -> Vec<String> {
    let mut payload = inputs.join("\n");
    payload.push('\n');
    let mut child = Command::new(oracle())
        .arg("run")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(payload.as_bytes()));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(output.status.success(), "oracle failed: {output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<String> = stdout.lines().map(str::to_owned).collect();
    assert_eq!(lines.len(), inputs.len());
    lines
}

fn token<'a>(cursor: &mut &'a str) -> &'a str {
    let end = cursor.find([' ', '|']).unwrap_or(cursor.len());
    let (token, rest) = cursor.split_at(end);
    *cursor = if rest.is_empty() { rest } else { &rest[1..] };
    token
}

fn snapshot(value: &Sds) -> String {
    format!(
        "O {} {} {} {} {} {}",
        match value.kind() {
            sds_rs::SdsType::Type5 => 0,
            sds_rs::SdsType::Type8 => 1,
            sds_rs::SdsType::Type16 => 2,
            sds_rs::SdsType::Type32 => 3,
            sds_rs::SdsType::Type64 => 4,
        },
        value.len(),
        value.alloc(),
        value.avail(),
        value.alloc_size(),
        hex(value.as_c_bytes())
    )
}

enum OwnedArg {
    Str(String),
    Sds(Sds),
    Int(i64),
    Uint(u64),
    Char(u8),
}

impl OwnedArg {
    fn as_format_arg(&self) -> FormatArg<'_> {
        match self {
            Self::Str(value) => FormatArg::Str(value),
            Self::Sds(value) => FormatArg::Sds(value),
            Self::Int(value) => FormatArg::Int(*value),
            Self::Uint(value) => FormatArg::Uint(*value),
            Self::Char(value) => FormatArg::Char(*value),
        }
    }
}

fn parse_owned_arg(cursor: &mut &str) -> OwnedArg {
    let tag = token(cursor);
    let raw = token(cursor);
    match tag {
        "s" => OwnedArg::Str(unhex_str(raw)),
        "S" => OwnedArg::Sds(Sds::new_len(&unhex(raw))),
        "i" | "d" => OwnedArg::Int(raw.parse::<i32>().unwrap() as i64),
        "I" => OwnedArg::Int(raw.parse::<i64>().unwrap()),
        "u" => OwnedArg::Uint(raw.parse::<u32>().unwrap() as u64),
        "U" => OwnedArg::Uint(raw.parse::<u64>().unwrap()),
        "c" => OwnedArg::Char(raw.parse::<u8>().unwrap()),
        other => panic!("bad format arg tag: {other}"),
    }
}

fn operations(line: &str) -> String {
    let mut cursor = line;
    let mut value = match token(&mut cursor) {
        "new" => Sds::new_len(&unhex(token(&mut cursor))),
        "newc" => Sds::new(&unhex_str(token(&mut cursor))),
        "empty" => Sds::empty(),
        "fromll" => Sds::from_long_long(token(&mut cursor).parse().unwrap()),
        other => panic!("bad start command: {other}"),
    };
    while !cursor.is_empty() {
        match token(&mut cursor) {
            "cat" => value.cat_len(&unhex(token(&mut cursor))),
            "catc" => value.cat(&unhex_str(token(&mut cursor))),
            "catsds" => {
                let other = Sds::new_len(&unhex(token(&mut cursor)));
                value.cat_sds(&other);
            }
            "copy" => value.copy_len(&unhex(token(&mut cursor))),
            "copyc" => value.copy(&unhex_str(token(&mut cursor))),
            "dup" => value = value.dup(),
            "trim" => value.trim(&unhex(token(&mut cursor))),
            "make" => value.make_room_for(token(&mut cursor).parse().unwrap()),
            "grow" => value.grow_zero(token(&mut cursor).parse().unwrap()),
            "spare" => {
                let bytes = unhex(token(&mut cursor));
                value.spare_mut()[..bytes.len()].copy_from_slice(&bytes);
            }
            "incr" => {
                let increment: isize = token(&mut cursor).parse().unwrap();
                if increment > 0 {
                    value.spare_mut()[..increment as usize].fill(b'x');
                }
                value.incr_len(increment);
            }
            "range" => {
                let start = token(&mut cursor).parse().unwrap();
                let end = token(&mut cursor).parse().unwrap();
                value.range(start, end);
            }
            "compact" => value.remove_free_space(),
            "clear" => value.clear(),
            "update" => value.update_len(),
            "lower" => value.to_lowercase(),
            "upper" => value.to_uppercase(),
            "repr" => value.cat_repr(&unhex(token(&mut cursor))),
            "map" => {
                let from = unhex(token(&mut cursor));
                let to = unhex(token(&mut cursor));
                value.map_chars(&from, &to);
            }
            "fmt0" => {
                let fmt = unhex_str(token(&mut cursor));
                value.cat_fmt(&fmt, &[]);
            }
            "fmt1" => {
                let fmt = unhex_str(token(&mut cursor));
                let a1 = parse_owned_arg(&mut cursor);
                value.cat_fmt(&fmt, &[a1.as_format_arg()]);
            }
            "fmt2" => {
                let fmt = unhex_str(token(&mut cursor));
                let a1 = parse_owned_arg(&mut cursor);
                let a2 = parse_owned_arg(&mut cursor);
                value.cat_fmt(&fmt, &[a1.as_format_arg(), a2.as_format_arg()]);
            }
            "fmt3" => {
                let fmt = unhex_str(token(&mut cursor));
                let a1 = parse_owned_arg(&mut cursor);
                let a2 = parse_owned_arg(&mut cursor);
                let a3 = parse_owned_arg(&mut cursor);
                value.cat_fmt(
                    &fmt,
                    &[a1.as_format_arg(), a2.as_format_arg(), a3.as_format_arg()],
                );
            }
            "printf0" => {
                let fmt = unhex_str(token(&mut cursor));
                value.cat_printf(&fmt, &[]);
            }
            "printf1" => {
                let fmt = unhex_str(token(&mut cursor));
                let a1 = parse_owned_arg(&mut cursor);
                value.cat_printf(&fmt, &[a1.as_format_arg()]);
            }
            "printf2" => {
                let fmt = unhex_str(token(&mut cursor));
                let a1 = parse_owned_arg(&mut cursor);
                let a2 = parse_owned_arg(&mut cursor);
                value.cat_printf(&fmt, &[a1.as_format_arg(), a2.as_format_arg()]);
            }
            other => panic!("bad command: {other}"),
        }
    }
    snapshot(&value)
}

fn split(line: &str) -> String {
    let mut cursor = line;
    let input = token(&mut cursor);
    let separator = token(&mut cursor);
    match Sds::split_len(&unhex(input), &unhex(separator)) {
        Some(tokens) => {
            let mut output = format!("S {}", tokens.len());
            for token in tokens {
                output.push('|');
                output.push_str(&snapshot(&token));
            }
            output
        }
        None => "E split".into(),
    }
}

fn args(line: &str) -> String {
    match Sds::split_args(unhex(line)) {
        Some(tokens) => {
            let mut output = format!("S {}", tokens.len());
            for token in tokens {
                output.push('|');
                output.push_str(&snapshot(&token));
            }
            output
        }
        None => "E args".into(),
    }
}

fn repr(line: &str) -> String {
    let mut value = Sds::empty();
    value.cat_repr(&unhex(line));
    snapshot(&value)
}

fn compare_cmd(line: &str) -> String {
    let mut cursor = line;
    let a = Sds::new_len(&unhex(token(&mut cursor)));
    let b = Sds::new_len(&unhex(token(&mut cursor)));
    let sign = a.compare(&b).signum();
    assert_eq!(a.cmp(&b), sign.cmp(&0));
    assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
    format!("C {sign}")
}

fn join_cmd(line: &str) -> String {
    let mut cursor = line;
    let sep = unhex_str(token(&mut cursor));
    let count: usize = token(&mut cursor).parse().unwrap();
    let owned: Vec<String> = (0..count).map(|_| unhex_str(token(&mut cursor))).collect();
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    snapshot(&Sds::join(&refs, &sep))
}

fn joinsds_cmd(line: &str) -> String {
    let mut cursor = line;
    let sep = unhex(token(&mut cursor));
    let count: usize = token(&mut cursor).parse().unwrap();
    let items: Vec<Sds> = (0..count)
        .map(|_| Sds::new_len(&unhex(token(&mut cursor))))
        .collect();
    snapshot(&Sds::join_sds(&items, &sep))
}

fn format(operation: &str) -> String {
    let mut value = Sds::new("--");
    match operation {
        "fmt-signed" => value.cat_fmt(
            "Hello %s World %I,%I--",
            &[
                FormatArg::Str("Hi!"),
                FormatArg::Int(i64::MIN),
                FormatArg::Int(i64::MAX),
            ],
        ),
        "fmt-unsigned" => value.cat_fmt(
            "%u,%U--",
            &[FormatArg::Uint(u32::MAX as u64), FormatArg::Uint(u64::MAX)],
        ),
        "fmt-unknown" => value.cat_fmt("%q%i%%%d", &[FormatArg::Int(99), FormatArg::Int(100)]),
        "printf" => value.cat_printf("%d", &[FormatArg::Int(123)]),
        _ => unreachable!(),
    }
    snapshot(&value)
}

pub fn run_rust(input: &str) -> String {
    let (operation, rest) = input.split_once(' ').unwrap_or((input, ""));
    match operation {
        "ops" => operations(rest),
        "split" => split(rest),
        "args" => args(rest),
        "repr" => repr(rest),
        "cmp" => compare_cmd(rest),
        "join" => join_cmd(rest),
        "joinsds" => joinsds_cmd(rest),
        "fmt-signed" | "fmt-unsigned" | "fmt-unknown" | "printf" => format(operation),
        _ => panic!("bad operation: {operation}"),
    }
}

#[allow(dead_code)]
pub fn compare(inputs: &[String]) {
    let expected = run_c(inputs);
    let mut failures = Vec::new();
    for (input, expected) in inputs.iter().zip(expected) {
        let actual = run_rust(input);
        if actual != expected {
            failures.push(format!("input={input}\nC={expected}\nRust={actual}"));
            if failures.len() == 5 {
                break;
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n---\n"));
}
