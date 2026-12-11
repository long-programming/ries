CC ?= cc
CFLAGS ?= -O2
export CC CFLAGS CPPFLAGS LDFLAGS LDLIBS
DOUBLE_BINARY = harness/target/ries-double
SOLVER_SOURCES = Cargo.toml Cargo.lock build.rs ries.c $(wildcard src/*.rs verify/*.h verify/*.inc verify/src/*.rs) verify/Cargo.toml verify/build.rs

.PHONY: clean test bench

ries: $(SOLVER_SOURCES)
	cargo build --locked --release -p ries --target-dir target
	cp target/release/ries $@

$(DOUBLE_BINARY): $(SOLVER_SOURCES)
	cargo build --locked --release -p ries --features double --target-dir target/double
	mkdir -p $(@D)
	cp target/double/release/ries $@

clean:
	$(RM) ries $(DOUBLE_BINARY)

test: ries $(DOUBLE_BINARY)
	cargo test --locked --workspace

bench: ries
	cargo run --locked --quiet -p ries-harness -- $(REPEATS)
