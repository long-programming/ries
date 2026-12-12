//! Reproducible differential searches. See harness/README.md for the two policies.
use ries_harness::{binary, command, generated, search_results, search_text};
use rug::Float;
use std::{env, path::Path, process::ExitCode};

const OPTIONS: &[&str] = &[
    "-l-3",
    "-l-2",
    "-l-2 -s",
    "-l-2 -a",
    "-l-2 -r",
    "-l-2 --no-canon-simplify",
    "-l-2 --canon-reduction nr25",
    "-l-1 -Sx12345+-*/sq",
];

const EXTRA: &[&str] = &[
    "-l-3 -c",
    "-l-2 --one-sided",
    "-l-2 -NSTC",
    "-l-2 -Ox",
    "-l-2 --symbol-weights 8:q 12:x",
    "-l-2 --canon-reduction nr",
    "-l-2 -s -a",
    "-l-1 -r",
];

fn search(bin: &Path, target: &str, options: &str, reference: bool) -> Result<String, String> {
    let output = command(bin)
        .args(["-F0", target])
        .args(options.split_whitespace())
        .output()
        .map_err(|e| format!("{}: {e}", bin.display()))?;
    let text = search_text(&output)?;
    if (!reference && !output.status.success()) || !output.stderr.is_empty() {
        return Err(format!(
            "{}: {} {}",
            bin.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    generated(text)?;
    Ok(text.to_owned())
}

type Ranking<'a> = Vec<(&'a str, &'a str)>;

fn results<'a>(text: &'a str, target: &str) -> Result<(Ranking<'a>, Option<Float>), String> {
    let matches = search_results(text, target)?;
    let best = matches
        .iter()
        .map(|m| &m.error)
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .cloned();
    Ok((matches.iter().map(|m| (m.lhs, m.rhs)).collect(), best))
}

fn compare(
    old: &Path,
    new: &Path,
    target: &str,
    options: &str,
    strict: bool,
) -> Result<usize, String> {
    let a = search(old, target, options, !strict)?;
    let b = search(new, target, options, false)?;
    if strict {
        let stable = |s: &str| {
            s.lines()
                .map(|line| line.split("  Time: ").next().unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        if stable(&a) != stable(&b) {
            return Err("output changed".into());
        }
    }
    let (lhs, x) = results(&a, target).map_err(|e| format!("reference: {e}"))?;
    let (rhs, y) = results(&b, target).map_err(|e| format!("candidate: {e}"))?;
    let (x, y) = match (x, y) {
        (None, None) => return Ok(3),
        (None, Some(_)) => return Ok(2),
        (Some(x), None) => return Err(format!("lost all matches (best error {x:.10e})")),
        (Some(x), Some(y)) => (x, y),
    };
    // The independent iteration converges to about 160 bits. Leave
    // ten guard bits when comparing roots of equivalent equations.
    let tolerance = Float::with_val(256, 1) >> 150u32;
    let delta = y.clone() - &x;
    if delta > tolerance {
        return Err(format!("best error worsened {x:.10e} -> {y:.10e}"));
    }
    Ok(if delta < -tolerance {
        2
    } else if lhs != rhs {
        1
    } else {
        0
    })
}

// Keep the original matrix stable. Additional targets exercise both signs,
// small and large magnitudes, and decimals just above or below an integer.
fn target(seed: &mut u64, i: usize, fuzz: bool) -> String {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    let n = (*seed >> 48) % 10;
    let fraction = *seed % 1_000_000_000_000;
    if !fuzz {
        return format!(
            "{}{n}.{fraction:012}",
            if i.is_multiple_of(3) { "-" } else { "" }
        );
    }
    let sign = if *seed >> 63 == 0 { "-" } else { "" };
    match i % 4 {
        0 => format!("{sign}{}.{fraction:012}", n + 1),
        1 => format!("{sign}{}.{fraction:012}e-{}", n + 1, 1 + (*seed >> 36) % 4),
        2 => format!("{sign}{}.{fraction:012}e+{}", n + 1, 1 + (*seed >> 36) % 3),
        _ => {
            let tail = if *seed & 0x100 == 0 {
                fraction % 10000 + 1
            } else {
                999_999_999_999 - fraction % 10000
            };
            format!("{sign}{}.{tail:012}", n + 1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let strict = args.last().is_some_and(|s| s == "--strict");
    let usage = || {
        eprintln!("usage: parity REFERENCE [--fuzz SEED TARGETS] [--strict]");
        ExitCode::FAILURE
    };
    let (old, mut seed, count, fuzz) = match &args[..args.len() - usize::from(strict)] {
        [path] => (path, 0x52494553u64, 32, false),
        [path, flag, seed, count] if flag == "--fuzz" => {
            let (Ok(seed), Ok(count @ 1..)) = (seed.parse(), count.parse::<usize>()) else {
                return usage();
            };
            (path, seed, count, true)
        }
        _ => return usage(),
    };
    let new = binary();
    let old = Path::new(old);
    let precision = |bin: &Path| {
        command(bin)
            .arg("--version")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|s| {
                s.lines()
                    .find(|s| s.trim_start().starts_with("precision:"))
                    .map(str::to_owned)
            })
    };
    let mode = precision(old);
    if mode.is_none() || mode != precision(&new) {
        eprintln!("expected two working RIES executables with the same precision");
        return ExitCode::FAILURE;
    }
    let mut counts = [0; 5];
    for i in 0..count {
        let target = target(&mut seed, i, fuzz);
        for options in OPTIONS.iter().chain(if fuzz { EXTRA } else { &[] }) {
            match compare(old, &new, &target, options, strict) {
                Ok(k) => counts[k] += 1,
                Err(e) => {
                    eprintln!("-p -F0 {target} {options}: {e}");
                    counts[4] += 1;
                }
            }
        }
    }
    println!(
        "same equations {}, different equations with tied best {}, closer {}, both empty {}, failures {}",
        counts[0], counts[1], counts[2], counts[3], counts[4]
    );
    ExitCode::from(u8::from(counts[4] != 0))
}
