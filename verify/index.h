#ifndef RIES_INDEX_H
#define RIES_INDEX_H

#include <stddef.h>
#include <stdint.h>

struct expr;
struct ries_index;
union ries_raw;
struct ries_verifier;
struct ries_machine;
struct ries_matching {
  const struct ries_machine *machine;
  struct ries_verifier *verifier;
  const double *best;
  uint64_t *comparisons;
  long *inserted;
  size_t derivative, symbols;
  double margin, vanished, minimum;
  int refine, trace_score, trace_match;
  void (*reserve)(size_t);
  int16_t (*refine_candidate)(uint8_t *, uint8_t *, union ries_raw *, double *);
  int (*report)(uint8_t *, uint8_t *, double, int);
};
struct ries_index *ries_index_new(int (*compare)(struct expr *, struct expr *), size_t stride, size_t alignment,
                                  size_t block_bytes, size_t limit, size_t *bytes);
/* Return 1 on insertion, 0 for a duplicate, -1 on allocation failure, or
   -2 if a search reservation would exceed the remaining memory budget. */
int ries_match_insert(struct ries_index *, const struct ries_matching *, struct expr *,
                      size_t terminated_len, size_t available);
unsigned int ries_index_visit(const struct ries_index *, void (*visit)(struct expr *, size_t));
void ries_index_free(struct ries_index *);

#endif
