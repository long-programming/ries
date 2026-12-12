#ifndef RIES_CLI_H
#define RIES_CLI_H
#include <stddef.h>

enum ries_option {
#include "cli-options.inc"
};
struct ries_command {
  enum ries_option option;
  char *spelling, *value;
  size_t count;
  char *const *words;
  int modifier;
  unsigned char separator;
  double number;
};

void ries_enable_debug(unsigned char flags[128], const char *text);

#endif
