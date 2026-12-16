# sds-rs

A safe, dependency-free Rust port of [antirez/sds](https://github.com/antirez/sds) **2.0.0** (`f74b9b785b63c6d8ea312d7e7864df5267149c85`). The BSD-2-Clause licence is retained at crate-root `LICENSE` and `upstream/LICENSE`.

## Why this port

SDS is a compact binary-safe dynamic-string library with a real embedded test suite. The only direct Rust crate found during selection was an unmaintained 2018 unsafe FFI wrapper, not a safe implementation. The complete selection rationale, including two regex candidates rejected for incompatible licences, appears first in [PORTING.md](PORTING.md).

## Rust API

```rust
use sds_rs::Sds;

let mut value = Sds::new("hello");
value.cat(" world");
assert_eq!(value.as_str(), Some("hello world"));

value.make_room_for(4);
value.spare_mut()[..4].fill(b'!');
value.incr_len(4);
assert_eq!(value.as_str(), Some("hello world!!!!"));
assert!(value.alloc() >= value.len());

let binary = Sds::new_len(b"a\0b");
assert_eq!(binary.len(), 3);
assert_eq!(binary.as_bytes(), b"a\0b");

let tokens = Sds::split_len(b"one,two,three", b",").unwrap();
assert_eq!(tokens.len(), 3);
assert_eq!(tokens[1].as_str(), Some("two"));
```

`Sds` explicitly tracks logical length, allocation, and header kind, so `avail`, `alloc`, `alloc_size`, growth, and compaction match C rather than depending on Rust’s `Vec` capacity. Length-based APIs are binary-safe. C-string APIs (`new`, `cat`, `copy`, joins, and format strings) stop at the first NUL.

The operation set includes duplication, growth, append/copy, trim/range/case/map, comparison, fast formatting, escaped representations, binary splits, quoted argument parsing, and joins. `cat_printf` provides the small safe formatting subset used by upstream tests; full libc `vsnprintf` is not emulated. `cat_fmt` implements SDS’s distinct fast-format subset.

## Build and test

```sh
cargo test -j 2                 # embedded, boundary, differential, and generated tests
cargo clippy -j 2 --all-targets -- -D warnings
make test                       # builds the C oracle first
make benchmark                  # fair optimized C/Rust workflows
```

The library has no dependencies, build script, C linkage, or unsafe code. Every Rust target uses `#![forbid(unsafe_code)]`. Differential tests execute identical command chains against the tagged C source without FFI.

A raw pointer-based C ABI is intentionally not exported. The original implementation remains in `upstream/` for testing and benchmarks.

See [PORTING.md](PORTING.md) for architecture, complete validation evidence, API distinctions, unsafe-free proof, and measured results.

## How this port was made

An AI coding agent running an open-weight model wrote this port, and a separate AI review checked it: unsafe-free on
every target, differential tests against the unmodified C original (vendored in `upstream/`), clippy clean, and
benchmarks re-run. See `PORTING.md` for the behaviour differences. Issues and corrections are welcome.
