# RIES

RIES searches for equations whose solutions approximate a given number. This repository is for developing improvements to Robert P. Munafo’s RIES and comparing them with his May 6, 2026 release. The first commit preserves the upstream C source. [Upstream project and manual](https://www.mrob.com/pub/ries/index.html) · [Original source](https://www.mrob.com/pub/ries/src/ries.c.txt)

## Build and run

On Linux, build with Make, a C compiler, and the system math library.

```sh
make
./ries -s -l1 1.25331413731550025
```

The example searches at level 1 and asks RIES to isolate `x` where possible. Among the candidates, look for `x = sqrt(pi/2)`. Each result reports how far its solution lies from the supplied decimal. An exact identity requires a separate mathematical argument.

The build requests `long double` precision where available. Run `./ries --version` to see the precision on your system. On Linux, this release can exit with status 242 when it stops after reaching its match threshold.

## Test and benchmark

Run `make test` for the Rust regression suite. It builds both C precision modes and checks search results with MPFR. To record three trials of each benchmark on Linux, run `make -s bench > results.csv`. Set `REPEATS` to change the trial count.

The harness guide includes prerequisites, instructions for testing another executable, and the five known issues you can run individually. [Harness guide and baseline](harness/README.md)

## License

RIES is copyright Robert P. Munafo and is distributed under the GNU General Public License, version 3 or later. [License text](COPYING)
