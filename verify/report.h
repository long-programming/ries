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
struct ries_legend {
    const char *definitions[256];
    int atan1, atan2, radians;
    double trig_units; /* zero when no trig scale needs explaining */
};
struct ries_search_stats {
    int complexity[2];
    double pruned[2], generated[3], seconds;
    int64_t retained[2], memory_kib;
    uint64_t memory_bytes, verifications, comparisons;
};
void ries_print_summary(int exact_note, int roundoff_note, const struct ries_legend *,
                        const struct ries_search_stats *, ries_output);
void ries_print_progress(double generated, double seconds, ries_output);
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
void ries_search_exhausted(int lhs, int rhs, int max_len, int restricted, int anagram,
                           int default_margin, ries_output);
void ries_search_advice(double level, int next_level, int debug, int show, int matched,
                        int exact_exit, int narrow_distance, ries_output);
int ries_stop_message(int exact, int restriction, int exact_exit, int zero_distance, int close,
                      double best, int limit_reached, int64_t matches, ries_output);
#endif
