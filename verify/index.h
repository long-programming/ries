#ifndef RIES_INDEX_H
#define RIES_INDEX_H

#include <stddef.h>

struct expr;
struct ries_index;
#define RIES_INDEX_NEAR 2
struct ries_neighbors {
  struct expr *near[2 * RIES_INDEX_NEAR];
  struct expr *stored;
  size_t reserved;
};
struct ries_index *ries_index_new(int (*compare)(struct expr *, struct expr *), size_t stride, size_t alignment,
                                  size_t block_bytes, size_t limit, size_t *bytes);
/* 1 = inserted, 0 = duplicate (near[0]), -1 = allocation failed,
   -2 = reservation would exceed the available search budget. On insertion
   the two halves of near contain lower and higher neighbors, nearest first. */
int ries_index_insert(struct ries_index *, double hint, struct expr *, size_t used,
                      size_t available, struct ries_neighbors *);
unsigned int ries_index_visit(const struct ries_index *, void (*visit)(struct expr *, size_t));
void ries_index_free(struct ries_index *);

#endif
