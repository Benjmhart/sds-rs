#![forbid(unsafe_code)]

mod common;

use common::{hex, run_c, run_rust};
use sds_rs::{SDS_MAX_PREALLOC, Sds, SdsType};
use std::time::{Duration, Instant};

const SEED: u64 = 0x5d50_2026_a700_0001;
const BATCH_SIZE: usize = 2_000;
const PER_INPUT_LIMIT: Duration = Duration::from_secs(1);

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        (self.next_u64() % limit as u64) as usize
    }

    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }

    fn next_i64(&mut self) -> i64 {
        self.next_u64() as i64
    }
}

#[derive(Default)]
struct SkipCounts {
    fmt_trailing_percent_case: usize,
    fmt_trailing_percent_step: usize,
    incr_zero_type5: usize,
    range_int_overflow: usize,
}

impl SkipCounts {
    fn skipped_cases(&self) -> usize {
        self.fmt_trailing_percent_case
    }

    fn skipped_steps(&self) -> usize {
        self.fmt_trailing_percent_step + self.incr_zero_type5 + self.range_int_overflow
    }

    fn report_and_assert(&self, total_cases: usize, executed: usize) {
        assert_eq!(
            executed + self.skipped_cases(),
            total_cases,
            "case accounting mismatch: executed={executed} + skipped_cases={} != total_cases={total_cases}",
            self.skipped_cases()
        );
        let reasons = [
            ("fmt_trailing_percent_case", self.fmt_trailing_percent_case),
            ("fmt_trailing_percent_step", self.fmt_trailing_percent_step),
            ("incr_zero_type5", self.incr_zero_type5),
            ("range_int_overflow", self.range_int_overflow),
        ];
        eprintln!(
            "audit_differential seed=0x{SEED:016x} cases_generated={total_cases} cases_executed={executed} cases_skipped={} steps_skipped={}",
            self.skipped_cases(),
            self.skipped_steps()
        );
        for (name, count) in reasons {
            let pct = (count as f64) * 100.0 / (total_cases.max(1) as f64);
            eprintln!("  skip[{name}] = {count} ({pct:.4}%)");
            assert!(
                count * 50 < total_cases,
                "skip reason {name} exceeded 2% ({count}/{total_cases}, {pct:.4}%)"
            );
        }
        assert!(
            executed >= 50_000,
            "expected >= 50,000 executed differential cases, got {executed}"
        );
    }
}

#[derive(Clone, Copy)]
struct Model {
    len: usize,
    alloc: usize,
    kind: SdsType,
    has_high_byte: bool,
}

impl Model {
    fn required_kind(size: usize) -> SdsType {
        if size < 32 {
            SdsType::Type5
        } else if size < 0xff {
            SdsType::Type8
        } else if size < 0xffff {
            SdsType::Type16
        } else if size < 0xffff_ffff {
            SdsType::Type32
        } else {
            SdsType::Type64
        }
    }

    fn new_len(bytes: &[u8]) -> Self {
        let len = bytes.len();
        let kind = if len == 0 {
            SdsType::Type8
        } else {
            Self::required_kind(len)
        };
        Self {
            len,
            alloc: len,
            kind,
            has_high_byte: bytes.iter().any(|b| *b >= 0x80),
        }
    }

    fn avail(self) -> usize {
        if self.kind == SdsType::Type5 {
            0
        } else {
            self.alloc - self.len
        }
    }

    fn effective_alloc(self) -> usize {
        if self.kind == SdsType::Type5 {
            self.len
        } else {
            self.alloc
        }
    }

    fn make_room_for(&mut self, addlen: usize) {
        if self.avail() >= addlen {
            return;
        }
        let mut newlen = self.len + addlen;
        if newlen < SDS_MAX_PREALLOC {
            newlen *= 2;
        } else {
            newlen += SDS_MAX_PREALLOC;
        }
        let mut kind = Self::required_kind(newlen);
        if kind == SdsType::Type5 {
            kind = SdsType::Type8;
        }
        self.alloc = newlen;
        self.kind = kind;
    }

    fn remove_free_space(&mut self) {
        self.alloc = self.len;
        self.kind = Self::required_kind(self.len);
    }

    fn apply_cat_len(&mut self, bytes: &[u8]) {
        self.make_room_for(bytes.len());
        self.len += bytes.len();
        if bytes.iter().any(|b| *b >= 0x80) {
            self.has_high_byte = true;
        }
    }

