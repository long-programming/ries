#ifndef RIES_SELECT_H
#define RIES_SELECT_H
#include <stdint.h>
#include <stddef.h>

#define MAX_SYMBOL_WEIGHT 100

/* Bit i is the ith symbol in the native registration order for one stack effect. */
struct ries_symbol_filter {
    uint32_t through[MAX_SYMBOL_WEIGHT + 2], excluded[32], all, x;
};
struct ries_selection {
    uint32_t eligible, heavy, light, forbidden;
};
void ries_filter_add(struct ries_symbol_filter *, uint32_t bit, uint8_t symbol,
                     int16_t weight, uint32_t rules);
struct ries_selection ries_select(const struct ries_symbol_filter *, int low, int high,
                                  uint32_t attrs, uint32_t exhausted, int first_lhs);
void ries_pruning_rules(const int16_t allowed[256], int16_t limit, int radians,
                        int trace, uint32_t masks[256]);
uint32_t ries_prefix_attrs(const uint8_t *shape, const uint8_t *expr, size_t len,
                           int16_t arg1, int rhs, int trace);
#endif
