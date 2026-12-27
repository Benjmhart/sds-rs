#![forbid(unsafe_code)]

use sds_rs::{FormatArg, Sds, SdsType};
use std::cmp::Ordering;

#[test]
fn create_concat_copy_and_format() {
    let mut x = Sds::new("foo");
    assert_eq!(x.len(), 3);
    assert_eq!(x.as_c_bytes(), b"foo\0");
    x = Sds::new_len(b"fo");
    assert_eq!(x.len(), 2);
    x.cat("bar");
    assert_eq!(x.as_bytes(), b"fobar");
    x.copy("a");
    assert_eq!(x.as_bytes(), b"a");
    x.copy("xyzxxxxxxxxxxyyyyyyyyyykkkkkkkkkk");
    assert_eq!(x.len(), 33);
    assert_eq!(x.as_bytes(), b"xyzxxxxxxxxxxyyyyyyyyyykkkkkkkkkk");

    let mut decimal = Sds::empty();
    decimal.cat_printf("%d", &[FormatArg::Int(123)]);
    assert_eq!(decimal.as_str(), Some("123"));

    let mut formatted = Sds::empty();
    formatted.cat_fmt(
        "Hello %s World %I,%I--",
        &[
            FormatArg::Str("Hi!"),
            FormatArg::Int(i64::MIN),
            FormatArg::Int(i64::MAX),
        ],
    );
    assert_eq!(
        formatted.as_str(),
        Some("Hello Hi! World -9223372036854775808,9223372036854775807--")
    );
    let mut unsigned = Sds::new("--");
    unsigned.cat_fmt(
        "%u,%U--",
        &[FormatArg::Uint(u32::MAX as u64), FormatArg::Uint(u64::MAX)],
    );
    assert_eq!(
        unsigned.as_str(),
        Some("--4294967295,18446744073709551615--")
    );
    let mut unknown = Sds::empty();
    unknown.cat_fmt("%q%i%%%d", &[FormatArg::Int(42), FormatArg::Int(99)]);
    assert_eq!(unknown.as_str(), Some("q42%d"));
    assert_eq!(
        Sds::from_long_long(i64::MIN).as_str(),
        Some("-9223372036854775808")
    );
}

