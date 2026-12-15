# RIES test and benchmark harness

Run these commands from the repository root with Rust, Cargo, Make, and a C toolchain. Cargo builds the locked GMP and MPFR dependencies for the verifier. The Linux benchmark also uses GNU time at `/usr/bin/time`.

```sh
make test
make -s bench REPEATS=3 > results.csv
```

To compare a candidate executable with the reference build, set `RIES_BIN` to its absolute path. For the double-precision tests, `RIES_DOUBLE_BIN` selects the comparison binary. Both executables must support the RIES CLI and compact postfix output (`-F0`). Searches run with the C locale and a leading `-p` to disable the user's profile.

## Seeded search comparisons

The `parity` example runs 32 reproducible signed decimal targets with eight combinations of search level, restricted symbols, solving and canonicalization. It requires two executables with the same precision. It compares the ordered postfix pairs and the best absolute root error using the harness's MPFR iteration. Errors within 2⁻¹⁵⁰ count as tied. It prints failing commands and returns nonzero on a worse best error, an unsuccessful run or an unreadable result. As in the benchmark, a documented C early stop with status 242 is accepted only from the reference.

To check for changes in search output, save the previous release binaries, rebuild and use `--strict`. This requires equal output including search counters and memory totals, excluding elapsed time. The candidate defaults to `./ries`.

```sh
cargo build --locked --release -p ries-harness --example parity
target/release/examples/parity /path/to/previous/ries --strict
RIES_BIN="$PWD/harness/target/ries-double" target/release/examples/parity /path/to/previous/ries-double --strict
```

To compare with unmodified upstream on Linux, start from a clone containing the first commit.

```sh
dir=$(mktemp -d)
git show a50fa1f:ries.c > "$dir/ries.c"
cc -O2 -DRIES_WANT_LDBL "$dir/ries.c" -lm -o "$dir/c"
cc -O2 "$dir/ries.c" -lm -o "$dir/c-double"
target/release/examples/parity "$dir/c"
RIES_BIN="$PWD/harness/target/ries-double" target/release/examples/parity "$dir/c-double"
```

Add `--fuzz SEED TARGETS` to exercise signed decimals, scientific notation and values on either side of integers. Each target runs the original eight option sets and eight more covering one-sided searches, symbol restrictions, reweighting and canonicalization. Use `--strict` last when comparing equivalent builds. A search with an explicit no-solution message and a generation count is valid. Losing all matches fails the comparison.

```sh
for seed in 20261212 42; do
    target/release/examples/parity "$dir/c" --fuzz "$seed" 128
    RIES_BIN="$PWD/harness/target/ries-double" target/release/examples/parity "$dir/c-double" --fuzz "$seed" 128
done
```

### Search coverage and numerical checks

On x86-64 Linux the original matrix and these two seeds each passed against C `a50fa1f` and Rust `153368e` with the solver at `2437ac5`. Counts below compare best errors against C. A tie can include different equations.

| Mode | Searches | Tied best | Both empty | Rust closer | C closer |
| --- | ---: | ---: | ---: | ---: | ---: |
| Extended | 4,352 | 3,735 | 291 | 326 | 0 |
| Binary64 | 4,352 | 3,739 | 291 | 322 | 0 |

At `153368e`, C found closer matches in eight original cases per mode. Rust accepts negative exponential arguments, so it hit the dead-end limit one pass earlier for three negative targets at `-l-2`. The form generator was counting impossible left-hand shapes by assuming the first symbol could be any constant. Bounding it by the weight of `x` restores the missing pass without increasing the budget. This changes some dead-end counts and can extend searches.

Seed `20261212` also exposed a missed root of `1/(2-x) = exp(exp(pi))` near `1.999999999935`. Rounding the root near the pole amplified the residual. When the iteration converges but the residual is too large, the verifier retries once with 64 extra working bits and the original residual threshold. Both fixes have regression tests in `make test`.

The `default` case in new benchmark runs uses the deep target without a level override. This exercises the default level 2 with only the harness's `-p -F0` options. Earlier benchmark tables predate this case.

## Isolated index lookup

To measure just the ordered search on Linux, run the release solver with its optional benchmark enabled. Add `double,` before `ries-verify/bench-index` for binary64.

```sh
cargo build --locked --release -p ries --features ries-verify/bench-index
target/release/ries -p -F0 1.25331413731550025 -s -l1
target/release/ries -p -F0 2.50631415926535897932 -l4
```

Standard error reports `lookup,phase,count,total_ns`. The hit and miss timers surround the lookup on the growing index. They include per-query clock overhead and exclude insertion, splits, neighbor matching and verification. For the live mean, divide the sum of the two times by the sum of their counts. The replay timer covers a separate read-only pass over the completed index, including loading the keys and computing their hints. It uses the original query order and native precision, repeats short traces to at least 100,000 probes, and checks every key is present. Former misses are now hits. Trace storage needs 16 bytes per successful probe before vector capacity overhead, outside the solver memory limit. Use normal builds to measure whole searches.

[Lookup trials](baselines/2026-12-12-lookup.csv) compare the original traversal with timing enabled (`405d4a0`) against `ce91d52`. We alternated build order across pairs on a Ryzen 9 5950X running Linux. The repeat used logical CPUs 1 and 9 for extended and binary64 while other trials ran on separate cores. Each entry shows the median ns per lookup across trials. Percentages are median changes within pairs.

| Mode | Case | Pairs | Live before → after | Live change | Replay before → after | Replay change |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Extended | Gaussian | 16 | 86.6 → 77.8 | −10.4% | 55.6 → 44.5 | −20.2% |
| Extended | Deep | 4 | 256.7 → 218.2 | −13.3% | 250.6 → 184.5 | −29.8% |
| Binary64 | Gaussian | 16 | 38.0 → 38.4 | +1.4% | 12.0 → 13.7 | +13.5% |
| Binary64 | Deep | 4 | 246.1 → 216.1 | −7.9% | 220.4 → 163.6 | −25.8% |

The shortcut uses a 128 KiB directory once the tree reaches three levels. Each entry covers a range of binary32 hints. Only ranges wholly inside one branch skip the upper pages. Any range containing a separator falls back to the root. Ties still use the native key. Binary64 Gaussian has just 201 probes and never builds the directory. Its repeated tiny replay got slower. Memory-limited searches skip the directory as well.

A separate diagnostic build compared the returned expression pointer or insertion position with a root traversal on every live probe. All agreed. On extended deep, the 5,741,537 hits and 2,684,343 misses visited 21,984,216 pages instead of 40,372,034. On binary64 deep, 8,426,453 probes visited 21,822,947 pages instead of 40,385,405.

