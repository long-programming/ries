#ifndef RIES_REPORT_H
#define RIES_REPORT_H
#include <stdint.h>
#include <stddef.h>

typedef void (*ries_output)(const uint8_t *, size_t);
struct ries_match_row {
    const char *lhs, *rhs, *equals, *root;
    double delta, ratio;
    int digits, width, relative, wide, favor_rhs, complexity;
};
void ries_print_match(const struct ries_match_row *, ries_output);
#endif
