//! Reproducible differential searches. See harness/README.md for the two policies.
use ries_harness::{binary, candidates, command, generated, search_text};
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

fn results<'a>(text: &'a str, target: &str) -> Result<(Ranking<'a>, Float), String> {
    let matches = candidates(text, target)?;
    let best = matches
        .iter()
        .map(|m| &m.error)
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .unwrap()
        .clone();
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

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let (old, strict) = match args.as_slice() {
        [path] => (path, false),
        [path, flag] if flag == "--strict" => (path, true),
        _ => {
            eprintln!("usage: parity REFERENCE [--strict]");
            return ExitCode::FAILURE;
        }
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
    let mut counts = [0; 4];
    let mut seed = 0x52494553u64;
    for i in 0..32 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let target = format!(
            "{}{}.{:012}",
            if i % 3 == 0 { "-" } else { "" },
            (seed >> 48) % 10,
            seed % 1_000_000_000_000
        );
        for options in OPTIONS {
            match compare(old, &new, &target, options, strict) {
                Ok(k) => counts[k] += 1,
                Err(e) => {
                    eprintln!("-p -F0 {target} {options}: {e}");
                    counts[3] += 1;
                }
            }
        }
    }
    println!(
        "same equations {}, different equations with tied best {}, closer {}, failures {}",
        counts[0], counts[1], counts[2], counts[3]
    );
    ExitCode::from(u8::from(counts[3] != 0))
}