[Whole-search trials](baselines/2026-12-12-lookup-search.csv) use uninstrumented releases at `6be8f06` and `ce91d52`. We ran one solver at a time on CPU 8 for the final series, with GNU time and process startup included. System load varied. Deep improved in four of five binary64 pairs. The extended runs were effectively flat. Each short case changed by less than 0.4% within pairs.

| Mode | Case | Pairs | Median before ms | Median after ms | Paired change |
| --- | --- | ---: | ---: | ---: | ---: |
| Extended | Gaussian | 20 | 67.46 | 67.56 | +0.35% |
| Extended | Deep | 5 | 4,612.66 | 4,630.30 | +0.03% |
| Binary64 | Deep | 5 | 4,681.14 | 4,533.36 | −3.60% |

Both CSVs include the initial busy series for transparency. Load changed abruptly during that series, with the extended deep reference taking 24.6 seconds in the first pair and 5.5 seconds in the second. We repeated all measurements. The concurrent release repeat on CPUs 5 and 10 also showed little extended deep change (−0.16%) and a binary64 deep reduction (−5.18%). The benchmark and release timings measure different workloads. Multiplying the microbenchmark gain by a previous sample share would overstate the end-to-end benefit.

All trials preserved the ordered matches and search counters. MPFR confirmed the same best errors on Gaussian, deep and neighbors in both modes. The index grew from 454 to 534 physical lines (14,014 to 16,666 bytes) including the benchmark hooks. Production source excluding tests, comments and blanks grew from 7,494 to 7,568 lines versus 6,669 for the original C solver. Including blanks and comments, Rust totals 8,161 lines and 268,386 bytes.

## Compact records and repeated native operations

[Individual trials](baselines/2026-12-12-index-math.csv) compare the Rust release solver at `1f54f17`, the index change at `eb74de9` (merged as `b3912ce`) and both changes together at `6d0faf8`. The cases and hardware are the same as in the profile below. We alternated build order in each series on logical CPU 11, using CPU 15 for the separate math comparison and CPU 31 for the binary64 repeat. The last column is the median of the within-pair time changes. Component percentages come from separate runs and cannot be added.

| Change | Precision | Case | Pairs | Median before ms | Median after ms | Paired time change |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| Index | Extended | Gaussian | 16 | 74.736 | 73.394 | −1.6% |
| Index | Extended | Deep | 4 | 5,260.805 | 4,914.538 | −6.1% |
| Index | Binary64 | Deep | 4 | 4,008.499 | 3,763.537 | −5.4% |
| Math | Extended | Gaussian | 20 | 73.349 | 69.743 | −5.2% |
| Math | Extended | Deep | 4 | 5,187.529 | 4,939.572 | −5.0% |
| Both | Extended | Gaussian | 16 | 73.737 | 69.184 | −6.3% |
| Both | Extended | Deep | 5 | 5,271.001 | 5,011.048 | −5.4% |
| Both | Binary64 | Deep, busy host | 5 | 12,037.813 | 11,053.578 | −8.2% |
| Both | Binary64 | Deep, repeat | 3 | 10,205.848 | 10,468.795 | −4.8% |

The host became busy during the combined binary64 series. Deep took 6.5–15.5 seconds on the baseline during that series. The repeat on a different core still experienced heavy load. It improved in two of three pairs but its overall median rose. Treat the combined binary64 speed estimates as uncertain. The earlier index-only comparison improved in four of four pairs and reduced median deep RSS from 174,280 to 134,196 KiB. Short searches (neighbors in either mode and binary64 Gaussian) are sensitive to startup and system load. We saw no consistent speedup there. Ordered matches and all four search counters agreed in every pair. The MPFR oracle returned the same best errors listed below.

On extended deep, the index retains 2,684,343 distinct records from 8,425,880 generated expressions. It now writes only unique records and pads each to its native alignment. Median peak RSS fell from 195,600 to 157,416 KiB in the combined run. Searches with a byte limit may progress further. The power cache uses up to 96 KiB for unrestricted extended searches. Binary64 and memory-limited searches skip this allocation. Rounded operands select a slot, and both native operands must match before reuse.

In a separate instrumented deep run, extended power calls fell from 1,514,934 to 1,111,468. Calls to each of sine and cosine fell from 424,875 to 180,904 calls. With the same sampling method as below, the math library share fell from 13.7% to 10.3% on deep and 15.6% to 10.9% on Gaussian. The index probe remains the largest deep cost at 42.7% of samples versus 40.6% before. The end-to-end index gains include less record copying and cheaper matching. These profiles do not establish a reduction in time spent inside the probe alone.

The two changes together increased production code from 7,459 to 7,494 lines excluding comments, blank lines and tests. Including comments and blank lines, the solver totals 8,077 lines and 265,608 bytes.


## Rust search profile and numerical guards

[All 140 measurements](baselines/2026-12-12-rust-search.csv) compare the Rust solver before these changes (`a9260ad`) with the compact index and derivative checks (`b3f1991`). We ran the release binaries in alternating order on logical CPU 11 of a Ryzen 9 5950X under Linux. Commands used the targets and options in the C baseline below with `-p -F0`. Wall time includes process startup and GNU time. Each percentage is the median of the changes within individual pairs. Load varied, especially in the first extended deep pair. All runs are included.

| Precision | Case | Pairs | Median before ms | Median after ms | Paired time change |
| --- | --- | ---: | ---: | ---: | ---: |
| Extended | Gaussian | 16 | 82.363 | 76.150 | −7.2% |
| Extended | Deep | 5 | 5,348.771 | 4,972.576 | −10.3% |
| Extended | Neighbors | 14 | 1.830 | 1.811 | <0.1% |
| Binary64 | Gaussian | 16 | 1.705 | 1.723 | +0.8% |
| Binary64 | Deep | 5 | 4,072.540 | 3,389.008 | −12.2% |
| Binary64 | Neighbors | 14 | 1.769 | 1.766 | −0.3% |

Binary64 Gaussian stops after 197 expressions, versus 131,872 in extended precision. Startup dominates the short runs. Both builds produced identical ranked matches, generated counts, dead ends, pair comparisons and verification calls within each mode. The best MPFR absolute errors were 1.20788264241e−18 on Gaussian, 7.71144621458e−12 on deep and 1.83729435364e−3 on neighbors. Median peak RSS on deep fell from 197,448 to 195,600 KiB in extended precision and from 176,264 to 174,152 KiB in binary64.

