#ifndef RIES_INDEX_H
#define RIES_INDEX_H

#include <stddef.h>
#include <stdint.h>

struct ries_index;
struct ries_matching {
  struct ries_evaluation eval;
  void *reports;
  uint64_t *comparisons;
  double margin, vanished;
  int simplify;
  void (*reserve)(size_t);
  void (*print)(const union ries_raw *, int);
  void (*trace_eval)(const uint8_t *, size_t, const struct ries_operand *, int16_t);
  void (*full)(void);
  size_t budget;
};
struct ries_index *ries_index_new(const struct ries_machine *, size_t max_len,
                                  size_t block_bytes, size_t limit, size_t *bytes);
unsigned int ries_index_visit(const struct ries_index *,
    void (*visit)(const union ries_raw *, double, const uint8_t *, size_t));
void ries_index_free(struct ries_index *);

#endif
