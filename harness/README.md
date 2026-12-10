# RIES test and benchmark harness

Run these commands from the repository root with Rust, Cargo, Make, and a C toolchain. Cargo builds the locked GMP and MPFR dependencies for the verifier. The Linux benchmark also uses GNU time at `/usr/bin/time`.

```sh
make test
make -s bench REPEATS=3 > results.csv
```

To compare a candidate executable with the reference build, set `RIES_BIN` to its absolute path. For the double-precision tests, `RIES_DOUBLE_BIN` selects the comparison binary. Both executables must support the RIES CLI and compact postfix output (`-F0`). Searches run with the C locale and a leading `-p` to disable the user's profile.

## C baseline

The [nine individual trials](baselines/2026-12-10-linux-x86_64.csv) were recorded on December 10, 2026, on an AMD Ryzen 9 5950X running x86-64 Linux 7.0.0-48-generic. The C source is from commit `3a20c7ba6eab4a2a15673e1278301e28ff1fab34`. GCC 15.2.0 built it with `cc -DRIES_WANT_LDBL -O2 -o ries ries.c -lm`. RIES reported 18 usable digits. The harness used Rust 1.100.1.

| Case | Target and options | Median elapsed | Median peak RSS | Expressions generated | Best verified absolute root error |
| --- | --- | ---: | ---: | ---: | ---: |
| Gaussian | `1.25331413731550025 -s -l1` | 51.651 ms | 5,904 KiB | 99,379 | 1.20788264241e−18 |
| Neighbors | `3.688 -l-3` | 2.032 ms | 2,812 KiB | 269 | 4.04714379026e−3 |
| Deep | `2.50631415926535897932 -l4` | 7,393.981 ms | 208,900 KiB | 8,323,873 | 7.71144621458e−12 |

Each trial starts a fresh process. Wall time includes starting GNU time and RIES and collecting the output. That overhead matters for the short neighbors case. Peak RSS measures the RIES child. Trials run sequentially in table order, with no discarded warm-up. Compare timing and memory across builds on the same machine.

After the timed run, the harness parses every reported equation and evaluates both sides using 256-bit MPFR arithmetic. It starts at the original decimal target plus the reported offset and refines a nearby real root using Newton's method with a numerical derivative. It checks both convergence and the residual, then selects the smallest verified absolute root error among the reported equations. This is a numerical check of a local root. Unsupported symbols or failed verification abort the trial. The CSV includes the winning equation in RIES postfix notation and the child's exit status.

## Known issues

Five tests express the desired behavior and carry Rust's `#[ignore]` attribute. All five failed on the reference build for the reasons below. To run them after building both binaries with `make test`, use the following command. Insert the test name immediately after `--test search` to run only that case. Remove the ignore marker when the corresponding behavior is fixed.

```sh
cargo test --locked --manifest-path harness/Cargo.toml --test search -- --ignored
```

| Test | Observed behavior |
| --- | --- |
| `gaussian_refinements_improve_verified_accuracy` | RIES reports `sqrt(pi/2)` at offset +1.19262e−18, then the equivalent `(pi-(1+pi))^2/sqrt(2/pi)` at +5.42101e−19. Both have the verified error in the table. |
| `shallow_search_recovers_the_closer_root` | The best reported equation is `tan(pi/x) = ln(pi)`. The same search generates both sides of `tan(pi/x) = pi-2`, whose nearby root is only 0.00183729435364 from the target. Inspect the tree with `./ries -p -F0 3.688 -l-3 -Dy0` and look for `xrT` and `p2-`. The test accepts any result at least as close as this witness. |
| `malformed_decimal_is_rejected_before_search` | `./ries -p 12x -n1` searches for 120. |
| `requested_match_limit_exits_successfully` | `./ries -p 3.688 -n1` finds the requested match and exits with status 242 on Linux. The harness accepts 242 for searches carrying the successful early-stop message and records the actual status. |
| `double_build_does_not_report_a_false_exact_match` | The double build reports 15 usable digits and labels `sqrt(pi/2)` an exact match to the Gaussian target. Its verified error is 1.20788264241e−18. |