We separately sampled instruction addresses every 501 microseconds with a Linux interval timer over 48 extended Gaussian searches and one deep search per build. The index probe accounted for 19.3% → 12.9% of Gaussian samples and 44.6% → 39.5% of deep samples. Native operator evaluation and libm each accounted for another 14–16% after the change. These are self samples, including code inlined into each symbol. Only search hints use binary32. Ties always compare the stored native values. Delaying splits until insertion also lets duplicate keys succeed at a full memory budget. A fixed byte limit may now stop at a different expression.

Excluding tests, blank lines and comments, solver source grew from 7,404 to 7,459 lines across both changes. The original C solver at `a50fa1f` had 6,669. Including comments and blank lines, Rust totals 8,031 lines and 263,620 bytes versus 12,589 lines and 462,229 bytes in C.

## Rust port benchmark

We compared the original C solver (`a50fa1f`), the last mixed-language build (`a315c52`, labeled `main`) and the Rust solver (`d0160d8`). The harness ran on December 12, 2026 on a Ryzen 9 5950X with x86-64 Linux and glibc. Each of the six possible build orders ran once on logical CPU 8. All builds used extended precision. The two Cargo release builds used identical GMP and MPFR archives. The original build used GCC with `-O2 -DRIES_WANT_LDBL`. [All 54 measurements](baselines/2026-12-12-rust.csv)

| Case | C median ms | Mixed median ms | Rust median ms | Median peak KiB, C / mixed / Rust |
| --- | ---: | ---: | ---: | ---: |
| Gaussian | 47.982 | 79.660 | 82.339 | 6,816 / 8,830 / 8,726 |
| Neighbors | 1.691 | 2.211 | 2.263 | 2,730 / 3,974 / 3,850 |
| Deep | 6,530.760 | 5,835.818 | 6,126.018 | 210,620 / 197,368 / 197,356 |

Machine load varied during the trials. Treat the medians as observations on this host. Each process includes startup, which matters for the short neighbors run. The mixed and Rust builds returned the same number of matches, best equations, verified errors and search counters on every trial. Compared with the original C solver, both found a closer root on neighbors (absolute error 0.00183729 versus 0.00404714). On Gaussian the original stopped early, while the two verified builds searched 131,872 expressions. All three found the same best verified error on Gaussian and deep.

To repeat a block, set `RIES_BIN` to each executable's absolute path in turn and run `taskset -c 8 make -s bench REPEATS=1` from the current checkout. Use the same available CPU for all builds.

## C baseline

The [nine individual trials](baselines/2026-12-10-linux-x86_64.csv) were recorded on December 10, 2026, on an AMD Ryzen 9 5950X running x86-64 Linux 7.0.0-48-generic. The C source is from commit `3a20c7ba6eab4a2a15673e1278301e28ff1fab34`. GCC 15.2.0 built it with `cc -DRIES_WANT_LDBL -O2 -o ries ries.c -lm`. RIES reported 18 usable digits. The harness used Rust 1.100.1.

| Case | Target and options | Median elapsed | Median peak RSS | Expressions generated | Best verified absolute root error |
| --- | --- | ---: | ---: | ---: | ---: |
| Gaussian | `1.25331413731550025 -s -l1` | 51.651 ms | 5,904 KiB | 99,379 | 1.20788264241e−18 |
| Neighbors | `3.688 -l-3` | 2.032 ms | 2,812 KiB | 269 | 4.04714379026e−3 |
| Deep | `2.50631415926535897932 -l4` | 7,393.981 ms | 208,900 KiB | 8,323,873 | 7.71144621458e−12 |

Each trial starts a fresh process. Wall time includes starting GNU time and RIES and collecting the output. That overhead matters for the short neighbors case. Peak RSS measures the RIES child. Trials run sequentially in table order, with no discarded warm-up. Compare timing and memory across builds on the same machine.

After the timed run, the harness parses every reported equation and evaluates both sides using 256-bit MPFR arithmetic. It starts at the original decimal target plus the reported offset and refines a nearby real root using Newton's method with a numerical derivative. It checks both convergence and the residual, then selects the smallest verified absolute root error among the reported equations. This is a numerical check of a local root. Unsupported symbols or failed verification abort the trial. The CSV includes the winning equation in RIES postfix notation, the child's exit status, and the number of Rust verification calls when the binary reports it. The harness and production verifier share postfix operator evaluation. The harness uses an independent Newton iteration and the Gaussian fixture also checks the analytic root.

## Regression cases

All five cases below failed on the original C build and now run in the default suite.

| Test | Original C baseline |
| --- | --- |
| `gaussian_refinements_improve_verified_accuracy` | RIES reports `sqrt(pi/2)` at offset +1.19262e−18, then the equivalent `(pi-(1+pi))^2/sqrt(2/pi)` at +5.42101e−19. Both have the verified error in the table. |
| `shallow_search_recovers_the_closer_root` | The best reported equation is `tan(pi/x) = ln(pi)`. The same search generates both sides of `tan(pi/x) = pi-2`, whose nearby root is only 0.00183729435364 from the target. Inspect the tree with `./ries -p -F0 3.688 -l-3 -Dy0` and look for `xrT` and `p2-`. The test accepts any result at least as close as this witness. |
| `malformed_decimal_is_rejected_before_search` | `./ries -p 12x -n1` searches for 120. |
| `requested_match_limit_exits_successfully` | `./ries -p 3.688 -n1` finds the requested match and exits with status 242 on Linux. The harness accepts 242 for searches carrying the successful early-stop message and records the actual status. |
| `double_build_does_not_report_a_false_exact_match` | The double build reports 15 usable digits and labels `sqrt(pi/2)` an exact match to the Gaussian target. Its verified error is 1.20788264241e−18. |

## Expression index

The Rust B+ tree retains the first expression at each native value. It compares binary64 projections first and resolves ties at the configured precision in Rust. After an insertion, RIES examines the two nearest retained values on each side, including across leaf boundaries. Only opposite-side equations go through the matcher. This reaches the three shallow regression witnesses while keeping the neighborhood bounded as the database grows.

The summary and benchmark CSV report actual pair comparisons, including opposite-side exact-value collisions. The product of retained LHS and RHS counts is labeled `Possible retained pairs`. The ordered `-Dy0` dump prints the retained expressions and tree depth in pages.

The `--max-memory` budget covers the expression arena, index handle, requested page and directory capacities, and optional match-history buffers. RIES checks each reservation before growing and reports the bytes already reserved when it stops. The process RSS also includes allocator overhead, executable pages, stack, and verifier storage. The automatic thrashing monitor remains available with `-DM` and `--min-memory`.

