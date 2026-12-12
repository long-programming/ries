#ifndef RIES_INDEX_H
#define RIES_INDEX_H

#include <stddef.h>
#include <stdint.h>

struct ries_index;
struct ries_matching {
  struct ries_evaluation eval;
  void *reports;
  double margin, vanished;
  int simplify;
  void (*print)(const union ries_raw *, int);
  void (*trace_eval)(const uint8_t *, size_t, const struct ries_operand *, int16_t);
};
#endif
