# RIES

RIES searches for equations whose solutions approximate a given number. This repository is for developing improvements to Robert P. Munafo’s RIES and comparing them with his May 6, 2026 release. The first commit preserves the upstream C source. [Upstream project and manual](https://www.mrob.com/pub/ries/index.html) · [Original source](https://www.mrob.com/pub/ries/src/ries.c.txt)

## Build and run

On Linux, build with Make, a C compiler, Rust and Cargo. Cargo builds the Rust command-line executable, the native search engine, and the locked GMP and MPFR dependencies. You can also run it directly with `cargo run --release -p ries -- <arguments>`. Add `--features double` before `--` to select double precision.

```sh
make
./ries -s -l1 1.25331413731550025
```

The example searches at level 1 and asks RIES to isolate `x` where possible. Among the candidates, look for `x = sqrt(pi/2)`. Each result reports how far its solution lies from the supplied decimal. An exact identity requires a separate mathematical argument.

Targets accept an optional sign, a period or comma decimal point, and an optional signed exponent. Quote a target containing spaces. RIES validates the full argument and preserves trailing decimal zeros when interpreting `--match-all-digits`. For example, `+.12` and `1.2e-1` specify the same interval, while `.120` specifies a tenfold narrower one.

The C search requests `long double` precision where available. Before a match is reported, the Rust verifier checks the displayed equation against the supplied decimal with at least 256 bits of MPFR precision. A simpler form at the same verified distance can be shown separately. Only verified matches count toward a match limit. Run `./ries --version` to see the precision on your system. A completed search returns status 0, including when it reaches a requested match limit.

## Test and benchmark

Run `make test` for the Rust regression suite. It builds both C precision modes and checks search results with MPFR. To record three trials of each benchmark on Linux, run `make -s bench > results.csv`. Set `REPEATS` to change the trial count.

The harness guide includes prerequisites, instructions for testing another executable, and the regression cases from the original C baseline. [Harness guide and baseline](harness/README.md)

## Source size during the Rust port

For a refactor, compare the production component being replaced with its replacement in physical source lines and bytes. Report new capabilities and test code separately, and count moved code once. A twofold increase for the same behavior calls for revisiting the design. Component and full-solver measurements accompany each port. [Gaussian verifier profile](harness/README.md#gaussian-verifier-profile) · [Expression index](harness/README.md#index-source-size) · [Decimal parser](harness/README.md#decimal-target-parser) · [Candidate verification](harness/README.md#candidate-verification)

## License

RIES is copyright Robert P. Munafo and is distributed under the GNU General Public License, version 3 or later. [License text](COPYING)
