#![forbid(unsafe_code)]

mod common;
use common::{compare, hex};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

fn bytes(rng: &mut Rng, max: usize, alphabet: &[u8]) -> Vec<u8> {
    (0..rng.below(max + 1))
        .map(|_| alphabet[rng.below(alphabet.len())])
        .collect()
}

#[test]
fn property_operation_sequences_match_c() {
    let mut rng = Rng(0xc150_f74b_9b78);
    let inputs: Vec<String> = (0..500)
        .map(|_| {
            let initial = bytes(&mut rng, 40, b"abcXYZ019 \0");
            let mut sequence = format!("ops new {}", hex(&initial));
            for _ in 0..12 {
                match rng.below(12) {
                    0 => {
                        let value = bytes(&mut rng, 8, b"abc\0");
                        sequence.push_str(&format!("|cat {}", hex(&value)));
                    }
                    1 => {
                        let value = bytes(&mut rng, 12, b"xyz\0");
                        sequence.push_str(&format!("|copy {}", hex(&value)));
                    }
                    2 => {
                        let amount = rng.below(100);
                        sequence.push_str(&format!("|make {amount}"));
                    }
                    3 => {
                        sequence.push_str("|make 100");
                        let amount = 1 + rng.below(10);
                        sequence.push_str(&format!("|incr {amount}"));
                    }
                    4 => sequence.push_str("|update"),
                    5 => {
                        let target = rng.below(100);
                        sequence.push_str(&format!("|grow {target}"));
                    }
                    6 => {
                        let start = rng.below(120) as i64 - 60;
                        let end = rng.below(120) as i64 - 60;
                        sequence.push_str(&format!("|range {start} {end}"));
                    }
                    7 => {
                        sequence.push_str("|trim 207879");
                    }
                    8 => sequence.push_str("|compact"),
                    9 => {
                        sequence.push_str("|clear");
                    }
                    10 => sequence.push_str(if rng.below(2) == 0 {
                        "|lower"
                    } else {
                        "|upper"
                    }),
                    _ => sequence.push_str("|map 484f 3031"),
                }
            }
            sequence
        })
        .collect();
    compare(&inputs);
}

#[test]
fn property_binary_splits_match_c() {
    let mut rng = Rng(0x5eed_f74b_9b78);
    let separators = [b"".as_slice(), b",", b"_-_", b"\0", b"ab"];
    let inputs: Vec<String> = (0..400)
        .map(|_| {
            let input = bytes(&mut rng, 40, b"ab,_-\0");
            let separator = separators[rng.below(separators.len())];
            format!("split {} {}", hex(&input), hex(separator))
        })
        .collect();
    compare(&inputs);
}

fn argument_token(rng: &mut Rng) -> String {
    match rng.below(6) {
        0 => "plain".into(),
        1 => "\"quoted text\"".into(),
        2 => "'single quoted'".into(),
        3 => "\"\\n\\r\\t\\b\\a\"".into(),
        4 => "\"\\x00\\xff\\x41\"".into(),
        _ => "pre\"mid token\"post".into(),
    }
}

#[test]
fn property_argument_parser_and_repr_match_c() {
    let mut rng = Rng(0xa463_f74b_9b78);
    let mut inputs: Vec<String> = (0..300)
        .map(|_| {
            let line: Vec<String> = (0..rng.below(6))
                .map(|_| argument_token(&mut rng))
                .collect();
            format!("args {}", hex(line.join(" ").as_bytes()))
        })
        .collect();
    inputs.extend((0..100).map(|_| {
        let mut line = argument_token(&mut rng);
        if rng.below(2) == 0 {
            line.push_str("bad");
        } else {
            line.push('"');
        }
        format!("args {}", hex(line.as_bytes()))
    }));
    for _ in 0..100 {
        let input = bytes(&mut rng, 60, &(0u8..=255).collect::<Vec<_>>());
        inputs.push(format!("repr {}", hex(&input)));
    }
    compare(&inputs);
}

#[test]
fn differential_preallocation_threshold_and_final_capacity() {
    let inputs = vec![
        "ops new 30|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10".into(),
        "ops new 30|make 1048574".into(),
        "ops new 30|make 1048575".into(),
        "ops new 30|make 1048576".into(),
    ];
    compare(&inputs);
}
