#![forbid(unsafe_code)]

mod common;

use common::{hex, run_c, run_rust};
use sds_rs::{FormatArg, SDS_MAX_PREALLOC, Sds, SdsType};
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
    fmt_case_a: usize,
    fmt_step_a: usize,
    incr_step_a: usize,
    range_step_a: usize,
    case_step_a: usize,
}

#[derive(Default)]
struct CoverageCounts {
    lower_upper: usize,
    type5_pos_incr: usize,
}

impl SkipCounts {
    fn skipped_cases(&self) -> usize {
        self.fmt_case_a
    }

    fn skipped_steps(&self) -> usize {
        self.fmt_step_a + self.incr_step_a + self.range_step_a + self.case_step_a
    }

    fn report_and_assert(&self, total_cases: usize, executed: usize, coverage: &CoverageCounts) {
        assert_eq!(
            executed + self.skipped_cases(),
            total_cases,
            "case accounting mismatch: executed={executed} + skipped_cases={} != total_cases={total_cases}",
            self.skipped_cases()
        );
        let reasons = [
            ("fmt_case_a", self.fmt_case_a, 50usize, "2%"),
            ("fmt_step_a", self.fmt_step_a, 50usize, "2%"),
            ("incr_step_a", self.incr_step_a, 50usize, "2%"),
            ("range_step_a", self.range_step_a, 50usize, "2%"),
            ("case_step_a", self.case_step_a, 10usize, "10%"),
        ];
        eprintln!(
            "audit_differential seed=0x{SEED:016x} cases_generated={total_cases} cases_executed={executed} cases_skipped={} steps_skipped={}",
            self.skipped_cases(),
            self.skipped_steps()
        );
        for (name, count, inv_limit, label) in reasons {
            let pct = (count as f64) * 100.0 / (total_cases.max(1) as f64);
            eprintln!("  skip[{name}] = {count} ({pct:.4}%)");
            assert!(
                count * inv_limit < total_cases,
                "skip reason {name} exceeded {label} ({count}/{total_cases}, {pct:.4}%)"
            );
        }
        eprintln!("  coverage[lower_upper] = {}", coverage.lower_upper);
        eprintln!("  coverage[type5_pos_incr] = {}", coverage.type5_pos_incr);
        assert!(
            coverage.lower_upper >= 500,
            "expected >= 500 lower/upper steps, got {}",
            coverage.lower_upper
        );
        assert!(
            coverage.type5_pos_incr > 0,
            "expected > 0 positive incr steps on Type5, got {}",
            coverage.type5_pos_incr
        );
        assert!(
            executed >= 50_000,
            "expected >= 50,000 executed differential cases, got {executed}"
        );
    }
}