### Index benchmarks

Six trials per build and workload ran on the Ryzen 9 5950X, pinned to logical CPU 8. Each block used a different one of the six possible build orders. The C executable came from `d30dc06`, the verified pre-index solver from `95c4740`, and the indexed solver from `6035e41`. Both modern builds include the negative-exponent and scaled-atan2 fixes. Compiler options and workloads follow the C baseline above. Wall times and peak RSS are medians. [All 54 trials](baselines/2026-12-10-index.csv)

| Search | Original C | Before index | Rust index | Peak RSS, C / before / index (KiB) |
| --- | ---: | ---: | ---: | ---: |
| Gaussian | 47.509 ms | 83.970 ms | 88.007 ms | 6,862 / 9,136 / 8,626 |
| Neighbors | 1.624 ms | 1.885 ms | 1.854 ms | 2,774 / 4,054 / 4,058 |
| Deep | 6.623 s | 6.824 s | 5.530 s | 210,636 / 214,034 / 197,632 |

The indexed deep search took 19.0% less wall time and 7.7% less peak memory than the verified pre-index build. Both generated 8,425,880 expressions and reached a verified root error of 7.71144621458e−12. On the shallow neighbors case the best error fell from 0.00404714379026 to 0.00183729435364. On Gaussian, checking the wider neighborhood increased verification calls from 1,306 to 1,789, and median time increased by 4.8%. Both verified builds found the same best Gaussian root. The original C build stopped early on that input.

The indexed searches checked 122,342, 502, and 5,066,266 opposite-side pairs on Gaussian, neighbors, and deep. Separate counter-only builds measured 48,128 / 258 / 2,440,016 for original C and 60,123 / 258 / 2,458,710 before the index. The historical counter runs were outside the timings. Blank CSV counters identify executables without that instrumentation.

### Index source size

| Production scope | Before lines / bytes | After lines / bytes |
| --- | ---: | ---: |
| Expression index, arena, and match-history allocation | 440 / 12,933 | 534 / 16,405 |
| Entire solver | 12,856 / 471,706 | 12,944 / 475,061 |

The first row includes native expression storage, index traversal and insertion, allocation and cleanup, index-related declarations and calls, the Rust index module, and its C header. It charges the wider neighborhood, memory cap and comparison counter to the replacement. The source ranges below use the same index before the independent CLI and atan2 fixes, which changed no lines in this component. The component grew 21% in lines and 27% in bytes with those features included. The complete solver grew 0.7% by either measure in this change. The original C solver contained 12,589 lines and 462,229 bytes. These totals use the production-source convention in the candidate-verification section.

For the component count, the C ranges at `196fff5` were 2961–2976, 3217–3222, 3591–3593, 3650–3654, 3656, 4841–4931, 8391–8558, 8619–8723, 10233, 10335, and 10698–10740. At `a508025` they were 2655–2658, 2965–2970, 3211–3220, 3645, 4830–4867, 8324–8396, 8457–8505, and 12000, plus `verify/index.h`, the production part of `verify/src/index.rs`, and its module declaration.

## Candidate verification

### Source size

This snapshot compares the candidate-verification change with upstream `ries.c` at `a50fa1f`. Physical lines and file bytes include comments and blank lines. Solver totals cover the C file, the production Rust verifier, and its C header. The harness, test-only Rust modules, build files, generated files, and third-party dependencies are outside this source count.

| Scope | Upstream lines | Verification build lines | Upstream bytes | Verification build bytes |
| --- | ---: | ---: | ---: | ---: |
| Four existing C match and exit functions | 594 | 576 | 19,254 | 18,934 |
| Entire C file, including the new verification calls | 12,589 | 12,600 | 462,229 | 462,897 |
| Rust verifier and C header | 0 | 344 | 0 | 11,647 |
| **Total solver source** | **12,589** | **12,944** | **462,229** | **474,544** |

The first row measures the definitions of `check_match`, `check_exact_match`, `report_match`, and `check_exit`. It is a subset of the C file. The new feature adds 236 production lines in `verify/src/lib.rs`, 88 in `verify/src/eval.rs`, and 20 in `verify/verify.h`. The postfix evaluator moved from the harness into the shared production library and is counted once.

Test-only Rust source grew from 158 to 283 lines (5,129 to 8,990 bytes) relative to the merged harness. This includes integration tests and the trailing `#[cfg(test)]` modules.

### Paired benchmarks

Five trials per build and workload ran on the same Ryzen 9 5950X workstation, pinned to logical CPU 8. Each trial ran the three fixed workloads for each binary. The C baseline went first on odd trials and the verified build went first on even trials. Both used GCC 15.2.0 with `-O2 -DRIES_WANT_LDBL`; Rust 1.100.1 built the verifier in release mode. Wall times and peak RSS below are medians. CPU seconds in the raw CSV are user plus system time rounded to centiseconds. [All 30 measurements](baselines/2026-12-10-verification.csv)

| Case | C wall time | Verified wall time | C / verified peak RSS (KiB) | Verification calls per search | C / verified ranked matches |
| --- | ---: | ---: | ---: | ---: | ---: |
| Gaussian | 47.584 ms | 93.758 ms | 6,848 / 9,148 | 1,295 | 4 / 3 |
| Neighbors | 1.748 ms | 1.943 ms | 2,740 / 3,988 | 4 | 4 / 4 |
| Deep | 6.669 s | 6.595 s | 210,664 / 211,884 | 29 | 23 / 23 |

On the Gaussian input, the C baseline stops on a roundoff-only improvement after 99,379 generated expressions. With verified promotion the search uses its full level-1 budget of 130,766 expressions. Both return `sqrt(pi/2)` with verified absolute error 1.20788264241e−18. The verified build prints its correct offset once in the default infix output.

On the deep workload, both builds generated 8,323,873 expressions and found the same best root error of 7.71144621458e−12. Their measured wall-time ranges overlap (C 6.553–6.933 s, verified 6.528–6.767 s). The pre-index binaries both missed the closer pair on the neighbors workload. The best error on each of the three workloads was also checked against its closed form at 90 decimal digits.

To reproduce individual runs, build both executables and use the same allowed CPU for both commands. Repeat five times and alternate execution order to reproduce the paired protocol.

```sh
make
bench_dir=$(mktemp -d)
git show d30dc06:ries.c | cc -O2 -DRIES_WANT_LDBL -x c - -o "$bench_dir/ries-c" -lm
RIES_BIN="$bench_dir/ries-c" taskset -c 8 make -s bench REPEATS=1
RIES_BIN="$PWD/ries" taskset -c 8 make -s bench REPEATS=1
```