#[test]
fn trim_range_compare_and_repr() {
    let mut all = Sds::new(" x ");
    all.trim(b" x");
    assert!(all.is_empty());
    let mut one = Sds::new(" x ");
    one.trim(b" ");
    assert_eq!(one.as_bytes(), b"x");
    let mut nul = Sds::new_len(b"\0abc\0");
    nul.trim(b" ");
    assert_eq!(nul.as_bytes(), b"abc");

    let mut x = Sds::new("xxciaoyyy");
    x.trim(b"xy");
    assert_eq!(x.as_bytes(), b"ciao");
    for (start, end, expected) in [
        (1, 1, "i"),
        (1, -1, "iao"),
        (-2, -1, "ao"),
        (2, 1, ""),
        (1, 100, "iao"),
        (100, 100, ""),
    ] {
        let mut y = x.dup();
        y.range(start, end);
        assert_eq!(y.as_str(), Some(expected));
    }
    assert!(Sds::new("foo").compare(&Sds::new("foa")) > 0);
    assert_eq!(Sds::new("bar").compare(&Sds::new("bar")), 0);
    assert!(Sds::new("aar").compare(&Sds::new("bar")) < 0);
    assert_eq!(Sds::new("a").cmp(&Sds::new("aa")), Ordering::Less);

    let mut repr = Sds::empty();
    repr.cat_repr(b"\x07\n\0foo\r");
    assert_eq!(repr.as_bytes(), br#""\a\n\x00foo\r""#);
}

#[test]
fn make_room_and_incr_match_upstream_loop() {
    let mut x = Sds::new("0");
    assert_eq!(x.len(), 1);
    assert_eq!(x.avail(), 0);
    for _ in 0..10 {
        let oldlen = x.len();
        x.make_room_for(10);
        assert_eq!(x.len(), oldlen);
        if x.kind() != SdsType::Type5 {
            assert!(x.avail() >= 10);
        }
        for (index, byte) in x.spare_mut()[..10].iter_mut().enumerate() {
            *byte = b'A' + index as u8;
        }
        x.incr_len(10);
    }
    let expected = format!("0{}", "ABCDEFGHIJ".repeat(10));
    assert_eq!(x.as_bytes(), expected.as_bytes());
    assert_eq!(x.len(), 101);
}

#[test]
fn capacity_thresholds_and_compaction() {
    for (len, kind) in [
        (0, SdsType::Type8),
        (1, SdsType::Type5),
        (31, SdsType::Type5),
        (32, SdsType::Type8),
        (254, SdsType::Type8),
        (255, SdsType::Type16),
        (65534, SdsType::Type16),
        (65535, SdsType::Type32),
    ] {
        let value = Sds::new_len(&vec![b'x'; len]);
        assert_eq!(value.kind(), kind, "length {len}");
        assert_eq!(value.alloc_size(), kind.header_size() + len + 1);
    }
    let mut value = Sds::new("a");
    value.make_room_for(100);
    assert!(value.avail() >= 100);
    let allocated = value.alloc();
    value.remove_free_space();
    assert_eq!(value.alloc(), 1);
    assert_eq!(value.avail(), 0);
    assert!(value.alloc_size() <= allocated);
    let mut empty = Sds::empty();
    empty.remove_free_space();
    assert_eq!(empty.kind(), SdsType::Type5);
}

#[test]
fn binary_safety_growth_and_mutation() {
    let mut value = Sds::new_len(b"a\0b\xff");
    assert_eq!(value.len(), 4);
    assert_eq!(value.as_bytes(), b"a\0b\xff");
    value.as_mut_bytes()[0] = 0;
    value.update_len();
    assert!(value.is_empty());
    value.copy_len(b"xy");
    value.clear();
    assert!(value.is_empty());
    value.grow_zero(5);
    assert_eq!(value.as_bytes(), b"\0\0\0\0\0");
    value.incr_len(-2);
    assert_eq!(value.len(), 3);
    value.incr_len(2);
    assert_eq!(value.len(), 5);

    assert_eq!(Sds::new("a\0b").as_bytes(), b"a");
    let mut c_string = Sds::new("a\0b");
    c_string.cat("b\0c");
    assert_eq!(c_string.as_bytes(), b"ab");
    c_string.copy("x\0y");
    assert_eq!(c_string.as_bytes(), b"x");
    assert_eq!(Sds::join(&["a\0x", "b"], "-\0x").as_bytes(), b"a-b");
    let args = Sds::split_args(b"foo\0bar").unwrap();
    assert_eq!(args.len(), 1);
    assert_eq!(args[0].as_bytes(), b"foo");
}

#[test]
fn case_map_join_and_split_len() {
    let mut value = Sds::new("Hello");
    value.to_lowercase();
    assert_eq!(value.as_str(), Some("hello"));
    value.to_uppercase();
    assert_eq!(value.as_str(), Some("HELLO"));
    value.map_chars(b"HO", b"01");
    assert_eq!(value.as_str(), Some("0ELL1"));
    assert_eq!(Sds::join(&["a", "b", "c"], "--").as_str(), Some("a--b--c"));
    assert_eq!(
        Sds::join_sds(&[Sds::new_len(b"a\0b"), Sds::new("c")], b",").as_bytes(),
        b"a\0b,c"
    );

    let split = Sds::split_len(b"foo_-_bar_-_", b"_-_").unwrap();
    assert_eq!(split.len(), 3);
    assert_eq!(split[0].as_str(), Some("foo"));
    assert_eq!(split[1].as_str(), Some("bar"));
    assert!(split[2].is_empty());
    assert!(Sds::split_len(b"", b",").unwrap().is_empty());
    assert!(Sds::split_len(b"abc", b"").is_none());
}

#[test]
fn split_args_supports_quotes_escapes_hex_and_errors() {
    let args = Sds::split_args("foo bar \"newline\\n\" 'literal' \"\\xff\\x00other\"").unwrap();
    assert_eq!(args.len(), 5);
    assert_eq!(args[0].as_str(), Some("foo"));
    assert_eq!(args[1].as_str(), Some("bar"));
    assert_eq!(args[2].as_bytes(), b"newline\n");
    assert_eq!(args[3].as_str(), Some("literal"));
    assert_eq!(args[4].as_bytes(), b"\xff\0other");
    assert!(Sds::split_args("").unwrap().is_empty());
    assert!(Sds::split_args("\"foo\"bar").is_none());
    assert!(Sds::split_args("\"foo").is_none());
    assert!(Sds::split_args("'foo").is_none());
}

#[test]
fn range_extreme_i64_bounds_do_not_overflow() {
    let mut s = Sds::new("ciao");
    s.range(0, i64::MAX);
    assert_eq!(s.as_str(), Some("ciao"));

    let mut s = Sds::new("ciao");
    s.range(i64::MIN, i64::MAX);
    assert_eq!(s.as_str(), Some("ciao"));
}
