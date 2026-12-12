# RIES

RIES searches for equations whose solutions approximate a given number. This repository is for developing improvements to Robert P. Munafo’s RIES and comparing them with his May 6, 2026 release. The [original C source and design notes](https://github.com/long-programming/ries/blob/a50fa1f54ca10c760554b9f31499bb33da8baac0/ries.c) remain in the first commit. [Upstream project and manual](https://www.mrob.com/pub/ries/index.html) · [Original source](https://www.mrob.com/pub/ries/src/ries.c.txt)

## What changes in the Rust version?

- RIES checks proposed matches against the supplied decimal using at least 256 bits of MPFR precision. This is a numerical check. A mathematical identity still requires proof.
- The search checks two neighboring values on each side, which can recover closer matches. It accepts negative arguments to the exponential function and stops when a restricted search runs out of expressions.
- Malformed targets such as `12x` are rejected. Reaching a requested match count returns success.

For example, `./ries -p -s -l1 1.25331413731550025` prints this match on x86-64 Linux.

```text
     x = sqrt(pi/2)                              for x = T + 1.20788e-18 {63}
```

The offset measures the distance from the decimal you typed. The number in braces is the expression complexity.

## Build and run

The CLI, search engine and candidate verifier are written in Rust. On Linux, install Rust, Cargo, Make and a C toolchain for the GMP and MPFR dependencies. You can also run it directly with `cargo run --release -p ries -- <arguments>`. Add `--features double` before `--` to select double precision.

```sh
make
./ries -s -l1 1.25331413731550025
```

The example searches at level 1 and asks RIES to isolate `x` where possible. Among the candidates, look for `x = sqrt(pi/2)`. Each result reports how far its solution lies from the supplied decimal. An exact identity requires a separate mathematical argument.

Targets accept an optional sign, a period or comma decimal point, and an optional signed exponent. Quote a target containing spaces. RIES validates the full argument and preserves trailing decimal zeros when interpreting `--match-all-digits`. For example, `+.12` and `1.2e-1` specify the same interval, while `.120` specifies a tenfold narrower one.

The default search uses extended precision. On x86-64 Linux with glibc, Rust uses x87 arithmetic and the system math library. Other targets use MPFR for extended arithmetic, with a 64-bit or 113-bit significand. Software arithmetic can be much slower. The `double` build uses binary64 for the search. Both builds store derivatives as binary64.

Before a match is reported, the Rust verifier checks the displayed equation against the supplied decimal with at least 256 bits of MPFR precision. A simpler form at the same verified distance can be shown separately. Only verified matches count toward a match limit. Run `./ries --version` to see the precision on your system. A completed search returns status 0, including when it reaches a requested match limit.

The default limit is 21 symbols per expression. Set it at build time with `RIES_MAX_EXPRESSION_LENGTH=29 make`. The old `-DRIES_MAX_EXPRESSION_LENGTH=29` setting in `CPPFLAGS` also works.

## Lambert W

The postfix operator `W` computes the principal real solution of `w exp(w) = z` for `z >= -1/e`. Try `./ries -p --eval-expression 2W` to get approximately 0.8526055020137255. The derivative is 1 at zero and singular at the branch point.

Searches omit `W` by default. Add `-EW` to enable it, or include it in an explicit symbol set. For example, `./ries -p -Sx2W -n1 0.85260550201372549` finds `x = W(2)`. Evaluating this operator uses MPFR and can slow large searches.

## Test and benchmark

Run `make test` for the Rust regression suite. It builds both precision modes and checks search results with MPFR. To record three trials of each benchmark on Linux, run `make -s bench > results.csv`. Set `REPEATS` to change the trial count.

The harness guide includes prerequisites, instructions for testing another executable, and the regression cases from the original C baseline. [Harness guide and baseline](harness/README.md)

## Search state and safety

Each invocation owns its settings, symbols, verifier and expression index. Early stops return through the search so that Rust drops those resources. The settings, display and interpreter modules forbid unsafe code. Low-level code still uses `unsafe` for operations including argument parsing, C output, native arithmetic and packed index records.

## Source size

The Rust port at `e677af6` has 8,168 physical production lines (272,445 bytes), including the build script, the verifier and both extended arithmetic backends. The original C file had 12,589 lines (462,229 bytes), including a long historical header. Excluding comments and blank lines, the Rust port has about 7,613 lines compared with 6,669 in C. These counts exclude tests, the benchmark harness and third-party code.

For a refactor, compare the production component being replaced with its replacement in physical source lines and bytes. Report new capabilities and test code separately, and count moved code once. A twofold increase for the same behavior calls for revisiting the design. Component and full-solver measurements accompany each port. [Gaussian verifier profile](harness/README.md#gaussian-verifier-profile) · [Expression index](harness/README.md#index-source-size) · [Decimal parser](harness/README.md#decimal-target-parser) · [Candidate verification](harness/README.md#candidate-verification)

## License

RIES is copyright © 2000–2026 Robert P. Munafo and is distributed under the GNU General Public License, version 3 or later. [License text](COPYING)
