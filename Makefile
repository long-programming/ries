CC ?= cc
CFLAGS ?= -O2
HARNESS_MANIFEST = harness/Cargo.toml
DOUBLE_BINARY = harness/target/ries-double
VERIFY_LIB = target/release/libries_verify.a
VERIFY_LINK = $(VERIFY_LIB) -ldl -lpthread -lm

.PHONY: clean test bench

ries: ries.c verify/verify.h verify/index.h verify/select.h verify/cli.h verify/cli-options.inc $(VERIFY_LIB)
	$(CC) $(CPPFLAGS) -DRIES_WANT_LDBL $(CFLAGS) $(LDFLAGS) -o $@ $< $(LDLIBS) $(VERIFY_LINK)

$(VERIFY_LIB): Cargo.toml Cargo.lock verify/Cargo.toml verify/build.rs verify/cli-options.inc $(wildcard verify/src/*.rs)
	cargo build --locked --release -p ries-verify --target-dir target

clean:
	$(RM) ries $(DOUBLE_BINARY)

$(DOUBLE_BINARY): ries.c verify/verify.h verify/index.h verify/select.h verify/cli.h verify/cli-options.inc $(VERIFY_LIB)
	mkdir -p $(@D)
	$(CC) $(CPPFLAGS) $(CFLAGS) -URIES_WANT_LDBL $(LDFLAGS) -o $@ $< $(LDLIBS) $(VERIFY_LINK)

test: ries $(DOUBLE_BINARY)
	cargo test --locked --workspace

bench: ries
	cargo run --locked --quiet --manifest-path $(HARNESS_MANIFEST) -- $(REPEATS)