## Decimal-target parser

The parser rounds the decimal directly in the selected search precision. A narrow build can therefore disable `--match-all-digits` when adjacent decimal inputs round together, while an extended-precision build can distinguish the same inputs.

| Component | Before lines / bytes | After lines / bytes |
| --- | ---: | ---: |
| Decimal grammar, native conversion, and verifier initialization | 178 / 5,806 | 110 / 3,644 |

The comparison starts at `77357d2` and counts the complete `parse_target` or `read_native_target` definition, production lines in the Rust decimal module, and `Verifier::new` in both revisions. A differential check compared 18 targets with and without `--mad` under both C precision modes. All 72 searches produced the same output and process status after excluding elapsed time.

## Gaussian verifier profile

The level-1 Gaussian search made 1,789 verification calls. Replaying its exact postfix operands, native seeds and match limits under Callgrind attributed 67.3% of the verifier's executed instructions to MPFR's `atan2` and its callees. Only 668 of the 1,868 angle evaluations had distinct operand pairs. The Rust verifier now caches angles using MPFR precision and both full operands, including their zero signs. It also reuses a secant residual when the next step rounds to exactly the same input. The 256-bit verifier keeps up to 1,024 angles per search and reduces the entry limit at higher precisions.

On a Ryzen 9 5950X pinned to logical CPU 8, the Gaussian search had the following medians over 32 pairs. Build order alternated. Each sample timed a fresh uninstrumented process, then measured thread CPU time inside the verification boundary in a separate process. Both builds used GCC 15.2.0 with `-O2 -DRIES_WANT_LDBL` and Rust 1.100.1 in release mode. [All Gaussian samples](baselines/2026-12-10-gaussian-profile.csv)

| Gaussian measurement | Before (`2657452`) | After (`625df6e`) | Reduction |
| --- | ---: | ---: | ---: |
| Whole-search wall time | 86.90 ms | 78.41 ms | 9.8% |
| Verifier thread CPU time | 23.79 ms | 15.47 ms | 35.0% |
| MPFR `atan2` calls | 1,868 | 668 | 64.2% |

All 1,789 replayed calls returned the same promotion decision and binary64 offset bits. Both builds generated 131,872 expressions, compared 122,342 pairs, and found `sqrt(pi/2)` with verified absolute error 1.20788264241e−18. The three shallow regression targets (`3.688`, `-7.1865`, and `11.2431`) retained their closer matches in both native precision modes. An additional 82 CLI comparisons agreed on full output and status after removing elapsed time.

Six alternating pairs of the standard harness workloads checked the other searches and memory. Gaussian median peak RSS increased from 8,632 to 9,156 KiB. The deep search kept its 23 ranked matches and best verified error of 7.71144621458e−12, with medians of 5.82 and 5.75 seconds. The shallow neighbors search retained its five ranked matches and best verified error of 0.00183729435364. [All control trials](baselines/2026-12-10-gaussian-controls.csv)

The two affected production Rust files grew from 329 to 377 lines and from 10,773 to 12,216 bytes. Total production source grew from 12,944 to 12,992 lines (+0.37%) and from 475,061 to 476,504 bytes (+0.30%). The original C source was 12,589 lines. These counts exclude the test module, timing wrapper, and benchmark data.

To measure promotion on Linux, enable the optional Rust timer. It reports thread CPU time in `verifier_cpu_ns` on standard error, including solving, verification, rendering and match handling. Use the ordinary executable for wall time. The earlier C wrapper is available at revision `dcf2e6b` for comparisons with that build.

```sh
cargo build --locked --release -p ries --features ries-verify/profile-verifier --target-dir target/profile
taskset -c 8 target/profile/release/ries -p -F0 1.25331413731550025 -s -l1
```

## Profiling the C expression search

On `main` at `f61f4cc`, the recursive postfix expression generator (`ge_2`) accounted for more samples than any other C function on both searches. Sampling the instruction pointer every 501 µs across 48 Gaussian searches and one deep search gave 7,527 and 11,369 resolved samples respectively. The percentages below are shares of the whole process. The symbol loop is a subset of `ge_2` (lines 9176–9253 of that revision).

| Sample location | Gaussian, level 1 | Deep, level 4 |
| --- | ---: | ---: |
| Rust index insertion | 19.5% | 40.3% |
| C expression generator | 15.7% | 11.8% |
| ↳ Next-symbol loop | 10.0% | 6.9% |
| C expression evaluation (`exec`) | 10.2% | 7.8% |
| C tree insertion (`bt_insert`) | 5.1% | 8.9% |

The old loop checked every symbol of the required stack effect at each prefix. The Rust selector builds masks for the configured weights and pruning rules once, then intersects them with the active occurrence limits and the first-symbol restriction on the left-hand side. The generator visits the surviving bits in registration order. Ordered debug traces can still report each rejected symbol and its first rejection reason.

### Paired benchmark

Both binaries used GCC 15.2.0 with `-O2 -DRIES_WANT_LDBL` and Rust 1.100.1 in release mode. Each pair ran on logical CPU 8 of a Ryzen 9 5950X, with alternating build order. Wall time includes launching a fresh process under GNU time, which recorded peak RSS. Each sample used the standard harness arguments, with no profiler attached. [Individual trials](baselines/2026-12-10-symbol-selection.csv)

| Workload | Pairs | Main median (`f61f4cc`) | Rust selector median (`fe4d4e4`) | Median peak RSS, main → port |
| --- | ---: | ---: | ---: | ---: |
| Gaussian | 32 | 81.17 ms | 78.39 ms | 9,056 → 9,138 KiB |
| Deep | 10 | 5.640 s | 5.510 s | 197,676 → 197,634 KiB |
| Shallow neighbors | 24 | 1.706 ms | 1.701 ms | 4,170 → 4,262 KiB |

The Gaussian median fell 3.4% and the deep median fell 2.3%. The port finished sooner in all 32 Gaussian pairs and nine of the ten deep pairs. Shallow search times differed by about 0.005 ms.

| Workload | Expressions | Dead ends | Pairs compared | Verifier calls | Ranked matches | Best verified absolute error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Gaussian | 131,872 | 2,018,498 | 122,342 | 1,789 | 3 | 1.20788264241e−18 |
| Deep | 8,425,880 | 118,389,397 | 5,066,266 | 30 | 23 | 7.71144621458e−12 |
| Shallow neighbors | 269 | 7,527 | 502 | 5 | 5 | 1.83729435364e−3 |

