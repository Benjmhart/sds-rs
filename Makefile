CC ?= cc
CFLAGS ?= -O2 -std=c99 -Wall -Wextra
LDLIBS ?= -lm
ITERATIONS ?= 5000
SAMPLES ?= 7

.PHONY: all test benchmark clean
all: target/c-oracle

target/c-oracle: tests/c_oracle.c upstream/sds.c upstream/sds.h upstream/sdsalloc.h
	@mkdir -p target
	tmp="$@.tmp.$$$$"; $(CC) $(CPPFLAGS) $(CFLAGS) -Iupstream tests/c_oracle.c upstream/sds.c -o "$$tmp" $(LDFLAGS) $(LDLIBS) && mv "$$tmp" $@

test: all
	cargo test -j 2

benches/c_bench: benches/c_bench.c upstream/sds.c upstream/sds.h upstream/sdsalloc.h
	$(CC) $(CPPFLAGS) $(CFLAGS) -Iupstream benches/c_bench.c upstream/sds.c -o $@ $(LDFLAGS) $(LDLIBS)

benchmark: benches/c_bench
	cargo build --release -j 2 --example sds_bench
	./benches/c_bench $(ITERATIONS) $(SAMPLES) > benches/results.txt
	./target/release/examples/sds_bench $(ITERATIONS) $(SAMPLES) >> benches/results.txt
	@cat benches/results.txt

clean:
	cargo clean
	rm -f benches/c_bench
