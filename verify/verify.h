#ifndef RIES_VERIFY_H
#define RIES_VERIFY_H

#include <stddef.h>

int ries_parse_decimal(const char *input, int (*native)(char *, size_t));

/* The verifier owns the parsed decimal and trigonometric scale.
   A null scale selects sinpi/cospi/tanpi. The offset is relative to the
   search center, including the signed half-unit shift for --match-all-digits. */
struct ries_verifier;
struct ries_verifier *ries_verifier_new(const char *target, int match_digits,
                                        const char *trig_scale);
void ries_verifier_free(struct ries_verifier *verifier);
struct ries_match_limits {
  double minimum, maximum;
  int complexity, refine;
};
enum { RIES_REJECT = 0, RIES_RECORD = 1, RIES_SIMPLER = 2 };
int ries_verify_candidate(struct ries_verifier *verifier,
                          const unsigned char *lhs, const unsigned char *rhs,
                          const struct ries_match_limits *limits, double *offset);

short ries_eval(const char *expr, const unsigned char effects[256], size_t max_length,
                void *context, short (*step)(void *, unsigned char, size_t, int));
void ries_format_digits(char *out, size_t length, unsigned char sign, int exponent,
                        const char *digits, size_t precision);
double ries_powi64(double base, int exponent);
double ries_square64(double base, double dx, double *derivative);
/* On x86-64 glibc Linux only. Exchange the ten x87 value bytes by address so
   padding and the ABI for long-double arguments never cross this boundary. */
void ries_powi80(const void *base, int exponent, void *result);
void ries_square80(const void *base, double dx, void *result, double *derivative);

#endif
