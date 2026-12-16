# Porting SDS to safe Rust

## Selection and rationale (chosen before implementation)

**Pick: [antirez/sds](https://github.com/antirez/sds), tag `2.0.0`.**

SDS (Simple Dynamic Strings) was selected because it satisfies all requirements and adds a memory/binary-string library to the porting portfolio:

- **Allowed licence:** BSD-2-Clause. The licence will be retained at crate root and under `upstream/`.
- **Small C library:** one implementation file plus headers and test helpers, well below 3,000 lines including its embedded test suite.
- **Real upstream tests:** `sds.c` contains a comprehensive `SDS_TEST_MAIN` suite for creation, capacity management, append/trim/case/compare, formatting, ranges, and binary data.
- **Tagged public reference:** `2.0.0` provides a fixed C implementation for differential tests and fair benchmarks.
- **No maintained safe-Rust port:** the direct `sds` crate from run-mojo is a 2018 unsafe FFI wrapper around the C library, not a safe Rust implementation, and has had no subsequent development. No maintained, dependency-free, safe Rust port of upstream SDS 2.0.0 was found during selection on 2026-12-15.
- **Useful differential surface:** length/capacity invariants, binary-NUL handling, allocation-size calculations, formatting, and in-place edits can be compared exactly against C while the Rust implementation uses safe owned storage.

Two other candidates were surveyed and rejected before this selection:
`kokke/tiny-regex-c` is Unlicense, and `cesanta/slre` is GPL/commercial; neither matches the required MIT/BSD/zlib licence set.

## Upstream provenance and scope

The implementation uses the complete unmodified `2.0.0` archive, annotated tag object `568d691c80cd997bf8c15c47d10c3ebc0a879737`, commit `f74b9b785b63c6d8ea312d7e7864df5267149c85`. See `UPSTREAM.md`. The core and embedded test helpers total 1,626 lines. The BSD-2-Clause licence is retained verbatim at crate-root `LICENSE` and `upstream/LICENSE`.

The port covers binary creation/duplication, explicit capacity metadata, reserve/compact/grow, append/copy, update/clear, trim/range/case/map, comparison, number conversion, fast formatting and a small safe `printf` subset, escaped representations, binary splitting, quoted argument parsing, and joining. A raw pointer ABI and allocator-base access are not exported.

## Approach

| C mechanism | Safe Rust representation |
| --- | --- |
| `sds` pointer into a header-backed allocation | Owned `Sds` with a byte vector and explicit logical length/allocation/kind |
| Five packed header layouts | `SdsType` with exact header sizes 1, 3, 5, 9, and 17 bytes |
| `sdslen`, `sdsalloc`, `sdsavail` | Checked methods using SDS rules rather than `Vec::capacity` |
| `sdsMakeRoomFor` / `sdsRemoveFreeSpace` | Explicit SDS growth and compaction policy with the same thresholds and type selection |
| Manual writes past logical end | `spare_mut()` followed by checked `incr_len()` |
| C strings | `&str` and `&[u8]`; C-string entry points stop at the first NUL |
| Binary strings | Length-based `&[u8]` APIs preserving embedded NUL and non-UTF-8 bytes |
| Returned token arrays | `Option<Vec<Sds>>` with owned results and RAII destruction |
| Variadic formatting | Typed `FormatArg` and the safe `cat_fmt`/`cat_printf` subsets |

The backing vector always has `alloc + 1` elements and a trailing NUL at the logical length. Rust allocator capacity is deliberately irrelevant to public behavior. Type 5 additionally reports allocation as current logical length, so trim/range/clear and subsequent copy growth preserve C's less-obvious metadata transitions.

## Test coverage

Run everything with `cargo test -j 2` or `make test`. There are **14 Rust tests**, all passing on the reference machine.

### Embedded and boundary tests

`tests/upstream.rs` covers all 26 embedded assertion sites: creation, concatenation/copy, signed and unsigned formatting, trimming, ranges, comparison, escaped representation, and the ten-step reservation loop. It also tests:

- Fresh header boundaries at 0, 1, 31, 32, 254, 255, 65,534, and 65,535.
- Empty compaction becoming type 5 and exact allocation sizes.
- Binary NUL and non-UTF-8 data, spare writes, zero growth, and negative increments.
- Binary/multi-character splitting, trailing empty tokens, quoted argument parsing, joins, and C-string first-NUL semantics.

### Full-state C differential tests

`tests/c_oracle.c` builds the tagged C implementation and executes identical command chains. The protocol compares final content plus header kind, logical length, reported allocation, available space, and total allocation size.

`tests/differential.rs` covers the embedded growth loop, editing, compaction, all fresh-type boundaries, binary splits, argument errors, escaped representations, and formatting. The generated suite adds:

- 500 randomized operation chains with capacity and content-history interactions.
- 400 binary split cases, including empty and multi-byte separators.
- 300 valid and 100 malformed argument-parser cases.
- 100 escaped-representation cases spanning arbitrary bytes.
- Exact preallocation boundaries immediately below, at, and above 1 MiB.

These tests found two important compatibility bugs: C's `strchr(cset, '\0')` makes NUL a member of every trim set, and type-5 `alloc()` is current length rather than retained capacity. Both are now pinned by direct and differential tests.

## Behavior distinctions

No remaining content or metadata mismatch is known for defined C behavior on the supported operation set at practical input sizes. Intentional API distinctions are:

- A raw pointer-based C ABI, `sdsAllocPtr`, custom allocators, and manual free functions are not exposed. Safe owned storage and explicit metadata replace them.
- Full libc `vsnprintf` is not reimplemented. `cat_printf` supports the documented safe subset (`%d`/`%i`, `%u`, `%s`, `%c`, and `%%`) used by the embedded `%d` test. SDS's separate `cat_fmt` supports `%s`, `%S`, `%i`, `%I`, `%u`, `%U`, `%%`, and upstream's unknown-specifier behavior, with direct and C differential tests.
- Allocation failure and arithmetic overflow follow Rust's normal allocation and integer policies rather than C's inconsistent unchecked behavior.
- Locale- or signed-char-dependent undefined C behavior is not emulated. Case conversion is deterministic ASCII; valid ASCII behavior is covered directly.
- C's unreliable source/destination alias cases are not used as a compatibility contract. Rust's safe borrowing makes the valid workflows explicit.

## Unsafe-free proof

The library and every Rust test/example target contain `#![forbid(unsafe_code)]`. There are no normal or development Rust dependencies and no build script. The following audit produces no unsafe blocks:

```sh
grep -RIn --include='*.rs' -E '\bunsafe[[:space:]]*\{' src tests examples
cargo tree --edges normal       # only sds-rs itself
cargo clippy -j 2 --all-targets -- -D warnings
```

`grep` was used instead of adding cargo-geiger and its dependency/toolchain overhead. The C oracle and benchmark are test-only reference programs and are not linked into the Rust library.

## Benchmarks

Command: `make benchmark ITERATIONS=5000 SAMPLES=7` (the defaults are the same). C uses `cc -O2 -std=c99`; Rust uses `--release` with thin LTO. Both implementations perform identical workflows with matching content and metadata checksums:

1. One hundred 64-byte appends and destruction.
2. Reserve, write/increment, trim, inclusive range, compaction, and destruction.
3. Binary splitting and token/result destruction.

Reference environment: Linux x86_64 under gVisor, 2 available CPUs, GCC 16.2.1, rustc 1.100.1, 2026-12-15. Figures are **median wall time per full workflow from seven samples of 5,000 iterations**, not a cross-platform guarantee.

| Workflow | C | Rust | Relative result |
| --- | ---: | ---: | --- |
| Append/growth | 704.674 ns | 425.050 ns | Rust 1.66× faster |
| Reserve/edit/compact | 91.003 ns | 155.558 ns | Rust 1.71× slower |
| Binary split/destruction | 413.031 ns | 326.991 ns | Rust 1.26× faster |

The result is mixed rather than uniformly pro-Rust or pro-C. Rust's `Vec` growth and owned token vectors are faster for append/split on this machine, while the explicit metadata edit/compact workflow is slower. Re-run the target for host-specific numbers; raw output is written to ignored `benches/results.txt`.
