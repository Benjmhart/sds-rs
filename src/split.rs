use crate::Sds;

impl Sds {
    /// Binary-safe split with upstream's empty-input and trailing-token rules.
    pub fn split_len(input: &[u8], separator: &[u8]) -> Option<Vec<Sds>> {
        if separator.is_empty() {
            return None;
        }
        if input.is_empty() {
            return Some(Vec::new());
        }
        let mut result = Vec::new();
        let mut start = 0;
        let mut cursor = 0;
        while cursor + separator.len() <= input.len() {
            if &input[cursor..cursor + separator.len()] == separator {
                result.push(Sds::new_len(&input[start..cursor]));
                cursor += separator.len();
                start = cursor;
            } else {
                cursor += 1;
            }
        }
        result.push(Sds::new_len(&input[start..]));
        Some(result)
    }

    /// Split REPL-style arguments, including quotes, escapes, and hex bytes.
    /// Empty input succeeds with no arguments; malformed quotes return `None`.
    pub fn split_args(line: impl AsRef<[u8]>) -> Option<Vec<Sds>> {
        let input = line.as_ref();
        let end = input
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(input.len());
        let input = &input[..end];
        let mut cursor = 0;
        let mut result = Vec::new();
        while cursor < input.len() {
            while cursor < input.len() && is_space(input[cursor]) {
                cursor += 1;
            }
            if cursor >= input.len() {
                break;
            }
            let mut token = Sds::empty();
            let mut double_quote = false;
            let mut single_quote = false;
            let mut done = false;
            while !done {
                if cursor >= input.len() {
                    if double_quote || single_quote {
                        return None;
                    }
                    break;
                }
                let byte = input[cursor];
                if double_quote {
                    if byte == b'\\'
                        && input.get(cursor + 1) == Some(&b'x')
                        && input.get(cursor + 2).is_some_and(u8::is_ascii_hexdigit)
                        && input.get(cursor + 3).is_some_and(u8::is_ascii_hexdigit)
                    {
                        let value = (hex(input[cursor + 2]) << 4) | hex(input[cursor + 3]);
                        token.cat_len(&[value]);
                        cursor += 3;
                    } else if byte == b'\\' && cursor + 1 < input.len() {
                        cursor += 1;
                        let value = match input[cursor] {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            other => other,
                        };
                        token.cat_len(&[value]);
                    } else if byte == b'"' {
                        if input
                            .get(cursor + 1)
                            .is_some_and(|next| !is_space(*next))
                        {
                            return None;
                        }
                        done = true;
                    } else {
                        token.cat_len(&[byte]);
                    }
                } else if single_quote {
                    if byte == b'\\' && input.get(cursor + 1) == Some(&b'\'') {
                        cursor += 1;
                        token.cat_len(b"'");
                    } else if byte == b'\'' {
                        if input
                            .get(cursor + 1)
                            .is_some_and(|next| !is_space(*next))
                        {
                            return None;
                        }
                        done = true;
                    } else {
                        token.cat_len(&[byte]);
                    }
                } else {
                    match byte {
                        b' ' | b'\n' | b'\r' | b'\t' => done = true,
                        b'"' => double_quote = true,
                        b'\'' => single_quote = true,
                        _ => token.cat_len(&[byte]),
                    }
                }
                cursor += 1;
            }
            result.push(token);
        }
        Some(result)
    }
}

fn hex(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => 0,
    }
}

fn is_space(byte: u8) -> bool {
    // C's `isspace` in the C locale: space, tab, LF, vertical tab, form feed,
    // and CR. Rust's `is_ascii_whitespace` deliberately omits vertical tab,
    // so use the C set to match sdssplitargs.
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}