    fn apply_copy_len(&mut self, bytes: &[u8]) {
        if self.effective_alloc() < bytes.len() {
            self.make_room_for(bytes.len() - self.len);
        }
        self.len = bytes.len();
        self.has_high_byte = bytes.iter().any(|b| *b >= 0x80);
    }
}

fn c_prefix(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

fn rand_bytes(rng: &mut Rng, max_len: usize, allow_high: bool) -> Vec<u8> {
    let len = rng.below(max_len + 1);
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        let pick = rng.below(20);
        let b = if pick == 0 {
            0
        } else if pick <= 3 {
            b"abcXYZ019 \t\n\r\x0b\x0c\"'\\"[rng.below(18)]
        } else if allow_high && pick <= 6 {
            0x80 + rng.below(128) as u8
        } else {
            rng.below(if allow_high { 256 } else { 128 }) as u8
        };
        out.push(b);
    }
    out
}

fn rand_utf8_bytes(rng: &mut Rng, max_chars: usize) -> Vec<u8> {
    const ASCII_POOL: &[u8] = b"abcXYZ019 -_.,:;!?/\\()[]{}<>\"'\t\n\r\x0b\x0c\x07\x08\0";
    const UNICODE_POOL: &[&str] = &["\u{00e9}", "\u{00fc}", "\u{20ac}", "\u{1d11e}"];
    let count = rng.below(max_chars + 1);
    let mut out = Vec::new();
    for _ in 0..count {
        if rng.below(12) == 0 {
            let ch = UNICODE_POOL[rng.below(UNICODE_POOL.len())];
            out.extend_from_slice(ch.as_bytes());
        } else {
            out.push(ASCII_POOL[rng.below(ASCII_POOL.len())]);
        }
    }
    out
}

fn mutate_bytes(rng: &mut Rng, input: &mut Vec<u8>) {
    match rng.below(4) {
        0 => {
            if !input.is_empty() {
                let idx = rng.below(input.len());
                let bit = 1u8 << rng.below(8);
                input[idx] ^= bit;
            }
        }
        1 => {
            if !input.is_empty() {
                let new_len = rng.below(input.len());
                input.truncate(new_len);
            }
        }
        2 => {
            let pos = rng.below(input.len() + 1);
            input.insert(pos, 0);
        }
        _ => {
            if !input.is_empty() {
                let idx = rng.below(input.len());
                input[idx] = rng.below(256) as u8;
            }
        }
    }
}

