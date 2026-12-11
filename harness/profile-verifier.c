/* Link with -Wl,--wrap=ries_verify_candidate to time the verification boundary. */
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

int __real_ries_verify_candidate(struct ries_verifier *, const unsigned char *,
    const unsigned char *, const struct ries_match_limits *, double *);

int __wrap_ries_verify_candidate(struct ries_verifier *v, const unsigned char *lhs,
    const unsigned char *rhs, const struct ries_match_limits *limits, double *offset)
{
    if (!started) {
        atexit(report);
        started = 1;
    }
    unsigned long long start = thread_ns();
    int decision = __real_ries_verify_candidate(v, lhs, rhs, limits, offset);
    total_ns += thread_ns() - start;
    return decision;
}