The two builds printed the same equations, offsets, order, and search counters on every timed trial. The independent harness recalculated the errors on both binaries. An additional comparison of 66 CLI configurations in each native precision matched stdout, stderr and exit status after removing elapsed time. It covered the three shallow closer-match regressions, numeric anagrams, custom weights, limits and 107,246 symbol visits under ordered debug tracing.

### Source size

| Production scope | Main lines / bytes | Port lines / bytes |
| --- | ---: | ---: |
| Prefix pruning and symbol selection, including C glue and Rust ABI | 269 / 8,820 | 258 / 8,836 |
| Same scope with the old disabled alternative removed | 236 / 7,750 | 258 / 8,836 |
| Whole solver, including all production Rust and C headers | 12,992 / 476,504 | 12,982 / 476,527 |

The scoped count covers `ge_2` from stack-effect selection through the recursion loop, plus registration, mask iteration, declarations, the selector header, and production Rust. The first count includes the old `#if 0` branch. The second counts only its live alternative. Whole-solver totals exclude tests, harness code, and benchmark data. The original C source contained 12,589 lines and 462,229 bytes.

## Profile input

The Rust profile reader accepts the original binary format. It tries the supplied filename first and appends `.ries` if opening it fails. RIES reads up to the first 16 MiB and stops parsing at the first NUL. A `#` starts a comment only at the start of a word. Profile arguments stay writable until the CLI exits because the search can retain target text and renamed symbols after a nested include returns. A read error now reports the affected profile and stops the search.

| Production scope | C reader lines / bytes | Rust reader lines / bytes |
| --- | ---: | ---: |
| Profile file reader, tokenizer, ownership and C integration | 180 / 5,358 | 159 / 4,894 |
| Whole solver | 12,982 / 476,527 | 12,961 / 476,063 |

The component count includes the file-reading branch in the C argument parser, the reader declarations, cleanup, the Rust module and its C interface. The baseline is `c48802c`. Tests and build files are outside both counts. On Linux, 207 CLI cases per precision matched the baseline's stdout, stderr and exit status after omitting elapsed time. The cases cover raw-byte paths and tokens, nested profiles, missing files, comment and NUL boundaries, and the file-size limit.

## Command-line options

The Rust parser recognizes long and short options, consumes their operands, and returns one command at a time so changes take effect in argument order. It decodes symbol-name and weight tuples one at a time and accumulates debug flags for each side of the search. Each included profile has its own argument cursor. A leading `-p` skips the default profile and a later `-p` reloads it. The native consumer retains build-specific long-double conversions and applies each command to the search settings.

Both precision builds were compared with `678f310` on 662 CLI invocations each. Standard output, standard error and exit status matched after removing elapsed time. The cases cover option aliases, attached and separate numbers, legacy numeric-prefix parsing, invalid options, nested includes, both default-profile filenames, binary profile input, symbol tuples, and every debug letter. Symbol weights can use the entire numeric prefix, including long zero-padded values. An empty numeric operand now fails deterministically. The documented 16-expression limit is enforced across consecutive find and evaluate options.

| Production scope | Before lines / bytes | After lines / bytes |
| --- | ---: | ---: |
| Command-line and profile handling with the native consumer, ABI and binding generator | 1,208 / 43,108 | 1,149 / 41,543 |
| Whole solver including the option binding generator | 12,961 / 476,063 | 12,902 / 474,520 |

The component includes the C argument functions, startup calls, debug flag storage and decoding, profile and parser modules, option IDs and shared declarations. The generated Rust enum duplicates the shared option IDs at build time and is counted once.

## Rust search state and build settings

Each invocation owns its settings, symbols, verifier and expression index. Early stops return through the search so that Rust drops those resources. Profile arguments are read one word at a time and commands own their bytes. The index lends records to the matcher for the duration of a probe. Matching, root refinement, promotion, traversal, numeric operations and CLI diagnostics now forbid unsafe code. Low-level code still uses `unsafe` for packed storage, native arithmetic, number conversion and OS interfaces.

The original matrix and both fuzz seeds above produced identical output in each precision mode before and after this safety refactor (`0d4dd3f` vs `7819e96`, 8,704 searches with `--strict`). The comparison excludes elapsed time.

Both search modes use binary64 derivatives. The default expression length limit is 21 symbols. To change it, run `RIES_MAX_EXPRESSION_LENGTH=29 make`. The build also accepts `-DRIES_MAX_EXPRESSION_LENGTH=29` in `CPPFLAGS`.

### Rust library checks

`make test` runs the public integration tests with each precision default. One test launches both modes concurrently and checks their different stopping conditions on the same Gaussian input. The library also checks the signed MPFR offset against the decimal supplied by the caller. The original matrix and both seeds above passed `--strict` against the previous CLI (`739703c`, 8,704 comparisons across both precisions).

[Paired CLI runs](baselines/2026-12-12-library.csv) compare `739703c` with the shared engine. The second series includes the change that disables optional profiling for library calls (`3732293`). Both series used normal release builds with profiling off. Each pair ran the same case in alternating build order, with the extended and double series running concurrently on CPUs 9 and 13 respectively. Each invocation used `-p -F0`. The table gives median wall times in milliseconds, including process startup. Expression, pruning, comparison and verification counts matched within each case and precision.

| Case | Pairs per mode | Extended before | Extended after | Double before | Double after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 12 | 211.65 | 209.45 | 133.92 | 132.82 |
| Gaussian | 20 | 70.25 | 70.11 | 1.833 | 1.823 |
| Deep | 8 | 4,905 | 4,913 | 3,481 | 3,574 |
| Neighbors | 20 | 2.547 | 2.497 | 1.945 | 1.940 |

Double deep took 2.2% longer by the median paired ratio and was slower in five of eight pairs. The small sample leaves this change uncertain. These timings measure the CLI only.

### Deterministic parallel generation

`--threads N` and `SearchOptions.threads` bound the total number of threads per search. After each 4,096 expressions from completed passes, the next pass can use one more thread up to this limit. In a parallel pass, each worker expands every nth form in the original order on a private stack. The caller drains a bounded queue per worker, finishing one form before advancing to the next. Index insertion, tie breaking, verification, reporting and the decision to change sides stay on the caller. Dropping the queues on a stop releases blocked producers before joining them. Only completed passes contribute expression counts.

The original matrix and both seeds above passed `--strict` against `23e6575` at one and four threads in both precisions (17,408 comparisons). Some shallow searches finish before any workers start. Another 888 comparisons covered levels 0 and 1 at two, four and seven threads, including canonical reduction and early stops. The integration tests check that parallel passes actually ran and compare the ordered MPFR results, counters, index memory and stop reasons.