fn gen_ops_case(rng: &mut Rng, skips: &mut SkipCounts) -> String {
    let start_kind = rng.below(4);
    let (mut cmd, mut model) = match start_kind {
        0 => {
            let init = rand_bytes(rng, 48, true);
            let model = Model::new_len(&init);
            (format!("ops new {}", hex(&init)), model)
        }
        1 => {
            let init = rand_utf8_bytes(rng, 40);
            let model = Model::new_len(c_prefix(&init));
            (format!("ops newc {}", hex(&init)), model)
        }
        2 => ("ops empty".to_owned(), Model::new_len(b"")),
        _ => {
            let val = match rng.below(8) {
                0 => 0,
                1 => 1,
                2 => -1,
                3 => i64::MAX,
                4 => i64::MIN,
                _ => rng.next_i64(),
            };
            let len = val.to_string().len();
            let model = Model::new_len(&vec![b'0'; len]);
            (format!("ops fromll {val}"), model)
        }
    };

    let steps = 1 + rng.below(10);
    for _ in 0..steps {
        match rng.below(18) {
            0 => {
                let arg = rand_bytes(rng, 24, true);
                cmd.push_str(&format!("|cat {}", hex(&arg)));
                model.apply_cat_len(&arg);
            }
            1 => {
                let arg = rand_utf8_bytes(rng, 20);
                cmd.push_str(&format!("|catc {}", hex(&arg)));
                model.apply_cat_len(c_prefix(&arg));
            }
            2 => {
                let arg = rand_bytes(rng, 24, true);
                cmd.push_str(&format!("|catsds {}", hex(&arg)));
                model.apply_cat_len(&arg);
            }
            3 => {
                let arg = rand_bytes(rng, 24, true);
                cmd.push_str(&format!("|copy {}", hex(&arg)));
                model.apply_copy_len(&arg);
            }
            4 => {
                let arg = rand_utf8_bytes(rng, 20);
                cmd.push_str(&format!("|copyc {}", hex(&arg)));
                model.apply_copy_len(c_prefix(&arg));
            }
            5 => {
                cmd.push_str("|dup");
                // Re-derive model from current logical length.
                let new_kind = if model.len == 0 {
                    SdsType::Type8
                } else {
                    Model::required_kind(model.len)
                };
                model.alloc = model.len;
                model.kind = new_kind;
            }
            6 => {
                let add = match rng.below(12) {
                    0 => 0,
                    1 => 1,
                    2 => 31,
                    3 => 32,
                    4 => 255,
                    _ => rng.below(120),
                };
                cmd.push_str(&format!("|make {add}"));
                model.make_room_for(add);
            }
            7 => {
                let target = rng.below(160);
                cmd.push_str(&format!("|grow {target}"));
                if target > model.len {
                    model.make_room_for(target - model.len);
                    model.len = target;
                }
            }
            8 => {
                let avail = model.avail();
                if model.kind == SdsType::Type5 {
                    let pick = rng.below(4);
                    if pick == 0 {
                        skips.incr_zero_type5 += 1;
                    } else if model.len > 0 {
                        let neg = 1 + rng.below(model.len);
                        cmd.push_str(&format!("|incr -{}", neg));
                        model.len -= neg;
                    }
                } else {
                    let choice = rng.below(3);
                    if choice == 0 {
                        cmd.push_str("|incr 0");
                    } else if choice == 1 && avail > 0 {
                        let inc = 1 + rng.below(avail.min(32));
                        cmd.push_str(&format!("|incr {inc}"));
                        model.len += inc;
                    } else if model.len > 0 {
                        let dec = 1 + rng.below(model.len);
                        cmd.push_str(&format!("|incr -{}", dec));
                        model.len -= dec;
                    }
                }
            }
            9 => {
                let cset = rand_bytes(rng, 10, false);
                cmd.push_str(&format!("|trim {}", hex(&cset)));
                // Exact post-trim length is unknown in the lightweight model,
                // so keep subsequent `incr` safe by doing a known-state op or
                // updating model lazily via Rust execution below.
                // Here we simply run the current prefix in Rust only when needed;
                // even simpler, break out of the loop after trim if further ops
                // would depend on exact len? No — track exact model via Sds!
                break;
            }
            10 => {
                let (start, end) = if rng.below(15) == 0 {
                    let s = match rng.below(4) {
                        0 => i32::MIN,
                        1 => -100,
                        2 => 0,
                        _ => i32::MAX,
                    };
                    let e = match rng.below(4) {
                        0 => i32::MIN,
                        1 => -1,
                        2 => 100,
                        _ => i32::MAX,
                    };
                    (s, e)
                } else {
                    (rng.below(160) as i32 - 80, rng.below(160) as i32 - 80)
                };
                if will_overflow_i32_range(model.len, start, end) {
                    skips.range_int_overflow += 1;
                    // Run Rust directly to ensure no panic.
                    let mut s = Sds::new_len(&vec![b'a'; model.len]);
                    s.range(start as i64, end as i64);
                } else {
                    cmd.push_str(&format!("|range {start} {end}"));
                    let mut tmp = Sds::new_len(&vec![b'a'; model.len]);
                    tmp.range(start as i64, end as i64);
                    model.len = tmp.len();
                }
            }
            11 => {
                cmd.push_str("|compact");
                model.remove_free_space();
            }
            12 => {
                cmd.push_str("|clear");
                model.len = 0;
                model.has_high_byte = false;
            }
            13 => {
                let avail = model.avail();
                if avail > 0 && rng.next_bool() {
                    let write_len = 1 + rng.below(avail.min(16));
                    let mut data = rand_bytes(rng, write_len, true);
                    // Ensure the spare write is NUL-terminated before update_len.
                    if data.len() < avail {
                        data.push(0);
                    } else if let Some(last) = data.last_mut() {
                        *last = 0;
                    }
                    let chunk = &data[..data.len().min(avail)];
                    cmd.push_str(&format!("|spare {}", hex(chunk)));
                    cmd.push_str("|update");
                    // Exact len after update depends on NUL position; stop chain cleanly.
                    break;
                } else {
                    cmd.push_str("|update");
                    break;
                }
            }
            14 => {
                if !model.has_high_byte {
                    cmd.push_str(if rng.next_bool() { "|lower" } else { "|upper" });
                } else {
                    let arg = rand_bytes(rng, 16, true);
                    cmd.push_str(&format!("|cat {}", hex(&arg)));
                    model.apply_cat_len(&arg);
                }
            }
            15 => {
                let setlen = rng.below(10);
                let from = rand_bytes(rng, setlen, true);
                let to_raw = rand_bytes(rng, from.len(), true);
                let mut to = to_raw;
                to.resize(from.len(), b'Z');
                cmd.push_str(&format!("|map {} {}", hex(&from), hex(&to)));
                if to.iter().any(|b| *b >= 0x80) {
                    model.has_high_byte = true;
                }
            }
            16 => {
                let arg = rand_bytes(rng, 20, true);
                cmd.push_str(&format!("|repr {}", hex(&arg)));
                let mut tmp = Sds::empty();
                tmp.cat_repr(&arg);
                model.apply_cat_len(tmp.as_bytes());
                break;
            }
            _ => {
                let fmt_op = gen_cat_fmt_op(rng, skips, false);
                if let Some(op) = fmt_op {
                    cmd.push('|');
                    cmd.push_str(&op);
                    break;
                }
            }
        }
    }
    cmd
}

