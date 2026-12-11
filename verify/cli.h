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

struct ries_cli;
struct ries_cli *ries_cli_new(size_t count, char **argv);
int ries_cli_next(struct ries_cli *cli, struct ries_command *command);
void ries_cli_free(struct ries_cli *cli);
void ries_enable_debug(unsigned char flags[128], const char *text);

#endif
