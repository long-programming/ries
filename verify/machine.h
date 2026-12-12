#ifndef RIES_MACHINE_H
#define RIES_MACHINE_H
#include <stdint.h>
#include <stddef.h>

/* Include after ries_val is selected. Rust copies these bytes without
   interpreting or initializing long-double ABI padding. */
union ries_raw { _Alignas(16) unsigned char bytes[16]; ries_val v; double d; };
struct ries_operand { union ries_raw value; double dx; int16_t tag; };
struct ries_position { uint16_t top, depth; };
struct ries_stack {
  struct ries_operand *values;
  struct ries_position *history;
  size_t action_len, capacity, max_saved, max_actions;
  void (*trace)(unsigned char, size_t, size_t, size_t, const struct ries_operand *);
};
/* Constants are phi, e, pi, trig scale, trig magnitude limit, sin clip, -1/e, digits 1..9, significance threshold, its inverse, exp limit. */
struct ries_machine {
  union ries_raw constants[19];
  const void *x;
  const int16_t *x_tag;
  int16_t tags[3], exp_restrict, trig_restrict;
  uint8_t default_scale, format;
  size_t native_bytes;
  int (*math)(int, const union ries_raw *, const union ries_raw *, union ries_raw *);
  int (*angle_slope)(const union ries_raw *, const union ries_raw *, double, double, double *);
  void (*trace)(unsigned char, int, const struct ries_operand *, const struct ries_operand *, const struct ries_operand *);
};
void ries_format_native(const struct ries_machine *, char *, int, unsigned char, int, const union ries_raw *);
/* Before initialization, constants[3..6] hold scale, cycles, sin clip and -1/e. */
int16_t ries_init_constants(struct ries_machine *, const union ries_raw *, int16_t, double);
struct ries_checks {
  union ries_raw min, max;
  double overflow, vanished;
  int16_t restriction, canon, find, side;
  const int16_t *limits;
  const unsigned char *debug;
  long *exec_calls, *cv_calls;
  void (*prune)(int, const uint8_t *, const struct ries_operand *);
  void (*visit)(uint8_t *, int16_t, int16_t, const struct ries_operand *, int);
};
struct ries_evaluation {
  const struct ries_machine *machine;
  struct ries_stack *stack;
  const uint8_t *effects;
  size_t max_length;
  void (*trace)(const uint8_t *, size_t, const struct ries_operand *, int16_t);
};
int16_t ries_eval(struct ries_evaluation *, const uint8_t *, struct ries_operand *, int16_t *);
int16_t ries_refine(struct ries_evaluation *, uint8_t *, uint8_t *, struct ries_operand *,
                    int, int, int, void (*)(const union ries_raw *, int));
#endif
