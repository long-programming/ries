# Optional numerical constants

The catalog mixes research targets and familiar reference values. Inclusion makes no claim about whether a closed form is known. The notion depends on the allowed functions. All constants have weight 18 and an unclassified numeric type. Use `--list-constants` for the actual decimal, its source precision and the single-character code used in postfix expressions or symbol restrictions. For example, `./ries -p --constants deadline --eval-expression D` evaluates the deadline slope.

| Names | Source and precision |
| --- | --- |
| `bstar`, `deadline`, `beta`, `bzero` | [Certified capacity thresholds](https://github.com/long-mathematics/deterministic-von-neumann-fair-extractor/blob/875aa01f933330717de2642ee76e8ccba36b57d4/notes/verified-constants.md). Midpoints of strict intervals of width 10⁻⁴⁰ (10⁻³⁵ for β). The last 5 in each midpoint is an extra digit used to center the interval. The optimal deadline slope is 1 + b★ by definition. |
| `feigenbaum`, `golomb` | Feigenbaum δ and the Golomb–Dickman constant. The first 80 fractional digits come from the OEIS Foundation's [A006890](https://oeis.org/A006890) and [A084945](https://oeis.org/A084945) digit files. See [OEIS terms](https://oeis.org/wiki/Welcome#Reuse_of_OEIS_materials). |
| `euler_gamma`, `catalan`, `apery`, `khinchin`, `glaisher`, `mertens`, `twinprime` | [mpmath constants](https://mpmath.org/doc/current/functions/constants.html), including ζ(3), the Meissel–Mertens constant and the twin prime constant. The first 80 fractional digits must agree at 110 and 150 decimal places. |

## Rebuilding the data

From the repository root, use Python 3.10 or later, curl and mpmath (tested with 1.4.1). This maintenance step needs internet access. The normal build and tests never fetch catalog data.

```sh
python3 tools/refresh_constants.py --check
python3 tools/refresh_constants.py
git diff -- verify/constants.in
make test
```

The first command checks the snapshot without writing. The second regenerates it after checking interval widths, digit indices and prefixes, precision agreement and duplicates. Review changes to the public sources and the resulting diff before committing. The extractor note is pinned so future changes to its table need a deliberate revision update.

To extend the list, add a reviewed source in `entries()` with an unused uppercase symbol and at least 30 supported decimal places. Each input currently has one digit before the decimal point. The selector has room for 32 literal symbols including 13 built-ins. The CLI tests check registration and evaluation in both precision modes.