fn will_overflow_i32_range(len: usize, mut start: i32, mut end: i32) -> bool {
    if len == 0 {
        return false;
    }
    let l = len as i64;
    if start < 0 {
        let s = l + start as i64;
        start = if s < 0 { 0 } else { s as i32 };
    }
    if end < 0 {
        let e = l + end as i64;
        end = if e < 0 { 0 } else { e as i32 };
    }
    if start > end {
        return false;
    }
    (end as i64 - start as i64).checked_add(1).is_none()
        || (end as i64 - start as i64 + 1) > i32::MAX as i64
}

fn gen_fmt_arg(rng: &mut Rng, tag: char) -> (String, String) {
    match tag {
        's' => {
            let b = rand_utf8_bytes(rng, 20);
            (format!("s {}", hex(&b)), String::from_utf8(b).unwrap())
        }
        'S' => {
            let b = rand_bytes(rng, 20, true);
            (format!("S {}", hex(&b)), String::new())
        }
        'i' | 'd' => {
            let v: i32 = match rng.below(6) {
                0 => 0,
                1 => -1,
                2 => i32::MIN,
                3 => i32::MAX,
                _ => rng.next_i64() as i32,
            };
            (format!("{tag} {v}"), String::new())
        }
        'I' => {
            let v: i64 = match rng.below(6) {
                0 => 0,
                1 => -1,
                2 => i64::MIN,
                3 => i64::MAX,
                _ => rng.next_i64(),
            };
            (format!("I {v}"), String::new())
        }
        'u' => {
            let v: u32 = match rng.below(5) {
                0 => 0,
                1 => 1,
                2 => u32::MAX,
                _ => rng.next_u64() as u32,
            };
            (format!("u {v}"), String::new())
        }
        'U' => {
            let v: u64 = match rng.below(5) {
                0 => 0,
                1 => 1,
                2 => u64::MAX,
                _ => rng.next_u64(),
            };
            (format!("U {v}"), String::new())
        }
        'c' => {
            let v: u8 = match rng.below(4) {
                0 => 0,
                1 => b'A',
                2 => 0xff,
                _ => rng.below(256) as u8,
            };
            (format!("c {v}"), String::new())
        }
        _ => unreachable!(),
    }
}

