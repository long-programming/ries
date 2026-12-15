# Optional numerical constants

The catalog mixes research targets and familiar reference values. Inclusion makes no claim about whether a closed form is known. The notion depends on the allowed functions. All constants have weight 18 and an unclassified numeric type. Use `--list-constants` for the actual decimal, its source precision and the single-character code used in postfix expressions or symbol restrictions. For example, `./ries -p --constants deadline --eval-expression D` evaluates the deadline slope.

| Names | Source and precision |
| --- | --- |
| `bstar`, `deadline`, `beta`, `bzero` | [Certified capacity thresholds](https://github.com/long-mathematics/deterministic-von-neumann-fair-extractor/blob/875aa01f933330717de2642ee76e8ccba36b57d4/notes/verified-constants.md). Midpoints of strict intervals of width 10⁻⁴⁰ (10⁻³⁵ for β). The last 5 in each midpoint is an extra digit used to center the interval. The optimal deadline slope is 1 + b★ by definition. |
| `feigenbaum`, `golomb` | Feigenbaum δ and the Golomb–Dickman constant. The first 80 fractional digits come from the OEIS Foundation's [A006890](https://oeis.org/A006890) and [A084945](https://oeis.org/A084945) digit files. See [OEIS terms](https://oeis.org/wiki/Welcome#Reuse_of_OEIS_materials). |
| `euler_gamma`, `catalan`, `apery`, `khinchin`, `glaisher`, `mertens`, `twinprime` | [mpmath constants](https://mpmath.org/doc/current/functions/constants.html), including ζ(3), the Meissel–Mertens constant and the twin prime constant. The first 80 fractional digits must agree at 110 and 150 decimal places. |

## Rebuilding the core set

From the repository root, use Python 3.10 or later, curl and mpmath (tested with 1.4.1). This maintenance step needs internet access. The normal build and tests never fetch catalog data.

```sh
python3 tools/refresh_constants.py --check
python3 tools/refresh_constants.py
git diff -- verify/constants.in
make test
```

The first command checks the snapshot without writing. The second regenerates it after checking interval widths, digit indices and prefixes, precision agreement and duplicates. Review changes to the public sources and the resulting diff before committing. The extractor note is pinned so future changes to its table need a deliberate revision update.

## Expanding the catalog

The [additional data](../verify/oeis.in) and [source manifest](oeis.txt) are adapted from [The On-Line Encyclopedia of Integer Sequences](https://github.com/oeis/oeisdata/tree/7d95608e7c94f8570f34ba7b8b77a32e1aad2c60), © The OEIS Foundation Inc. and contributors, distributed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). This attribution and license apply to the adapted OEIS data, including when exported to a database. Each row links to the original entry and credits. We selected entries, gave them short names, positioned the decimal point and truncated the digits to at most 80 fractional places. The program code remains under GPL-3.0-or-later.

Use Python 3.10+, GNU tar and curl. The importer checks the SHA-256 digest of a pinned bulk download (about 201 MiB). Pass `--archive PATH` to reuse that tar.gz offline.

```sh
python3 tools/oeis.py --check
python3 tools/oeis.py --suggest > suggestions.txt
```

Suggestions are decimal expansions with “constant” in the title. Check the definition, sign, offset, units, conditional assumptions and digit quality. The OEIS `cons` keyword alone says nothing about a closed form or the accuracy of the last digit. Add reviewed IDs, names and expected prefixes to [oeis.txt](oeis.txt), run `python3 tools/oeis.py`, review the diff and run `make test`. To advance the snapshot, update the revision and digest in [oeis.py](oeis.py) and the attribution link here.

Only nonnegative decimal digit sequences with first offset 0 or 1 and at least 60 fractional digits qualify. The script rejects malformed terms, unsupported flags, changed prefixes, missing IDs, duplicate names and collisions at 14 decimal places. A prefix anchors the decimal position and identity of the entry. It does not independently certify the digits. Names starting with `neg_` use a positive magnitude where the source describes a negation. `bloch_conjecture` is a proposed value.

## Symbols and screening

`--constants all` preserves the 13 original codes. A dash in the listing means a search-local symbol. Up to six distinct additional names get `V N R X O @` in selection order. For example, `./ries -p --constants omega,artin --eval-expression N` evaluates Artin's constant. The 32-operand limit includes the 13 built-in operands. Pair searches use one extra input at a time and can take any subset or `--constants catalog`.

The listing's form column marks reviewed elementary and Lambert W references. `unassessed` means the catalog makes no claim. [Families](../verify/families.txt) group entries with a documented dependency or a common representation. For example, [A143233](https://oeis.org/A143233) is Catalan's constant divided by π, and [A097469](https://oeis.org/A097469) is its exponential. The elementary group includes constants reducible to the built-in functions and π. A family label concerns the pair. Each printed expression still requires proof.

`--relations-tsv` emits the target, input, display formula, postfix formula with `x` denoting the input, right-hand complexity, accepted decimal places, approximate absolute residual and class. The final line contains `#`, the number of ordered pairs and the row count. The check uses 384-bit MPFR, holding back target digits after place 14. The formula must also change by more than the tolerance when the input increases by 10⁻¹⁰. This heuristic can miss flat functions and domain boundaries. A displayed zero residual is limited by the precision of the calculation.

## Reviewing evidence

```sh
python3 tools/discover.py runs results.sqlite
python3 tools/discover.py list results.sqlite --run 1 --all
python3 tools/discover.py list results.sqlite --name omega
```

A scan checks that both release binaries expose the same catalog, runs both screens and commits the results in one SQLite transaction. Identical reruns reuse a run ID, including when the worker count changes. Changed levels, binaries, digits or results get new IDs. Both modes share the MPFR evaluator and input data, so agreement tests screening consistency.

The `runs` table records UTC time, level, directed pair count, binary hashes and a content fingerprint. `constants` captures finite inputs, places, sources and form labels. `evidence` keeps every reported direction and mode separately. The `equations` view groups common inverse formulas on positive inputs, such as a reciprocal, a square and square root, or adding and subtracting one. More complicated equivalents may remain separate. The default list shows candidates, prioritizing agreement between modes, more supported places and lower weight. Inspect both sources and confirm with independent digits before treating a match as a research lead.

For an independent numerical check, install mpmath (tested with 1.4.1) and run `python3 tools/audit.py results.sqlite > audit.tsv`. This replays the latest run's postfix expressions at 140 decimal digits. It samples the input at its stored value and one unit of its last supported place to either side, adds one target unit to the largest sampled error, and exits unsuccessfully if any result exceeds its threshold. The samples give a sensitivity check. They cannot bound errors between samples or validate source digits.

To record a review, use `python3 tools/discover.py review results.sqlite omega inverse_omega 'Reciprocal by definition, OEIS A030797'`. This saves or replaces a note for both directions of the pair in the latest run. Use `--run ID` for an earlier run. Reviewed pairs leave the default queue and remain available through `list --all` and `list --name`. A review never changes the original evidence or suppresses a match in a different run.
