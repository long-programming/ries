"""Compare Linux RIES release binaries at equal thread budgets, writing CSV."""
import argparse
import csv
import os
import re
import subprocess
import sys
import tempfile
import time

CASES = {
    "gaussian": ["-F0", "-l1", "-s", "1.25331413731550025"],
    "default": ["-F0", "2.50631415926535897932"],
    "deep": ["-F0", "-l4", "2.50631415926535897932"],
    "relations": ["--relations", "-l2"],
}


def measure(binary, threads, case):
    command = [binary, "-p", "--threads", str(threads), *CASES[case]]
    # GNU time launches a small native child. Direct wait4 in Python can
    # charge this interpreter's resident memory to very small searches.
    with tempfile.NamedTemporaryFile() as stats:
        start = time.monotonic_ns()
        output = subprocess.check_output(
            ["/usr/bin/time", "-o", stats.name, "-f", "%U %S %M", *command],
            env={**os.environ, "LC_ALL": "C"},
        )
        elapsed = (time.monotonic_ns() - start) / 1e6
        user, system, rss = stats.read().split()
    text = re.sub(rb"Time: [0-9.]+", b"Time:", output)
    if not text:
        raise RuntimeError(f"no output from {command}")
    return text, (round(elapsed, 3), round(1000 * (float(user) + float(system))), int(rss))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before")
    parser.add_argument("after")
    parser.add_argument("--case", choices=CASES, required=True)
    parser.add_argument("--threads", type=int, nargs="+", default=[1, 2, 4, 8, 16])
    parser.add_argument("--trials", type=int, default=3)
    args = parser.parse_args()
    if args.trials < 1 or any(not 1 <= n <= 64 for n in args.threads):
        parser.error("use positive trials and thread counts from 1 to 64")
    order = [(n, binary) for n in args.threads for binary in [args.before, args.after]]
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["case", "trial", "binary", "threads", "wall_ms", "cpu_ms", "peak_rss_kib"])
    expected = None
    for trial in range(1, args.trials + 1):
        for n, binary in order:
            text, metrics = measure(binary, n, args.case)
            if expected is None:
                expected = text
            elif text != expected:
                raise RuntimeError(f"{binary} with {n} threads changed {args.case} output")
            writer.writerow([args.case, trial, binary, n, *metrics])
            sys.stdout.flush()
        order.reverse()


if __name__ == "__main__":
    main()