[Raw release measurements](baselines/2026-12-12-parallel.csv) use a Ryzen 9 5950X on logical CPUs 9–11 and 13–15. Each trial ran one process at a time with `-p -F0`, alternating the order of the four builds or configurations. The table gives median wall time in milliseconds, including startup, over eight trials per case and four for deep. The last column is the median of the paired one-thread to four-thread time ratios on `9cee4c5`. The previous serial build was `23e6575`. All runs of each case and precision produced identical output after removing elapsed time.

| Precision | Case | Previous | 1 thread | 2 threads | 4 threads | Paired speedup |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Extended | Default | 213.07 | 209.07 | 183.38 | 114.97 | 1.84× |
| Extended | Gaussian | 92.34 | 87.46 | 83.34 | 63.04 | 1.39× |
| Extended | Deep | 5,979.57 | 5,044.45 | 3,210.61 | 2,958.58 | 1.73× |
| Extended | Neighbors | 2.495 | 2.659 | 2.436 | 2.369 | 1.13× |
| Double | Default | 142.31 | 145.87 | 118.83 | 83.97 | 1.72× |
| Double | Gaussian | 2.277 | 2.095 | 2.087 | 2.086 | 1.00× |
| Double | Deep | 3,425.68 | 3,607.80 | 2,710.27 | 2,503.03 | 1.46× |
| Double | Neighbors | 2.296 | 2.254 | 2.266 | 2.288 | 0.98× |

Four threads were faster in every default and deep pair in both precision modes. On deep, median peak RSS rose by 1,118 KiB in extended and 612 KiB in double compared with one thread. The neighbors and double Gaussian cases stop before the first parallel pass, so timing differences there reflect noise. Background load varied, particularly during the deep runs.

The new single-thread double build took longer on deep than the previous build in all four pairs. A [follow-up on logical CPU 11](baselines/2026-12-12-parallel-serial-check.csv) found it slower in three of four deep pairs, with median times of 4.57 s before and 4.83 s after. Single-thread double default medians were 135.42 and 136.74 ms in ten pairs. These small samples suggest a possible serial cost, with considerable variation in the deep timings.

### Compact index and matching

[Raw data](baselines/2026-12-12-compact.csv) compares `db0bbe8` with `9da1cbc` on the same Ryzen and CPU set as above. Each trial ran before/after with one thread then before/after with four, reversing the sequence on alternate trials. Medians include startup. CPU sums user and system time across threads. Deep uses four trials, the other cases eight. All 224 runs agreed within each case and precision after excluding elapsed time and memory.

| Deep (`-p -F0 -l4 2.50631415926535897932`) | Wall ms before → after | CPU ms | Peak RSS KiB |
| --- | ---: | ---: | ---: |
| Extended, 1 thread | 4627 → 4328 | 4627 → 4327 | 157194 → 124626 |
| Extended, 4 threads | 2434 → 2249 | 5065 → 4743 | 158086 → 125620 |
| Double, 1 thread | 3466 → 3236 | 3465 → 3235 | 134134 → 119488 |
| Double, 4 threads | 2365 → 2131 | 3961 → 3547 | 134724 → 120014 |

Four-thread extended Gaussian was effectively flat (48.49 → 48.88 ms). A [serial recheck](baselines/2026-12-12-serial-recheck.csv) of double deep on `23e6575` and `db0bbe8` gave 4015 → 3917 ms with two pairs slower and two faster. The earlier slowdown remains uncertain.

Per-thread CPU timer sampling on four-thread extended deep attributed 69% of 2463 coordinator samples to index probing, 20% to matching and 5% to neighbor lookup. Worker stack pushes and pops took 13% of 2609 worker samples. Probing including inlined neighbor lookup still dominates after packing (72% of 2081 coordinator samples). On extended Gaussian, probing took about 27% both times. Sampling is approximate. Set `CARGO_PROFILE_RELEASE_STRIP=none` for symbols. Stripping reduced the installed extended executable from 1,668,352 to 1,416,464 bytes including the other changes.

Branches alone now allocate child directories. Leaves use a contiguous fast path for nearby records. Native records omit padding while preserving the full significand, exponent and derivative. Duplicate keys avoid unnecessary derivative reads. With stack inlining, Cachegrind counted 327.34 → 292.13 million instructions for serial double `-p -l1 2.50631415926535897932`. A duplicate cache, wider routing tables and thin LTO did not give consistent enough timing gains to justify their costs. Another 8,704 strict parity comparisons allowed only the expected memory accounting change. Lower index storage can extend searches under a fixed memory cap.

### Optional catalog overhead

With the catalog off, `e4e0260` passed 8,704 strict comparisons against `9da1cbc` in the two precisions. The [four-thread measurements](baselines/2026-12-12-catalog.csv) use the same machine, flags and alternating order as above. The first series (`installed`) compares `db0bbe8` with `e4e0260` over six trials for default and Gaussian and four for deep. The second (`recheck`) adds `9da1cbc` to four more deep trials.

| Deep median wall ms | Original parallel | Packed index | Packed index with catalog off |
| --- | ---: | ---: | ---: |
| Extended, first series | 2923 | — | 3348 |
| Extended, recheck | 2318 | 2277 | 2174 |
| Double, first series | 2644 | — | 2691 |
| Double, recheck | 2195 | 2085 | 2057 |

Timing varied substantially. The initial slowdown reversed on recheck, with no consistent penalty relative to the packed index alone. Peak RSS fell about 20% extended and 11% double relative to the original parallel build in both series. The catalog adds 25,120 bytes to the stripped extended executable and 231 production Rust lines. The generated data, maintenance script and tests are counted separately from production Rust.

### Parallel lookup and scaling

On a Ryzen 9 5950X, per-thread CPU timer sampling of extended deep on `d46443c` put 75% of coordinator samples in the index probe and 18% in matching at four threads. At 16 threads the proportions were 74% and 18%. The two profiles had 2653 and 2533 coordinator samples. The release build already used eight packed four-lane comparisons for the 32 hints in a page, as confirmed with `objdump`. No processor-specific compiler flags are required.

In `bb922f7`, the coordinator copies the separator hints and leaf IDs from internal pages at the beginning of large passes. Workers search this read-only directory in parallel and return a likely leaf ID and its expected successor in the space previously occupied by a type tag and padding. No expression pointers cross threads. A rounded separator tie takes the ordinary native lookup path. If a leaf splits, its successor changes permanently, so the coordinator can detect stale routes and fall back to the live tree. It retains the final comparisons, mutations, verification and stopping decisions in the original order. A stress test forces splits under one snapshot and checks the adjacent records and duplicate keys.

