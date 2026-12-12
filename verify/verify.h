#ifndef RIES_VERIFY_H
#define RIES_VERIFY_H

#include <stddef.h>
#include <stdint.h>


/* The verifier owns the parsed decimal and trigonometric scale.
   A null scale selects sinpi/cospi/tanpi. The offset is relative to the
   search center, including the signed half-unit shift for --match-all-digits. */
struct ries_verifier;
struct ries_verifier *ries_verifier_new(const char *target, int match_digits,
                                        const char *trig_scale);
void ries_verifier_free(struct ries_verifier *verifier);
int ries_seen_equation(const struct ries_verifier *, const unsigned char *lhs,
                       const unsigned char *rhs);
struct ries_display_symbols;
struct ries_promotion {
  double minimum, maximum, delta;
  size_t max_len, forth_width, remaining;
  int format, multiply, refine, exact, output, newton;
  const struct ries_display_symbols *symbols;
  const uint8_t *debug;
  int16_t (*complexity)(uint8_t *);
  void (*mark)(uint8_t *);
  int (*negative_root)(uint8_t *, uint8_t *, int);
  void (*trace)(uint8_t *, uint8_t *, size_t, const char *, const char *);
  void (*preprocess)(const uint8_t *, size_t);
  void (*explain)(uint8_t *, uint8_t *, double, int);
  /* Results. Display strings are borrowed until the next promotion. */
  const char *lhs, *rhs;
  size_t growth;
  int cost, atan_flags;
};
/* 1 = new record, 0 = no new record, -1 = insufficient history budget. */
int ries_promote(struct ries_verifier *, const uint8_t *, const uint8_t *, struct ries_promotion *);

short ries_eval(const char *expr, const unsigned char effects[256], size_t max_length,
                void *context, short (*step)(void *, unsigned char, size_t, int));

#endif
