# The GMP and MPFR dependencies still use the native toolchain.
CC ?= cc
CFLAGS ?= -O2
export CC CFLAGS CPPFLAGS LDFLAGS LDLIBS
DOUBLE_BINARY = harness/target/ries-double

.PHONY: clean test bench FORCE

ries: FORCE
	cargo build --locked --release -p ries --bin ries --target-dir target
	cp target/release/ries $@.tmp && mv -f $@.tmp $@

$(DOUBLE_BINARY): FORCE
	cargo build --locked --release -p ries --features double --bin ries --target-dir target/double
	mkdir -p $(@D)
	cp target/double/release/ries $@.tmp && mv -f $@.tmp $@

clean:
	$(RM) ries ries-recognize $(DOUBLE_BINARY)

ries-recognize: FORCE
	cargo build --locked --release --bin ries-recognize --target-dir target
	cp target/release/ries-recognize $@.tmp && mv -f $@.tmp $@

test: ries $(DOUBLE_BINARY) ries-recognize
	cargo test --locked --workspace
	cargo test --locked -p ries --features double --test library --test parallel --test catalog --test recognize
	python3 -B tools/test_discovery.py

bench: ries
	cargo run --locked --quiet -p ries-harness -- $(REPEATS)