fn gen_cat_fmt_op(rng: &mut Rng, skips: &mut SkipCounts, is_top_level: bool) -> Option<String> {
    const TAGS: [char; 6] = ['s', 'S', 'i', 'I', 'u', 'U'];
    const FMT3_COMBOS: [[char; 3]; 12] = [
        ['s', 'I', 'S'],
        ['i', 'u', 'U'],
        ['S', 's', 'i'],
        ['I', 'U', 's'],
        ['s', 'I', 'I'],
        ['s', 'i', 'u'],
        ['S', 'S', 'S'],
        ['s', 's', 's'],
        ['i', 'i', 'i'],
        ['I', 'I', 'I'],
        ['u', 'u', 'u'],
        ['U', 'U', 'U'],
    ];
    let push_noise = |rng: &mut Rng, fmt: &mut Vec<u8>| match rng.below(6) {
        0 => fmt.extend_from_slice(b"%%"),
        1 => fmt.extend_from_slice(b"%q"),
        2 => fmt.extend_from_slice(b"lit"),
        3 => fmt.extend_from_slice(b"--"),
        4 => fmt.extend_from_slice(b"%z"),
        _ => {}
    };

    let arity = rng.below(4);
    let mut fmt = Vec::new();
    let op = match arity {
        0 => {
            push_noise(rng, &mut fmt);
            if rng.below(6) == 0 {
                fmt.push(0);
                fmt.extend_from_slice(b"%s");
            }
            if rng.below(50) == 0 {
                // Deliberate trailing '%' before NUL (skip oracle, still run Rust).
                fmt.push(b'%');
                let fmt_str = String::from_utf8(fmt).unwrap();
                let mut s = Sds::new("x");
                s.cat_fmt(&fmt_str, &[]);
                if is_top_level {
                    skips.fmt_trailing_percent_case += 1;
                } else {
                    skips.fmt_trailing_percent_step += 1;
                }
                return None;
            }
            format!("fmt0 {}", hex(&fmt))
        }
        1 => {
            let t1 = TAGS[rng.below(TAGS.len())];
            push_noise(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t1 as u8);
            push_noise(rng, &mut fmt);
            if rng.below(8) == 0 {
                fmt.push(0);
                fmt.extend_from_slice(b"ignored");
            }
            let (a1, _) = gen_fmt_arg(rng, t1);
            format!("fmt1 {} {a1}", hex(&fmt))
        }
        2 => {
            let t1 = TAGS[rng.below(TAGS.len())];
            let t2 = TAGS[rng.below(TAGS.len())];
            push_noise(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t1 as u8);
            push_noise(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t2 as u8);
            push_noise(rng, &mut fmt);
            let (a1, _) = gen_fmt_arg(rng, t1);
            let (a2, _) = gen_fmt_arg(rng, t2);
            format!("fmt2 {} {a1} {a2}", hex(&fmt))
        }
        _ => {
            let combo = FMT3_COMBOS[rng.below(FMT3_COMBOS.len())];
            push_noise(rng, &mut fmt);
            for t in combo {
                fmt.push(b'%');
                fmt.push(t as u8);
                push_noise(rng, &mut fmt);
            }
            let (a1, _) = gen_fmt_arg(rng, combo[0]);
            let (a2, _) = gen_fmt_arg(rng, combo[1]);
            let (a3, _) = gen_fmt_arg(rng, combo[2]);
            format!("fmt3 {} {a1} {a2} {a3}", hex(&fmt))
        }
    };
    Some(op)
}

fn gen_printf_case(rng: &mut Rng) -> String {
    const TAGS: [char; 5] = ['d', 'i', 'u', 's', 'c'];
    let init = rand_bytes(rng, 24, true);
    let prefix = if rng.below(4) == 0 {
        format!("ops new {}|make {}", hex(&init), rng.below(32))
    } else {
        format!("ops new {}", hex(&init))
    };
    let mut fmt = Vec::new();
    let push_lit = |rng: &mut Rng, fmt: &mut Vec<u8>| match rng.below(5) {
        0 => fmt.extend_from_slice(b"%%"),
        1 => fmt.extend_from_slice(b"hello "),
        2 => fmt.extend_from_slice(b":"),
        3 => fmt.extend_from_slice(b"\n"),
        _ => {}
    };
    let op = match rng.below(3) {
        0 => {
            push_lit(rng, &mut fmt);
            if rng.below(6) == 0 {
                fmt.push(0);
                fmt.extend_from_slice(b"tail");
            }
            format!("printf0 {}", hex(&fmt))
        }
        1 => {
            let t1 = TAGS[rng.below(TAGS.len())];
            push_lit(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t1 as u8);
            push_lit(rng, &mut fmt);
            let (a1, _) = gen_fmt_arg(rng, t1);
            format!("printf1 {} {a1}", hex(&fmt))
        }
        _ => {
            let t1 = TAGS[rng.below(TAGS.len())];
            let t2 = TAGS[rng.below(TAGS.len())];
            push_lit(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t1 as u8);
            push_lit(rng, &mut fmt);
            fmt.push(b'%');
            fmt.push(t2 as u8);
            push_lit(rng, &mut fmt);
            let (a1, _) = gen_fmt_arg(rng, t1);
            let (a2, _) = gen_fmt_arg(rng, t2);
            format!("printf2 {} {a1} {a2}", hex(&fmt))
        }
    };
    format!("{prefix}|{op}")
}