The directory is optional. It skips budgeted searches and falls back if reservation fails. It uses up to eight bytes per page and a 128 KiB bin table shared across workers. This is temporary workspace outside the reported index size. An experiment that tracked the side of each key with a bit mask in each leaf gave mixed results in extended precision and was dropped.

[Raw scaling data](baselines/2026-12-14-scaling.csv) compares `d46443c` (before) and `bb922f7` (next) on CPUs 0–15, one logical CPU per physical core. Each trial ran one process at a time at thread budgets 1, 2, 4, 8 and 16, alternating builds at each budget. The next trial reversed the entire sequence. Times include startup, CPU sums user and system time across threads, and RSS is the process peak. The 300 runs used `-p -F0` and agreed on output, including all work counters and reserved bytes, after removing elapsed time. Gaussian and default use six trials and deep uses three. Small differences can reflect noise.

To run a fresh comparison with two Linux release binaries of the same precision, use the following commands. The script checks output on every run and exits on differences. It uses GNU time for peak RSS and CPU seconds (0.01 s resolution per counter), so CPU times can round to zero on short runs. The recorded data used a native wait4 timer with microsecond CPU counters. Choose a CPU set appropriate for your machine.

```sh
taskset -c 0-15 python3 harness/scale.py /path/to/previous/ries ./ries --case deep
taskset -c 0-15 python3 harness/scale.py /path/to/previous/ries ./ries --case relations --threads 4 16 --trials 2
```

| Deep median wall time in ms | 1 thread | 2 threads | 4 threads | 8 threads | 16 threads |
| --- | ---: | ---: | ---: | ---: | ---: |
| Extended before | 4243 | 2640 | 2552 | 2280 | 2407 |
| Extended next | 4291 | 2688 | 2206 | 1992 | 2183 |
| Double before | 3282 | 2635 | 2297 | 2368 | 2600 |
| Double next | 3456 | 2138 | 1909 | 1885 | 1895 |

All deep pairs with four or more threads improved in wall time. At eight threads, peak RSS increased by 1616 KiB extended and 1896 KiB double. Total CPU changed by +2.8% extended and −4.5% double. Extended Gaussian median wall time changed by less than 4% across thread budgets. Double Gaussian terminates before any worker starts. Some small runs slowed down, particularly two-thread extended default (167 → 179 ms, slower in all six pairs). Serial deep double also took longer in two of three pairs.

[Follow-up runs](baselines/2026-12-14-recheck.csv) investigated the two-thread regression. The adaptive prototype postponed routing below 8192 pages for fewer than four generators. This reduced the extended default slowdown but also lost the four-thread double improvement. The final build (`3485a33`, inline) uses an 8192-page threshold for one generator and 4096 for more, defers hint conversion until needed and inlines the hot paths. The inline series compares five default trials and the test series two level-3 trials. Background load increased substantially during these checks. Compare within each series only. Extended two-thread default medians were 276 → 275 ms. Double serial level 3 was slower in the two-trial median, so the serial effect remains uncertain.

With the final build, about 21% of worker samples were in directory lookup on both the four-thread and 16-thread extended deep profiles. The inlined index probe and matching code together still accounted for about 89% of coordinator samples. This is a remaining limit on single-target scaling.

### Shared catalog searches

`--relations` enumerates a stream of constant right-hand sides per input. It probes a sorted array of the other targets, each truncated to 14 fractional places. It never inserts all those expressions into a value tree. A native result within 10⁻⁸ of a prefix goes to the 384-bit evaluator if the expression uses the selected input. Removing a matched target leaves the first passing expression in increasing complexity order. The CLI sorts successful pairs into the user's target and input order after joining the workers. A test distinguishes two targets that agree past the 14th place but diverge before the required 37th place.

The search space changed. Earlier versions ran a two-sided index with only `x` on the left for each pair and checked only improving matches. The shared walk uses one overflow cutoff of 10¹¹, covering the target-specific bounds for this catalog, with one level budget per input. This can change pruning and coverage. The absolute window can miss ill-conditioned expressions. The final check retains the original precision and residual threshold. The [raw measurements](baselines/2026-12-14-relations.csv) include unchanged ordered output checks for all 156 directions at levels 0 and 2. Both builds found only the two known controls.

| Level 2, thread budget | Median wall ms before → after | Speedup | CPU ms before → after | Peak RSS KiB before → after |
| --- | ---: | ---: | ---: | ---: |
| Extended, 4 | 15431 → 498 | 31.0× | 36070 → 1636 | 13760 → 4220 |
| Extended, 16 | 12127 → 139 | 87.0× | 40092 → 1722 | 17834 → 3952 |
| Double, 4 | 11468 → 268 | 42.7× | 26421 → 867 | 12514 → 4306 |
| Double, 16 | 10827 → 97 | 111.7× | 28161 → 1028 | 16080 → 4060 |

Each comparison uses two paired trials with the second order reversed. The new search can use at most 13 workers for 13 inputs, including the caller. In a separate four-trial series with budgets of 1, 2, 8 and 13, the new extended medians were 1569, 852, 264 and 156 ms. Double medians were 851, 470, 144 and 94 ms. These are specific to the catalog workload.

### Production source measurements

| Revision | Physical lines | Bytes | Lines excluding comments and blanks |
| --- | ---: | ---: | ---: |
| Original C (`a50fa1f`) | 12,589 | 462,229 | 6,669 |
| Rust before search state changes (`5871cfa`) | 8,161 | 268,386 | 7,568 |
| Rust with per-search state (`e677af6`) | 8,168 | 272,445 | 7,613 |
| Rust with tighter form bounds and residual retries (`2437ac5`) | 8,188 | 273,477 | 7,627 |
| Rust with borrowed records and owned commands (`7819e96`) | 8,037 | 268,200 | 7,488 |
| Rust with the shared engine and public API (`3732293`) | 8,466 | 283,309 | 7,822 |
| Rust with deterministic parallel generation (`9cee4c5`) | 8,699 | 291,448 | 8,031 |
| Rust with packed records and branch-only child directories (`9da1cbc`) | 8,715 | 292,412 | 8,047 |
| Rust with optional constant catalog and relationship search (`e4e0260`) | 8,963 | 300,943 | 8,278 |
| Rust with parallel routing and shared catalog searches (`3485a33`) | 9,195 | 308,937 | 8,485 |

The C count includes the historical header. Rust counts include the build scripts, verifier and both extended arithmetic backends. All counts exclude tests, the benchmark harness and third-party code.
