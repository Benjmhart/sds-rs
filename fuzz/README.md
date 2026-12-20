# sds-rs differential fuzz target

Run the C-oracle differential target on the checked-in seed corpus and dictionary:
cargo +nightly fuzz run differential ../../../corpora/sds-rs/seeds -- -dict=../../../corpora/sds-rs/sds-rs.dict

Run it from this `fuzz/` directory. The seed corpus and dictionary are not in this repository: the paths above assume
a `corpora/sds-rs/` checkout three levels up; point them at wherever yours lives, or drop them to start from an empty corpus.