fn c_prefix(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

fn fmt_is_case_a(fmt: &[u8]) -> bool {
    let bytes = c_prefix(fmt);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 1 >= bytes.len() {
                return true;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    false
}

fn rand_bytes(rng: &mut Rng, max_len: usize) -> Vec<u8> {
    let len = rng.below(max_len + 1);
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        let pick = rng.below(20);
        let b = if pick == 0 {
            0
        } else if pick <= 3 {
            b"abcXYZ019 \t\n\r\x0b\x0c\"'\\"[rng.below(18)]
        } else if pick <= 6 {
            0x80 + rng.below(128) as u8
        } else {
            rng.below(256) as u8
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

fn gen_ops_case(rng: &mut Rng, skips: &mut SkipCounts, coverage: &mut CoverageCounts) -> String {
    let start_kind = rng.below(4);
    let (mut cmd, mut state) = match start_kind {
        0 => {
            let init = rand_bytes(rng, 48);
            let state = Sds::new_len(&init);
            (format!("ops new {}", hex(&init)), state)
        }
        1 => {
            let init = rand_utf8_bytes(rng, 40);
            let state = Sds::new(std::str::from_utf8(&init).unwrap());
            (format!("ops newc {}", hex(&init)), state)
        }
        2 => ("ops empty".to_owned(), Sds::empty()),
        _ => {
            let val = match rng.below(8) {
                0 => 0,
                1 => 1,
                2 => -1,
                3 => i64::MAX,
                4 => i64::MIN,
                _ => rng.next_i64(),
            };
            let state = Sds::from_long_long(val);
            (format!("ops fromll {val}"), state)
        }
    };

    let steps = 1 + rng.below(10);
    for _ in 0..steps {
        match rng.below(18) {
            0 => {
                let arg = rand_bytes(rng, 24);
                cmd.push_str(&format!("|cat {}", hex(&arg)));
                state.cat_len(&arg);
            }
            1 => {
                let arg = rand_utf8_bytes(rng, 20);
                cmd.push_str(&format!("|catc {}", hex(&arg)));
                state.cat(std::str::from_utf8(&arg).unwrap());
            }
            2 => {
                let arg = rand_bytes(rng, 24);
                cmd.push_str(&format!("|catsds {}", hex(&arg)));
                state.cat_sds(&Sds::new_len(&arg));
            }
            3 => {
                let arg = rand_bytes(rng, 24);
                cmd.push_str(&format!("|copy {}", hex(&arg)));
                state.copy_len(&arg);
            }
            4 => {
                let arg = rand_utf8_bytes(rng, 20);
                cmd.push_str(&format!("|copyc {}", hex(&arg)));
                state.copy(std::str::from_utf8(&arg).unwrap());
            }
            5 => {
                cmd.push_str("|dup");
                state = state.dup();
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
                state.make_room_for(add);
            }
            7 => {
                let target = rng.below(160);
                cmd.push_str(&format!("|grow {target}"));
                state.grow_zero(target);
            }
            8 => {
                let avail = state.avail();
                if state.kind() == SdsType::Type5 {
                    let raw_spare = state.spare_mut().len();
                    let pick = rng.below(5);
                    if pick == 0 {
                        skips.incr_step_a += 1;
                        state.dup().incr_len(0);
                    } else if (pick == 1 || pick == 2) && raw_spare > 0 {
                        let inc = 1 + rng.below(raw_spare);
                        cmd.push_str(&format!("|incr {inc}"));
                        state.spare_mut()[..inc].fill(b'x');
                        state.incr_len(inc as isize);
                        coverage.type5_pos_incr += 1;
                    } else if !state.is_empty() {
                        let dec = 1 + rng.below(state.len());
                        cmd.push_str(&format!("|incr -{dec}"));
                        state.incr_len(-(dec as isize));
                    }
                } else {
                    let choice = rng.below(3);
                    if choice == 0 {
                        cmd.push_str("|incr 0");
                        state.incr_len(0);
                    } else if choice == 1 && avail > 0 {
                        let inc = 1 + rng.below(avail.min(32));
                        cmd.push_str(&format!("|incr {inc}"));
                        state.spare_mut()[..inc].fill(b'x');
                        state.incr_len(inc as isize);
                    } else if !state.is_empty() {
                        let dec = 1 + rng.below(state.len());
                        cmd.push_str(&format!("|incr -{dec}"));
                        state.incr_len(-(dec as isize));
                    }
                }
            }
            9 => {
                let cset = rand_bytes(rng, 10);
                cmd.push_str(&format!("|trim {}", hex(&cset)));
                state.trim(&cset);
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
                if range_is_case_a(state.len(), start, end) {
                    skips.range_step_a += 1;
                    // Exercise Rust directly on excluded step.
                    state.dup().range(start as i64, end as i64);
                } else {
                    cmd.push_str(&format!("|range {start} {end}"));
                    state.range(start as i64, end as i64);
                }
            }
            11 => {
                cmd.push_str("|compact");
                state.remove_free_space();
            }
            12 => {
                cmd.push_str("|clear");
                state.clear();
            }
            13 => {
                let avail = state.avail();
                if avail > 0 && rng.next_bool() {
                    let write_len = 1 + rng.below(avail.min(16));
                    let mut data = rand_bytes(rng, write_len);
                    // Ensure the spare write is NUL-terminated before update_len.
                    if data.len() < avail {
                        data.push(0);
                    } else if let Some(last) = data.last_mut() {
                        *last = 0;
                    }
                    let chunk = &data[..data.len().min(avail)];
                    cmd.push_str(&format!("|spare {}", hex(chunk)));
                    state.spare_mut()[..chunk.len()].copy_from_slice(chunk);
                    cmd.push_str("|update");
                    state.update_len();
                } else {
                    cmd.push_str("|update");
                    state.update_len();
                }
            }
            14 => {
                if !state.as_bytes().iter().any(|&b| b >= 0x80) {
                    if rng.next_bool() {
                        cmd.push_str("|lower");
                        state.to_lowercase();
                    } else {
                        cmd.push_str("|upper");
                        state.to_uppercase();
                    }
                    coverage.lower_upper += 1;
                } else {
                    skips.case_step_a += 1;
                    let mut tmp = state.dup();
                    if rng.next_bool() {
                        tmp.to_lowercase();
                    } else {
                        tmp.to_uppercase();
                    }
                    let arg = rand_bytes(rng, 16);
                    cmd.push_str(&format!("|cat {}", hex(&arg)));
                    state.cat_len(&arg);
                }
            }
            15 => {
                let setlen = rng.below(10);
                let from = rand_bytes(rng, setlen);
                let mut to = rand_bytes(rng, from.len());
                to.resize(from.len(), b'Z');
                cmd.push_str(&format!("|map {} {}", hex(&from), hex(&to)));
                state.map_chars(&from, &to);
            }
            16 => {
                let arg = rand_bytes(rng, 20);
                cmd.push_str(&format!("|repr {}", hex(&arg)));
                state.cat_repr(&arg);
            }
            _ => {
                if let Some(op) = gen_cat_fmt_op(rng, skips, false, Some(&mut state)) {
                    cmd.push('|');
                    cmd.push_str(&op);
                }
            }
        }
    }
    cmd
}

fn range_is_case_a(len: usize, mut start: i32, mut end: i32) -> bool {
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

enum FmtVal {
    Str(String),
    Sds(Sds),
    Int(i64),
    Uint(u64),
    Char(u8),
}

impl FmtVal {
    fn as_format_arg(&self) -> FormatArg<'_> {
        match self {
            Self::Str(v) => FormatArg::Str(v),
            Self::Sds(v) => FormatArg::Sds(v),
            Self::Int(v) => FormatArg::Int(*v),
            Self::Uint(v) => FormatArg::Uint(*v),
            Self::Char(v) => FormatArg::Char(*v),
        }
    }
}

fn gen_fmt_arg(rng: &mut Rng, tag: char) -> (String, FmtVal) {
    match tag {
        's' => {
            let b = rand_utf8_bytes(rng, 20);
            (
                format!("s {}", hex(&b)),
                FmtVal::Str(String::from_utf8(b).unwrap()),
            )
        }
        'S' => {
            let b = rand_bytes(rng, 20);
            (format!("S {}", hex(&b)), FmtVal::Sds(Sds::new_len(&b)))
        }
        'i' | 'd' => {
            let v: i32 = match rng.below(6) {
                0 => 0,
                1 => -1,
                2 => i32::MIN,
                3 => i32::MAX,
                _ => rng.next_i64() as i32,
            };
            (format!("{tag} {v}"), FmtVal::Int(v as i64))
        }
        'I' => {
            let v: i64 = match rng.below(6) {
                0 => 0,
                1 => -1,
                2 => i64::MIN,
                3 => i64::MAX,
                _ => rng.next_i64(),
            };
            (format!("I {v}"), FmtVal::Int(v))
        }
        'u' => {
            let v: u32 = match rng.below(5) {
                0 => 0,
                1 => 1,
                2 => u32::MAX,
                _ => rng.next_u64() as u32,
            };
            (format!("u {v}"), FmtVal::Uint(v as u64))
        }
        'U' => {
            let v: u64 = match rng.below(5) {
                0 => 0,
                1 => 1,
                2 => u64::MAX,
                _ => rng.next_u64(),
            };
            (format!("U {v}"), FmtVal::Uint(v))
        }
        'c' => {
            let v: u8 = match rng.below(4) {
                0 => 0,
                1 => b'A',
                2 => 0xff,
                _ => rng.below(256) as u8,
            };
            (format!("c {v}"), FmtVal::Char(v))
        }
        _ => unreachable!(),
    }
}

fn gen_cat_fmt_op(
    rng: &mut Rng,
    skips: &mut SkipCounts,
    is_top_level: bool,
    state: Option<&mut Sds>,
) -> Option<String> {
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
                fmt.push(b'%');
            }
            let fmt_str = String::from_utf8(fmt.clone()).unwrap();
            if fmt_is_case_a(&fmt) {
                // Exercise Rust directly on excluded format case.
                if let Some(s) = state {
                    s.dup().cat_fmt(&fmt_str, &[]);
                } else {
                    let mut s = Sds::new("x");
                    s.cat_fmt(&fmt_str, &[]);
                }
                if is_top_level {
                    skips.fmt_case_a += 1;
                } else {
                    skips.fmt_step_a += 1;
                }
                return None;
            }
            if let Some(s) = state {
                s.cat_fmt(&fmt_str, &[]);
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
            let (a1, v1) = gen_fmt_arg(rng, t1);
            if let Some(s) = state {
                let fmt_str = String::from_utf8(fmt.clone()).unwrap();
                s.cat_fmt(&fmt_str, &[v1.as_format_arg()]);
            }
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
            let (a1, v1) = gen_fmt_arg(rng, t1);
            let (a2, v2) = gen_fmt_arg(rng, t2);
            if let Some(s) = state {
                let fmt_str = String::from_utf8(fmt.clone()).unwrap();
                s.cat_fmt(&fmt_str, &[v1.as_format_arg(), v2.as_format_arg()]);
            }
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
            let (a1, v1) = gen_fmt_arg(rng, combo[0]);
            let (a2, v2) = gen_fmt_arg(rng, combo[1]);
            let (a3, v3) = gen_fmt_arg(rng, combo[2]);
            if let Some(s) = state {
                let fmt_str = String::from_utf8(fmt.clone()).unwrap();
                s.cat_fmt(
                    &fmt_str,
                    &[v1.as_format_arg(), v2.as_format_arg(), v3.as_format_arg()],
                );
            }
            format!("fmt3 {} {a1} {a2} {a3}", hex(&fmt))
        }
    };
    Some(op)
}

fn gen_printf_case(rng: &mut Rng) -> String {
    const TAGS: [char; 5] = ['d', 'i', 'u', 's', 'c'];
    let init = rand_bytes(rng, 24);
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
    let mut input = rand_bytes(rng, 48);
    let mut sep = match rng.below(8) {
        0 => Vec::new(),
        1 => vec![0],
        2 => vec![b','],
        3 => b"_-_".to_vec(),
        4 => vec![0xaa, 0xaa],
        _ => rand_bytes(rng, 6),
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
        _ => rand_bytes(rng, 40),
    };
    if rng.below(8) == 0 {
        input.push(0);
        input.extend_from_slice(b"after");
    }
    format!("args {}", hex(&input))
}

fn gen_cat_repr_case(rng: &mut Rng) -> String {
    let payload = rand_bytes(rng, 48);
    if rng.next_bool() {
        format!("repr {}", hex(&payload))
    } else {
        let init = rand_bytes(rng, 20);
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
    let a = rand_bytes(rng, 32);
    let b = if rng.below(4) == 0 {
        let mut b = a.clone();
        if rng.next_bool() {
            mutate_bytes(rng, &mut b);
        }
        b
    } else {
        rand_bytes(rng, 32)
    };
    format!("cmp {} {}", hex(&a), hex(&b))
}

fn gen_join_case(rng: &mut Rng, binary: bool) -> String {
    let count = rng.below(7);
    if binary {
        let sep = rand_bytes(rng, 6);
        let mut cmd = format!("joinsds {} {count}", hex(&sep));
        for _ in 0..count {
            let item = rand_bytes(rng, 12);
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
            let mut coverage = CoverageCounts::default();
            let mut inputs: Vec<String> = Vec::with_capacity(60_025);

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

            // Dedicated positive incr cases on Type5 strings.
            inputs.push("ops new 6162636465|incr -3|incr 2".into());
            inputs.push("ops new 6162636465|clear|incr 4".into());
            inputs.push("ops new 6162636465|trim 6165|incr 2".into());
            inputs.push("ops new 6162636465|range 1 2|incr 3".into());
            inputs.push(format!("ops new {}|incr -5|incr 5", hex(&[b'a'; 31])));

            // Dedicated all-bytes sweeps for cat_repr and split_args.
            let all_bytes: Vec<u8> = (0u8..=255).collect();
            inputs.push(format!("repr {}", hex(&all_bytes)));
            for b in 1u8..=255 {
                inputs.push(format!("args {}", hex(&[b'"', b'a', b'"', b])));
            }

            // 18,000 ops chains
            for _ in 0..18_000 {
                inputs.push(gen_ops_case(&mut rng, &mut skips, &mut coverage));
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
                let init = rand_bytes(&mut rng, 24);
                let prefix = if rng.below(4) == 0 {
                    format!("ops new {}|make {}", hex(&init), rng.below(32))
                } else {
                    format!("ops new {}", hex(&init))
                };
                if let Some(op) = gen_cat_fmt_op(&mut rng, &mut skips, true, None) {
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
            skips.report_and_assert(total_cases, executed, &coverage);
            eprintln!("audit_differential elapsed={:?}", start.elapsed());
        })
        .expect("spawn 8 MiB test thread");
    handle.join().expect("audit_differential panicked");
}
