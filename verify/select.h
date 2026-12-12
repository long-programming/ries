#ifndef RIES_SELECT_H
#define RIES_SELECT_H
#include <stdint.h>
#include <stddef.h>

#define MAX_SYMBOL_WEIGHT 100

/* Bit i is the ith symbol in the native registration order for one stack effect. */
struct ries_op { uint8_t sym; int16_t weight, limit; uint32_t rules; };
struct ries_symbol_filter {
    uint32_t through[MAX_SYMBOL_WEIGHT + 2], excluded[32], all, x, disabled;
    struct ries_op ops[32];
};
void ries_filter_add(struct ries_symbol_filter *, uint32_t bit, uint8_t symbol,
                     int16_t weight, int16_t limit, uint32_t rules);
void ries_pruning_rules(const int16_t allowed[256], int16_t limit, int radians,
                        int trace, uint32_t masks[256]);
struct ries_walk {
    const uint8_t *shape;
    const int16_t *arg1, *min_remaining, *max_remaining;
    int16_t len, low, high, lhs;
    uint8_t trace;
};
struct ries_stack;
struct ries_machine;
double ries_expand(const struct ries_walk *, const struct ries_symbol_filter groups[3],
                   uint8_t *scratch, size_t capacity, double *pruned, void *context,
                   int16_t (*visit)(void *, uint8_t *, int16_t, int16_t, const int16_t *, int16_t),
                   const struct ries_machine *, struct ries_stack *);
#endif
