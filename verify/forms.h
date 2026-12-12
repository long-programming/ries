#ifndef RIES_FORMS_H
#define RIES_FORMS_H
#include <stdint.h>

struct ries_side {
    int16_t high, done;
    long inserted;
    double generated, pruned;
};
struct ries_search { struct ries_side rhs, lhs; double total; };
#endif
