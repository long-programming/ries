#ifndef RIES_FORMS_H
#define RIES_FORMS_H
#include <stdint.h>

void ries_pruning_rules(const int16_t allowed[256], int16_t limit, int radians,
                        int trace, uint32_t masks[256]);
struct ries_side {
    int16_t high, done;
    long inserted;
    double generated, pruned;
};
struct ries_search { struct ries_side rhs, lhs; double total; };
#endif
