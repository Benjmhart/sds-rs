# Upstream source

- Project: [antirez/sds](https://github.com/antirez/sds)
- Release tag: [`2.0.0`](https://github.com/antirez/sds/releases/tag/2.0.0)
- Annotated tag object: `568d691c80cd997bf8c15c47d10c3ebc0a879737`
- Tagged commit: `f74b9b785b63c6d8ea312d7e7864df5267149c85`
- Retrieved: 2026-12-15 from `https://github.com/antirez/sds/archive/refs/tags/2.0.0.tar.gz`
- License: BSD-2-Clause; identical copies are retained at crate-root `LICENSE` and `upstream/LICENSE`.

The `upstream/` directory is the unmodified tagged archive with its top-level
directory removed. `sds.c`, `sds.h`, `sdsalloc.h`, and `testhelp.h` total 1,626
lines, including the `SDS_TEST_MAIN` suite. C sources are used only for the
differential oracle and fair benchmarks; they are not linked into the Rust library.