fn gen_split_len_case(rng: &mut Rng) -> String {
    let mut input = rand_bytes(rng, 48, true);
    let mut sep = match rng.below(8) {
        0 => Vec::new(),
        1 => vec![0],
        2 => vec![b','],
        3 => b"_-_".to_vec(),
        4 => vec![0xaa, 0xaa],
        _ => rand_bytes(rng, 6, true),
    };
    if rng.below(5) == 0 {
        mutate_bytes(rng, &mut input);
    }
    if rng.below(5) == 0 {
        mutate_bytes(rng, &mut sep);
    }
    format!("split {} {}", hex(&input), hex(&sep))
}

fn gen_structured_args(rng: &mut Rng) -> Vec<u8> {
    const PIECES: &[&[u8]] = &[
        b"plain",
        b"\"quoted text\"",
        b"'single quoted'",
        b"\"\\n\\r\\t\\b\\a\\\\\\\"\"",
        b"'esc\\'quote'",
        b"\"\\x00\\xff\\x41\\x0a\"",
        b"\"\\x4g\\x\"",
        b"\"\"",
        b"''",
        b"\"trailing\\",
        b"pre\"mid\"post",
        b"'a'b",
        b"\"unterminated",
        b"'unterminated",
        b"a\x0bb\x0cc",
        b"\"ok\"\x0bnext",
        b"\"ok\"\x0cnext",
        b"\x00after_nul",
    ];
    let n = rng.below(6);
    let mut out = Vec::new();
    for i in 0..n {
        if i > 0 {
            let ws = match rng.below(6) {
                0 => b' ',
                1 => b'\t',
                2 => b'\n',
                3 => b'\r',
                4 => 0x0b,
                _ => 0x0c,
            };
            out.push(ws);
        }
        out.extend_from_slice(PIECES[rng.below(PIECES.len())]);
    }
    out
}

fn gen_split_args_case(rng: &mut Rng) -> String {
    let mut input = match rng.below(3) {
        0 => gen_structured_args(rng),
        1 => {
            let mut s = gen_structured_args(rng);
            mutate_bytes(rng, &mut s);
            s
        }
        _ => rand_bytes(rng, 40, true),
    };
    if rng.below(8) == 0 {
        input.push(0);
        input.extend_from_slice(b"after");
    }
    format!("args {}", hex(&input))
}

fn gen_cat_repr_case(rng: &mut Rng) -> String {
    let payload = rand_bytes(rng, 48, true);
    if rng.next_bool() {
        format!("repr {}", hex(&payload))
    } else {
        let init = rand_bytes(rng, 20, true);
        if rng.next_bool() {
            format!("ops new {}|repr {}", hex(&init), hex(&payload))
        } else {
            format!(
                "ops new {}|make {}|repr {}",
                hex(&init),
                rng.below(24),
                hex(&payload)
            )
        }
    }
}

fn gen_compare_case(rng: &mut Rng) -> String {
    let a = rand_bytes(rng, 32, true);
    let b = if rng.below(4) == 0 {
        let mut b = a.clone();
        if rng.next_bool() {
            mutate_bytes(rng, &mut b);
        }
        b
    } else {
        rand_bytes(rng, 32, true)
    };
    format!("cmp {} {}", hex(&a), hex(&b))
}

fn gen_join_case(rng: &mut Rng, binary: bool) -> String {
    let count = rng.below(7);
    if binary {
        let sep = rand_bytes(rng, 6, true);
        let mut cmd = format!("joinsds {} {count}", hex(&sep));
        for _ in 0..count {
            let item = rand_bytes(rng, 12, true);
            cmd.push(' ');
            cmd.push_str(&hex(&item));
        }
        cmd
    } else {
        let sep = rand_utf8_bytes(rng, 6);
        let mut cmd = format!("join {} {count}", hex(&sep));
        for _ in 0..count {
            let item = rand_utf8_bytes(rng, 12);
            cmd.push(' ');
            cmd.push_str(&hex(&item));
        }
        cmd
    }
}

fn gen_fromll_case(rng: &mut Rng) -> String {
    let val: i64 = match rng.below(12) {
        0 => 0,
        1 => 1,
        2 => -1,
        3 => i64::MIN,
        4 => i64::MAX,
        5 => i32::MIN as i64,
        6 => i32::MAX as i64,
        7 => 10_i64.pow(rng.below(19) as u32),
        8 => -10_i64.pow(rng.below(18) as u32),
        _ => rng.next_i64(),
    };
    format!("ops fromll {val}")
}

