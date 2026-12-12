#ifndef RIES_REPORT_H
#define RIES_REPORT_H
#include <stdint.h>
#include <stddef.h>

typedef void (*ries_output)(const uint8_t *, size_t);
struct ries_symbol_info {
    uint8_t effect;
    int16_t weight;
    const char *name, *description;
};
void ries_print_symbols(const struct ries_symbol_info symbols[256], ries_output);
void ries_print_help(ries_output);
void ries_print_version(const char *version, const char *precision, int nominal, int usable,
                        int max_len, const char *profile, void (*math_details)(void), ries_output);
const char *err_string(int16_t);
const char *tagname(int);
void ries_print_eval_step(const char *expression, const char *value, double dx, int tag,
                          int digits, int debug, ries_output);
void ries_eval_heading(const uint8_t *expression, const char *target, int digits, ries_output);
void ries_eval_result(const uint8_t *expression, const char *value, double dx, int tag,
                      int16_t error, int stack, int complexity, int digits, ries_output);
void ries_target_banner(const char *target, int digits, ries_output);
#endif
