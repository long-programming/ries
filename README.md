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
| `--threads 4` | Use up to four threads, including the thread that checks matches. The default is one. |
| `-n1` | Stop after the first verified match. |
| `-S` | List the available symbols. |
| `-EW` | Include the principal real branch of Lambert W in the search. |

To search using just `x`, `2` and Lambert W, run the first command below. It finds `x = W(2)`, the solution of `x exp(x) = 2`. The second command evaluates the same expression in postfix notation.

```sh
./ries -p -Sx2W -n1 0.85260550201372549
./ries -p --eval-expression 2W
```

For more search options, see the [upstream manual](https://www.mrob.com/pub/ries/index.html).

## Parallel search

For a deeper search, start with four threads.

```sh
./ries -p --threads 4 -l4 2.50631415926535897932
```

RIES generates expressions in parallel. In large searches, workers also look up likely index pages. The coordinator checks each page and processes matches in the same order as a single-threaded run. This preserves the sequence of matches, including ties and early stops. Short searches, debug traces and `--find-expression` run serially. The thread budget is 1–64. The memory limit covers the index and equation history. Worker stacks, arithmetic caches and bounded queues use additional memory. An explicit memory limit disables the optional parallel index directory.

## Search with additional constants

The optional catalog is **off by default**. Choose names from 13 [core constants](verify/constants.in) and 200 [OEIS entries](verify/oeis.in). Ordinary searches accept the core set (`--constants all`) plus up to six additional entries at a time. The build and search use local data.

```sh
./ries -p --list-constants
./ries -p --constants bstar -s --one-sided -l-1 1.37752462975164
./ries -p --constants deadline,feigenbaum,catalan -l1 2.50631415926535897932
```

The second command finds `x = 1+bstar`. This is a known relation for the [optimal affine deadline](https://github.com/long-mathematics/deterministic-von-neumann-fair-extractor/blob/875aa01f933330717de2642ee76e8ccba36b57d4/notes/verified-constants.md). When looking for a formula for a particular constant, leave it and its known equivalents out of the selected names.

### Look for relationships between constants

```sh
./ries -p --relations --constants deadline,bstar
./ries -p --relations -l0 --threads 4
```

The first command checks the known relation in both directions. The second checks all 156 ordered pairs in the core set. To search all 45,156 pairs in the expanded catalog, run the following command.

```sh
./ries -p --relations --constants catalog --threads 8 -l2
```

RIES generates expressions once per input and compares each with all other targets. It labels the deadline control and [known families](verify/families.txt) separately. A candidate means that the pair needs review. The classification is incomplete.

### Archive and inspect a discovery run

Use Python 3.10+ with SQLite and both release binaries. The archive retains the actual input digits, sources, precision modes, formulas and residuals.

```sh
make ries harness/target/ries-double
python3 tools/discover.py scan results.sqlite -j 8 -l 2
python3 tools/discover.py list results.sqlite
python3 tools/discover.py list results.sqlite --name deadline
```

The first list shows candidates in the latest run and may be empty. Use `--all` to include known matches. A name filter also includes known matches.

RIES screens formulas that use the selected input and come within 10⁻⁸ of a target's first 14 fractional digits. It checks those formulas against the full decimal at 384-bit precision and prints the first passing formula per direction. It also perturbs the input to screen out expressions like `x/x`. The absolute error threshold is `10^-(min(source places, 70) - 3)` using the less precise source. The search level defaults to `-l-1` and ranges from `-l-4` to `-l5`. Each extra level roughly quadruples the work per pair.

These are numerical leads. A small residual can reflect rounding, a known dependency or a coincidence. The check uses finite input decimals and does not propagate uncertainty through a formula. A limited budget or numerical error large enough to miss the initial screening window can hide a relation.

[Catalog sources and refresh instructions](tools/README.md)

## Recognize integer relations and algebraic numbers

Build the optional Rust recognizer with `make ries-recognize`. It works directly from high-precision decimals and ignores CLI profiles.

```sh
./ries-recognize --algebraic plastic
./ries-recognize --pslq euler_1_4,euler_gamma,pi,ln2
./ries-recognize --pslq deadline,bstar,1
./ries-recognize --catalog
./ries-recognize --nonlinear --focus deadline
./ries-recognize --geometry deadline --height 10000
./ries-recognize --pslq 'du_bois_reymond_4,du_bois_reymond_2^2,du_bois_reymond_2,1'
```

The first command finds `x^3 - x - 1 = 0`. The second recovers the relation `8*euler_1_4 = pi + 2*ln2 + 2*euler_gamma`. Replace the first name with your own fixed-point decimal (30–100 places) to test a conjecture. Run `./ries-recognize --help` for available basis terms and limits.

Use [nonlinear discovery](tools/README.md#nonlinear-discovery) to search products, powers, logarithms and other functions. Omit `--focus` to scan the whole catalog. The last command above recovers an example directly from the [second](https://oeis.org/A062546) and [fourth](https://oeis.org/A207528) du Bois-Reymond constants, named D₂ and D₄ here. It finds 2D₄ = D₂² + 5D₂ − 1.

The [geometry scan](tools/README.md#affine-deadline-geometry) tests the slope together with its boundary parameters and elliptic integrals. Supply a decimal in place of `deadline` to use a different slope or a tighter enclosure.

To save a catalog scan and look up every relation involving a particular constant, use the same SQLite file as a pair search or start a new one.

```sh
python3 tools/discover.py recognize results.sqlite
python3 tools/discover.py identities results.sqlite --name deadline
```

The archive rechecks the stored decimals using exact fractions. A polynomial root in a decimal interval gives a candidate. Proving that it equals the intended number requires additional mathematics. See [search bounds, evidence and independent checks](tools/README.md#integer-relations-and-polynomial-candidates).

## Use RIES from Rust

Add the repository as a local dependency in your project's `Cargo.toml`. Adjust the path to your checkout.

```toml
[dependencies]
ries = { path = "../ries" }
```

Use `ries::search("3.688")` for the defaults, or configure a search like the example above. Pass the decimal as text so it reaches the verifier without rounding to `f64`.

```rust
use ries::{SearchError, SearchOptions};

fn main() -> Result<(), SearchError> {
    let options = SearchOptions {
        level: 1,
        threads: 4,
        solve_for_x: true,
        ..Default::default()
    };
    let result = options.search("1.25331413731550025")?;
    if let Some(best) = result.best() {
        println!("{}  (offset {:+.6e})", best.equation, best.offset);
    }
    Ok(())
}
```

Each call runs independently, without reading profiles or printing output. Set `precision` to `ries::Precision::Double` or `ries::Precision::Extended` per call. The result includes the stop reason, search statistics and an ordered list of matches. Check `result.stats.threads_used` for the peak thread count. Each match includes both sides in postfix notation, a readable equation, its complexity, and the MPFR root and signed offset. A search can finish with no matches or return partial results at a memory limit.

Run `cargo doc -p ries --no-deps --open` in this checkout for the API reference.

## Precision

The default build uses extended precision. On x86-64 Linux with glibc it uses x87 arithmetic. Other platforms use MPFR for extended arithmetic, which can be slower. Extended and double precision use the same high-precision match check. Run `./ries --version` to see the active precision.

To repeat the first example in double precision, use Cargo.

```sh
cargo run --release -p ries --features double -- -p -s -l1 1.25331413731550025
```

With `--match-all-digits`, trailing zeros matter. For example, `.120` specifies a target interval ten times narrower than `.12`.

## Development

Run `make test` to build and test both precision modes, including the Python 3.10+ archive tests. The [harness guide](harness/README.md) covers benchmarks, [comparisons with the original C release](harness/README.md#seeded-search-comparisons) and known differences. The [original C source](https://github.com/long-programming/ries/blob/a50fa1f54ca10c760554b9f31499bb33da8baac0/ries.c) is preserved in the first commit.

## License

RIES is copyright © 2000–2026 Robert P. Munafo and is distributed under the [GNU General Public License, version 3 or later](COPYING).
