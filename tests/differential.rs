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
        "args 0b20666f6f",   // \v foo
        "args 0c20666f6f",   // \f foo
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

#[test]
fn differential_c_string_entrypoints_and_dup() {
    let inputs = vec![
        "ops empty|dup".into(),
        "ops newc 610062|dup|catc 630064|catsds 650066|copyc 780079".into(),
        "ops newc -|catc 68656c6c6f|dup|copyc -".into(),
        format!("ops newc {}|dup", hex(&vec![b'a'; 31])),
        format!("ops newc {}|catc 62|dup", hex(&vec![b'a'; 31])),
        format!("ops newc {}|copyc 62|dup", hex(&vec![b'a'; 255])),
        "ops new 610062|catsds 006300|dup".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_from_long_long_compare_and_joins() {
    let inputs = vec![
        "ops fromll 0".into(),
        "ops fromll 1".into(),
        "ops fromll -1".into(),
        format!("ops fromll {}", i64::MAX),
        format!("ops fromll {}", i64::MIN),
        "ops fromll 42|catc 21|dup".into(),
        "cmp - -".into(),
        "cmp 61 -".into(),
        "cmp - 61".into(),
        "cmp 610062 610063".into(),
        "cmp 610062 61006200".into(),
        "cmp 00 ff".into(),
        "cmp ff 00".into(),
        "join 2c 0".into(),
        "join 2c 1 6162".into(),
        "join 2d0078 3 610078 620079 63".into(),
        "join - 3 - 61 -".into(),
        "joinsds 2c 0".into(),
        "joinsds 2c 1 610062".into(),
        "joinsds 00ff 3 610062 00 -".into(),
        "joinsds - 2 ff00 00ff".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_map_chars_repr_on_nonempty_and_fmt_sds() {
    let inputs = vec![
        "ops new 48656c6c6f|map 486c4f 303132".into(),
        "ops new 61006261|map 6161 5859".into(),
        "ops new 610062|map 00 5a".into(),
        "ops new 616263|map - -".into(),
        "ops new 616263|repr 000708090a0d225cff".into(),
        "ops new -|make 16|repr 615c6222".into(),
        "ops new 6162|make 16|fmt1 2553 S 780079".into(),
        "ops new 6162|make 32|fmt3 25732d25492d2553 s 6869 I -12345 S 0061ff".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_trim_stops_at_nul_in_cset() {
    let inputs = vec!["ops new 6162636261|trim 610062".into()];
    compare(&inputs);
}

#[test]
fn differential_cat_fmt_growth_matches_c() {
    let inputs = vec![
        "ops new 61|fmt1 2573 s -".into(),
        "ops new 2d2d|fmt1 2575 u 123".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_cat_printf_growth_and_nul_truncation() {
    let inputs = vec![
        "ops new 2d2d|printf1 68656c6c6f202564 d 123".into(),
        "ops new 2d2d|printf1 61256362 c 0".into(),
    ];
    compare(&inputs);
}

#[test]
fn differential_update_len_after_spare_write() {
    let inputs = vec![
        "ops new 6162|make 10|spare 636400|update".into(),
        "ops new 616263646566|clear|make 1|spare 7879|update".into(),
    ];
    compare(&inputs);
}
