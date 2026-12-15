# The GMP and MPFR dependencies still use the native toolchain.
CC ?= cc
CFLAGS ?= -O2
export CC CFLAGS CPPFLAGS LDFLAGS LDLIBS
DOUBLE_BINARY = harness/target/ries-double

.PHONY: clean test bench FORCE

ries: FORCE
	cargo build --locked --release -p ries --target-dir target
	cp target/release/ries $@.tmp && mv -f $@.tmp $@

$(DOUBLE_BINARY): FORCE
	cargo build --locked --release -p ries --features double --target-dir target/double
	mkdir -p $(@D)
	cp target/double/release/ries $@.tmp && mv -f $@.tmp $@

clean:
	$(RM) ries $(DOUBLE_BINARY)

test: ries $(DOUBLE_BINARY)
	cargo test --locked --workspace
	cargo test --locked -p ries --features double --test library --test parallel --test catalog
	python3 -B tools/test_discovery.py

bench: ries
	cargo run --locked --quiet -p ries-harness -- $(REPEATS)
