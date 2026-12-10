CC ?= cc
CFLAGS ?= -O2
HARNESS_MANIFEST = harness/Cargo.toml
DOUBLE_BINARY = harness/target/ries-double

.PHONY: clean test bench

ries: ries.c
	$(CC) $(CPPFLAGS) -DRIES_WANT_LDBL $(CFLAGS) $(LDFLAGS) -o $@ $< $(LDLIBS) -lm

clean:
	$(RM) ries $(DOUBLE_BINARY)

$(DOUBLE_BINARY): ries.c
	mkdir -p $(@D)
	$(CC) $(CPPFLAGS) $(CFLAGS) -URIES_WANT_LDBL $(LDFLAGS) -o $@ $< $(LDLIBS) -lm

test: ries $(DOUBLE_BINARY)
	cargo test --locked --manifest-path $(HARNESS_MANIFEST)

bench: ries
	cargo run --locked --quiet --manifest-path $(HARNESS_MANIFEST) -- $(REPEATS)