fn run_batches(inputs: &[String], executed: &mut usize) {
    for (batch_idx, chunk) in inputs.chunks(BATCH_SIZE).enumerate() {
        let c_outputs = run_c(chunk);
        assert_eq!(c_outputs.len(), chunk.len());
        for (offset, (input, expected)) in chunk.iter().zip(c_outputs.iter()).enumerate() {
            let start = Instant::now();
            let actual = run_rust(input);
            let elapsed = start.elapsed();
            assert!(
                elapsed <= PER_INPUT_LIMIT,
                "seed=0x{SEED:016x} batch={batch_idx} idx={offset} input exceeded {PER_INPUT_LIMIT:?}: {elapsed:?}\ninput={input}"
            );
            assert_eq!(
                &actual, expected,
                "seed=0x{SEED:016x} batch={batch_idx} idx={offset}\ninput={input}\nC={expected}\nRust={actual}"
            );
            *executed += 1;
        }
    }
}

#[test]
fn audit_differential_60k() {
    let handle = std::thread::Builder::new()
        .name("audit_differential".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let start = Instant::now();
            let mut rng = Rng(SEED);
            let mut skips = SkipCounts::default();
            let mut inputs: Vec<String> = Vec::with_capacity(60_020);

            // Dedicated header/preallocation boundary cases.
            for len in [0usize, 1, 31, 32, 254, 255, 256, 65_534, 65_535] {
                inputs.push(format!("ops new {}", hex(&vec![b'x'; len])));
                inputs.push(format!("ops new {}|compact", hex(&vec![b'y'; len])));
            }
            for add in [
                SDS_MAX_PREALLOC - 2,
                SDS_MAX_PREALLOC - 1,
                SDS_MAX_PREALLOC,
                SDS_MAX_PREALLOC + 1,
            ] {
                inputs.push(format!("ops new 61|make {add}"));
            }

            // Dedicated all-bytes sweeps for cat_repr and split_args.
            let all_bytes: Vec<u8> = (0u8..=255).collect();
            inputs.push(format!("repr {}", hex(&all_bytes)));
            for b in 1u8..=255 {
                inputs.push(format!("args {}", hex(&[b'"', b'a', b'"', b])));
            }

            // 18,000 ops chains
            for _ in 0..18_000 {
                inputs.push(gen_ops_case(&mut rng, &mut skips));
            }
            // 8,000 split_len cases
            for _ in 0..8_000 {
                inputs.push(gen_split_len_case(&mut rng));
            }
            // 10,000 split_args cases
            for _ in 0..10_000 {
                inputs.push(gen_split_args_case(&mut rng));
            }
            // 6,000 cat_repr cases
            for _ in 0..6_000 {
                inputs.push(gen_cat_repr_case(&mut rng));
            }
            // 6,000 cat_fmt cases
            for _ in 0..6_000 {
                let init = rand_bytes(&mut rng, 24, true);
                let prefix = if rng.below(4) == 0 {
                    format!("ops new {}|make {}", hex(&init), rng.below(32))
                } else {
                    format!("ops new {}", hex(&init))
                };
                if let Some(op) = gen_cat_fmt_op(&mut rng, &mut skips, true) {
                    inputs.push(format!("{prefix}|{op}"));
                }
            }
            // 4,000 cat_printf cases
            for _ in 0..4_000 {
                inputs.push(gen_printf_case(&mut rng));
            }
            // 3,000 compare cases
            for _ in 0..3_000 {
                inputs.push(gen_compare_case(&mut rng));
            }
            // 3,000 join + join_sds cases
            for i in 0..3_000 {
                inputs.push(gen_join_case(&mut rng, i >= 1_500));
            }
            // 2,000 from_long_long cases
            for _ in 0..2_000 {
                inputs.push(gen_fromll_case(&mut rng));
            }

            let total_cases = inputs.len() + skips.skipped_cases();
            let mut executed = 0usize;
            run_batches(&inputs, &mut executed);
            skips.report_and_assert(total_cases, executed);
            eprintln!("audit_differential elapsed={:?}", start.elapsed());
        })
        .expect("spawn 8 MiB test thread");
    handle.join().expect("audit_differential panicked");
}
