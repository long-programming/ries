CC ?= cc
CFLAGS ?= -O2

.PHONY: clean

ries: ries.c
	$(CC) $(CPPFLAGS) -DRIES_WANT_LDBL $(CFLAGS) $(LDFLAGS) -o $@ $< $(LDLIBS) -lm

clean:
	$(RM) ries
