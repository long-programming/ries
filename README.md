# RIES

RIES searches for equations whose solutions are close to a number you supply. For example, given `1.25331413731550025`, it finds `x = sqrt(pi/2)`.

This is a Rust port of [Robert P. Munafo’s RIES](https://www.mrob.com/pub/ries/index.html). It checks each reported match with at least 256 bits of MPFR precision, searches a wider neighborhood for closer solutions and adds the Lambert W function.

## Quick start

On Linux, install Rust, Cargo, Make and a C toolchain. The first build also compiles GMP and MPFR, which can take a few minutes. Run these commands from the repository root.

```sh
make
./ries -p -s -l1 1.25331413731550025
```

The last match gives the closest solution found at this level.

```text
     x = sqrt(pi/2)                              for x = T + 1.20788e-18 {63}
```

`T` is the decimal you entered. The solution is about `1.21 × 10⁻¹⁸` above it. The number in braces is the expression’s complexity score. A small error is evidence for a conjecture. Proving an identity takes a separate argument.

## Adjust the search

| Option | Effect |
| --- | --- |
| `-p` | Skip your profile. Put this first for reproducible examples. |
| `-s` | Try to isolate `x` in each equation. |
| `-l1`, `-l2`, `-l3` | Set the search level. The default is 2. Each extra level quadruples the work budget. |
| `-n1` | Stop after the first verified match. |
| `-S` | List the available symbols. |
| `-EW` | Include the principal real branch of Lambert W in the search. |

To search using just `x`, `2` and Lambert W, run the first command below. It finds `x = W(2)`, the solution of `x exp(x) = 2`. The second command evaluates the same expression in postfix notation.

```sh
./ries -p -Sx2W -n1 0.85260550201372549
./ries -p --eval-expression 2W
```

For more search options, see the [upstream manual](https://www.mrob.com/pub/ries/index.html).

## Precision

The default build uses extended precision. On x86-64 Linux with glibc it uses x87 arithmetic. Other platforms use MPFR for extended arithmetic, which can be slower. Extended and double precision use the same high-precision match check. Run `./ries --version` to see the active precision.

To repeat the first example in double precision, use Cargo.

```sh
cargo run --release -p ries --features double -- -p -s -l1 1.25331413731550025
```

With `--match-all-digits`, trailing zeros matter. For example, `.120` specifies a target interval ten times narrower than `.12`.

## Development

Run `make test` to build and test both precision modes. The [harness guide](harness/README.md) covers benchmarks, [comparisons with the original C release](harness/README.md#seeded-search-comparisons) and known differences. The [original C source](https://github.com/long-programming/ries/blob/a50fa1f54ca10c760554b9f31499bb33da8baac0/ries.c) is preserved in the first commit.

## License

RIES is copyright © 2000–2026 Robert P. Munafo and is distributed under the [GNU General Public License, version 3 or later](COPYING).
