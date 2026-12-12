/* Link with -Wl,--wrap=ries_promote to time candidate promotion. */
#include "verify/verify.h"
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static unsigned long long total_ns;
static int started;

static unsigned long long thread_ns(void)
{
    struct timespec t;
    if (clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t) != 0) {
        perror("clock_gettime");
        exit(EXIT_FAILURE);
    }
    return (unsigned long long)t.tv_sec * 1000000000ULL + t.tv_nsec;
}

static void report(void)
{
    fprintf(stderr, "verifier_cpu_ns=%llu\n", total_ns);
}

int __real_ries_promote(struct ries_verifier *, const unsigned char *,
    const unsigned char *, struct ries_promotion *);

int __wrap_ries_promote(struct ries_verifier *v, const unsigned char *lhs,
    const unsigned char *rhs, struct ries_promotion *match)
{
    if (!started) {
        atexit(report);
        started = 1;
    }
    unsigned long long start = thread_ns();
    int decision = __real_ries_promote(v, lhs, rhs, match);
    total_ns += thread_ns() - start;
    return decision;
}
