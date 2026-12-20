# sds-rs differential fuzz target

Run the C-oracle differential target on the checked-in seed corpus and dictionary:
cargo +nightly fuzz run differential ../../../corpora/sds-rs/seeds -- -dict=../../../corpora/sds-rs/sds-rs.dict
