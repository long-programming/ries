#ifndef RIES_DISPLAY_H
#define RIES_DISPLAY_H
#include <stddef.h>
#include <stdint.h>

struct ries_display_symbols {
    uint8_t effects[256];
    const char *infix[256], *forth[256];
};
/* Return legend bits for atan with one or two displayed arguments. */
uint8_t ries_format_expression(const uint8_t *input, const struct ries_display_symbols *,
    int format, int explicit_multiply, char *output, size_t capacity,
    char *compact, size_t compact_capacity, void (*trace)(const uint8_t *, size_t),
    size_t trace_limit);
#endif
