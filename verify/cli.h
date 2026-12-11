#ifndef RIES_CLI_H
#define RIES_CLI_H
#include <stddef.h>

struct ries_profile;
enum ries_option {
#include "cli-options.inc"
};
typedef void (*ries_apply_option)(enum ries_option, char *spelling, char *value,
                                  size_t count, char *const *words, int modifier);
void ries_parse_args(size_t count, char **argv, const char *default_profile,
                     struct ries_profile **profiles, ries_apply_option apply);

#endif
