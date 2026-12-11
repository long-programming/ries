#ifndef RIES_FORMS_H
#define RIES_FORMS_H
#include <stdint.h>

struct form_search {
    int16_t low, high, using_x, min_symbol, limit, weight[3][2];
    uint8_t unary, binary, trace;
};
typedef void (*ries_visit_form)(const struct form_search *, const uint8_t *,
                                const int16_t *, int16_t, int16_t, int16_t);
double ries_forms(const struct form_search *, ries_visit_form);
#endif
