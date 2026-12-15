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

## Integer relations and polynomial candidates

`make ries-recognize` builds the optional Rust CLI. The same operations are available from Rust through [ries::recognize](../src/recognize.rs). The solver uses 512-bit MPFR independently of the normal search precision. It takes input from catalog names, [basis names](../src/recognize.rs) or signed fixed-point decimals with 30–100 fractional places and absolute value in [10⁻⁸, 10⁴). Supply only digits you trust. Appending zeros changes the stated uncertainty.

* **PSLQ** searches two to nine inputs for an integer linear combination close to zero. The first term must participate. Include `1` to allow an integer offset. The solver follows the [real PSLQ algorithm](https://www.davidhbailey.com/dhbpapers/pslq-comp-alg.pdf), retaining the integer transformation with checked arithmetic. It can stop at a relation among other terms, the norm cutoff, a numerical or integer limit, or 2,000 iterations. If a basis contains a known dependency, remove a redundant term and retry. Each vector yields at most one candidate.
* **Algebraic recognition** applies PSLQ to 1, x, …, xᵈ in increasing degree through `--degree` (default and maximum 8). The primitive polynomial must change sign between the input minus and plus one unit of its last supported place. Both searches use `--height` for the largest absolute coefficient (default 64, maximum 10,000). The search can miss roots and does not guarantee a minimal polynomial.
* **Catalog mode** tries polynomials on 213 catalog inputs. It also runs PSLQ against [four fixed bases](../src/bin/ries-recognize.rs) and checks three-term sums across the catalog and 14 basis values. Sorting positive multiples lets the search look up each sum without trying every third operand. `--triple-height` limits each multiplier (default 12, maximum 32). The index uses a wide binary64 window and filters out rationally proportional pairs within this bound. Only the full-precision check can accept a match. The automated linear search retains equations with at least three participating terms.

Screening uses at most 42 fractional places and holds back at least 12. For a linear combination, the acceptance budget is the sum of each absolute coefficient times the corresponding input unit. For a polynomial the reported budget is the larger absolute change from the center to either endpoint. These tests assume the source precision. They cannot check whether the original source digits are correct. A search with no matches gives no evidence of transcendence or independence.

### Nonlinear discovery

```sh
./ries-recognize --nonlinear
./ries-recognize --nonlinear --focus deadline --height 10000 --triple-height 32
./ries-recognize --pslq 'deadline,beta,bzero,beta*bzero,beta/bzero,bzero/beta,1'
./ries-recognize --pslq 'ln(dimer_growth),catalan/pi'
```

A term can use one operation on positive atomic inputs. The syntax is `x^2`, `x^3`, `1/x`, `sqrt(x)`, `ln(x)`, `exp(x)`, `W(x)` (principal Lambert W), `gamma(x)` (Euler’s gamma function), `exp2inv(x)` (2 raised to 1/x), `x*y` or `x/y`. Products and quotients require distinct non-unit operands. Quote expressions in the shell. Keep related basis terms out of the same PSLQ vector unless testing the dependency itself.

The automated scan uses the catalog and nine primitive basis terms, omitting precomputed powers and products. It tries the following families.

* A sorted index of small multiples finds proportional matches between a raw input and a transform, sums of three terms with distinct parents, and products of two inputs proportional to a third term. Sums must include a transform and, on a full scan, a raw input. The index uses `--triple-height`. It drops transforms proportional to raw inputs after the direct check, including aliases such as W(e) = 1. Sums skip proportional pairs.
* PSLQ tries `x,y,x*y,x^2,y^2,1` on pairs of non-unit inputs. Both variables and a nonlinear term must participate. The search suppresses pairs with a detected linear relation. Use `--height` for PSLQ.
* A focused run requires the chosen input in each result and also tries sums anchored on its transforms. It tests quadratics involving the focus. For each other pair it tries `focus,x,y,x*y,x/y,y/x,1` and requires a product or quotient. Focusing on either `deadline` or `bstar` removes its known affine counterpart. The Rust callback can receive equivalent rows from different search paths. The CLI coalesces normalized equations.

Each operation is evaluated separately on the prefixes and on the full decimals. The uncertainty estimate rounds the maximum endpoint change up to a decimal unit, capped at the precision of the least precise input. Gamma intervals crossing its minimum are excluded. The scan skips unsupported unary arguments (including exp or gamma above 12 and exp2inv below 1/32), tiny or large outputs and results with fewer than 25 supported decimal places. The binary64 index, bounded PSLQ and alias filtering can miss relations. The residual check is a numerical test, even when it returns zero.

```sh
python3 tools/discover.py recognize nonlinear.sqlite --nonlinear
python3 tools/discover.py identities nonlinear.sqlite --name gauss
python3 tools/check_transforms.py nonlinear.sqlite > replay.tsv
```

The archive stores each derived term with its parent names in `source` after `derived:`. The name filter includes parents. The optional replay requires mpmath. It recomputes terms from the archived parent decimals at 170 digits, checks endpoint changes, and checks each equation against its recorded precision budget. Use `--study ID` to select an earlier study. Source digits and mathematical identities still require independent review.

### Affine deadline geometry

```sh
./ries-recognize --geometry deadline --height 10000
./ries-recognize --pslq 'deadline,corner(deadline),tau(deadline),1'
python3 tools/discover.py recognize geometry.sqlite --geometry 1.500000000000000000000000000000
python3 tools/check_transforms.py geometry.sqlite
```

Use a catalog or basis name or a fixed-point decimal for a slope C strictly between 1 and 2. The scan tries polynomial recognition on C and each of eleven derived values. It also tries PSLQ with C, every pair of derived values and 1, requiring C and at least one geometric term to participate. Use `--tsv` to inspect the values even when the search finds no equation. A control at C = 3/2 recovers U³ − 2U² + U − 4 = 0 from the endpoint equation. The library exposes `ries::recognize::geometry`.

The [boundary parametrization](https://github.com/long-mathematics/deterministic-von-neumann-fair-extractor/blob/1a37f266e3d2272502b0769c2da10c5fd6b0e30f/notes/entropy-and-capacity.md) gives A = 2^(1/C) and (U − 1) U^(C − 1) = 2. The cross-ratio suggests a family of elliptic tests. It does not establish that the domain is an elliptic quadrilateral.

| Term on C | Definition |
| --- | --- |
| `extent` | U, the largest boundary sum of branch moduli |
| `corner`, `alpha` | θ = atan(C √(A² − 1))/π and 1/(2 − 2θ) |
| `cross` | m = (1 − U⁻²)(1 − A⁻²) |
| `Kpi`, `Epi` | Complete elliptic integrals K(m)/π and E(m)/π, using parameter m |
| `Kcpi`, `Ecpi` | The same integrals at 1 − m |
| `tau`, `nome` | Positive ratio T = K(1 − m)/K(m) and exp(−πT) |
| `klein` | j(iT)/1728 = 4(1 − p)³/(27p²), with p = m(1 − m) |

The Rust implementation uses [arithmetic-geometric means](https://dlmf.nist.gov/19.8) for the periods. The independent replay uses mpmath, including its nome and Klein functions. As with other transforms, endpoint changes give numerical sensitivity estimates. This command assumes the input digits and does not certify a capacity threshold.

### Archive and cross-check

```sh
python3 tools/discover.py recognize results.sqlite --degree 8 --height 512 --triple-height 16
python3 tools/discover.py identities results.sqlite --study 1 --name plastic
python3 tools/discover.py recognize results.sqlite --pslq deadline,bstar,1
python3 tools/discover.py recognize results.sqlite --algebraic plastic
```

Each study stores its own options, executable digest and fingerprint in `studies`. Run identical commands to reuse an ID. A study can share a database with the pair runs. It uses the catalog embedded in the current recognizer. Study numbers are separate from pair run IDs. `identities` shows the latest study by default.

The [Ramanujan Library](https://proceedings.iclr.cc/paper_files/paper/2025/hash/6782c18960808848174cfe60742b415a-Abstract-Conference.html) represents a relation by linking all participating constants. Here the `terms` table connects each `identities` row to its `study_values` through names, integer coefficients and powers. A linear term has power 1. A polynomial includes every coefficient starting at power 0. `study_values` stores decimals, fractional places and either a source URL, a RIES postfix expression for basis values, or `user`.

Before committing, Python replays each relation using exact rational arithmetic on those finite decimals. It checks the linear budget or the strict polynomial sign change. Exact elimination gives priority to fewer terms and smaller coefficient sums. A `dependent row` is a linear combination of earlier `basis row` coefficient vectors within the study. This classification says nothing about the algebraic independence of the constants themselves.

For optional independent polynomial checks, run `sage -python tools/check_polynomials.py results.sqlite --study 1` with SageMath (tested with 10.9). It counts distinct real roots inside each rational bracket by Sturm's theorem and tests irreducibility over the rationals. Neither result certifies the source value. The database and the ordinary search require no SageMath installation.
