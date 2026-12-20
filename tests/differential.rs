#![forbid(unsafe_code)]

mod common;
use common::{compare, hex};

#[test]
fn differential_creation_capacity_and_edit_sequences() {
    let inputs = vec![
        "ops new -".into(),
        "ops new 666f6f|cat 626172|copy 61|copy 78797a".into(),
        "ops new 30|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|compact".into(),
        "ops new 30|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10|make 10|incr 10".into(),
        "ops new 207820|trim 2078".into(),
        "ops new 78786369616f797979|trim 7879|range 1 -1".into(),
        "ops new 78786369616f797979|trim 7879|range -2 -1".into(),
        "ops new 78786369616f797979|trim 7879|range 2 1".into(),
        "ops new 78786369616f797979|trim 7879|range 1 100".into(),
        "ops new 78786369616f797979|trim 7879|range 100 100".into(),
        "ops new 610062ff|update|grow 5|incr -2|incr 2|clear".into(),
        "ops new 48656c6c6f|lower|upper|map 484f 3031".into(),
        "ops new 61|make 100|compact".into(),
        "ops new -|compact".into(),
        "ops new 616263|make 100|copy 78|trim 20|range 0 -100".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_header_thresholds() {
    let inputs: Vec<String> = [0, 1, 31, 32, 254, 255, 65534, 65535]
        .into_iter()
        .map(|len| format!("ops new {}", hex(&vec![b'x'; len])))
        .collect();
    compare(&inputs);
}

#[test]
fn differential_repr_growth_matches_single_append() {
    // C's sdscatrepr appends `\` + the escaped byte in one sdscatlen call,
    // so the growth policy (and thus alloc/avail/alloc_size) differs from a
    // naive two-call port.
    let inputs: Vec<String> = [
        "repr 615c62", // a\b
        "repr 2261",   // "a
        "repr 5c",     // backslash
        "repr 2222",   // ""
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    compare(&inputs);
}

#[test]
fn differential_split_args_c_isspace() {
    // sdssplitargs uses C isspace, which includes vertical tab and form feed;
    // Rust's is_ascii_whitespace omits vertical tab.
    let inputs: Vec<String> = [
        "args 0b20666f6f", // \v foo
        "args 0c20666f6f", // \f foo
        "args 22666f6f220b", // "foo"\v (closing quote followed by vertical tab)
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    compare(&inputs);
}

#[test]
fn differential_split_args_repr_and_formatting() {
    let inputs = vec![
        "split 666f6f5f2d5f6261725f2d5f 5f2d5f".into(),
        "split - 2c".into(),
        "split 616263 -".into(),
        "split 2c2c 2c".into(),
        "args 666f6f2062617220226e65776c696e655c6e2220276c69746572616c2720225c7866665c7830306f7468657222".into(),
        "args 22666f6f22626172".into(),
        "args 22666f6f".into(),
        "args -".into(),
        "repr 070a00666f6f0d".into(),
        "fmt-signed".into(),
        "fmt-unsigned".into(),
        "fmt-unknown".into(),
        "printf".into(),
    ];
    compare(&inputs);
}
