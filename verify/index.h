#ifndef RIES_INDEX_H
#define RIES_INDEX_H

#include <stddef.h>
#include <stdint.h>

struct expr;
struct ries_index;
struct ries_matching {
  struct ries_evaluation eval;
  void *reports;
  uint64_t *comparisons;
  long *inserted;
  size_t derivative, symbols;
  double margin, vanished;
  int simplify;
  void (*reserve)(size_t);
  void (*print)(const union ries_raw *, int);
  void (*trace_eval)(const uint8_t *, size_t, const struct ries_operand *, int16_t);
  void (*full)(void);
  size_t budget;
};
struct ries_index *ries_index_new(int (*compare)(struct expr *, struct expr *), size_t stride, size_t alignment,
                                  size_t block_bytes, size_t limit, size_t *bytes);
/* Return 1 on insertion, 0 for a duplicate, -1 on allocation failure, or
   -2 if a search reservation would exceed the remaining memory budget. */
int ries_match_insert(struct ries_index *, struct ries_matching *, struct expr *,
                      size_t terminated_len, size_t available);
unsigned int ries_index_visit(const struct ries_index *, void (*visit)(struct expr *, size_t));
void ries_index_free(struct ries_index *);

#endif
