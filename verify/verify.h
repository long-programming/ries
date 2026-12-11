#ifndef RIES_VERIFY_H
#define RIES_VERIFY_H

#include <stddef.h>

/* Argument strings remain mutable and live until all profiles are freed. */
struct ries_profile;
enum { RIES_PROFILE_OPEN_ERROR = 1, RIES_PROFILE_READ_ERROR = 2 };
int ries_profile_read(const char *filename, struct ries_profile **profiles,
                      size_t *argc, char ***argv);
void ries_profiles_free(struct ries_profile *profiles);

int ries_parse_decimal(const char *input, int (*native)(char *, size_t));

/* Rewrite the two postfix buffers in place. Return the original LHS stack depth,
   or -1 on underflow. The native callbacks evaluate the square-root branch and
   print optional debug output while both strings are terminated. */
ptrdiff_t ries_solve_for_x(unsigned char *lhs, size_t len, const unsigned char *effects,
                          size_t *left_lengths, unsigned char *rhs, size_t capacity,
                          int (*negative_root)(unsigned char *, unsigned char *, int announce),
                          void (*trace)(unsigned char *, unsigned char *, size_t,
                                        const char *, const char *));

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
int ries_seen_equation(const struct ries_verifier *, const unsigned char *lhs,
                       const unsigned char *rhs);
int ries_seen_delta(const struct ries_verifier *, double delta);
size_t ries_remember_match(struct ries_verifier *, double delta,
                           const unsigned char *const sides[3][2], size_t remaining);
enum { RIES_REJECT = 0, RIES_RECORD = 1, RIES_SIMPLER = 2 };
int ries_verify_candidate(struct ries_verifier *verifier,
                          const unsigned char *lhs, const unsigned char *rhs,
                          const struct ries_match_limits *limits, double *offset);

void ries_format_digits(char *out, size_t length, unsigned char sign, int exponent,
                        const char *digits, size_t precision);
double ries_powi64(double base, int exponent);
double ries_square64(double base, double dx, double *derivative);
/* On x86-64 glibc Linux only. Exchange the ten x87 value bytes by address so
   padding and the ABI for long-double arguments never cross this boundary. */
void ries_powi80(const void *base, int exponent, void *result);
void ries_square80(const void *base, double dx, void *result, double *derivative);

#endif
