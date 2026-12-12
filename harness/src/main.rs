use ries_harness::{
    binary, candidates, generated, search_args, search_text, Case, DEEP, DEFAULT_LEVEL, GAUSSIAN,
    NEIGHBORS,
};
use std::{
    env,
    path::Path,
    process::{Command, ExitCode},
    time::Instant,
};

fn trial(bin: &Path, case: &Case, index: usize) -> Result<(), String> {
    // GNU time waits for the individual child, including very short searches.
    let mut cmd = Command::new("/usr/bin/time");
    cmd.env("LC_ALL", "C")
        .args(["-q", "-f", "peak_rss_kib=%M\ncpu_seconds=%U %S", "--"])
        .arg(bin)
        .arg("-p")
        .args(search_args(case));
    let start = Instant::now();
    let output = cmd.output().map_err(|e| format!("running GNU time: {e}"))?;
    let elapsed = start.elapsed();

    let text = search_text(&output)?;
    let usage = std::str::from_utf8(&output.stderr).map_err(|e| e.to_string())?;
    let cpu = usage
        .lines()
        .find_map(|s| s.strip_prefix("cpu_seconds="))
        .and_then(|s| s.split_once(' '))
        .ok_or("missing CPU times")?;
    let cpu = cpu.0.parse::<f64>().map_err(|e| e.to_string())?
        + cpu.1.parse::<f64>().map_err(|e| e.to_string())?;
    let rss = usage
        .lines()
        .find_map(|line| line.strip_prefix("peak_rss_kib="))
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or("missing peak RSS")?;
    // Leave counters empty for older executables without that instrumentation.
    let counter = |name: &str| -> Result<String, String> {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(name))
            .map(str::parse::<u64>)
            .transpose()
            .map(|value| value.map(|n| n.to_string()).unwrap_or_default())
            .map_err(|e| e.to_string())
    };
    let calls = counter("verification calls: ")?;
    let pairs = counter("Pair comparisons: ")?;
    let count = generated(text)?;
    let matches = candidates(text, case.target)?;
    let best = matches
        .iter()
        .min_by(|a, b| a.error.partial_cmp(&b.error).unwrap())
        .unwrap();
    println!(
        "{},{index},{},{:.3},{rss},{count},{},{},{},{:.12e},{calls},{cpu:.2},{pairs}",
        case.name,
        output.status.code().unwrap(),
        elapsed.as_secs_f64() * 1000.0,
        matches.len(),
        best.lhs,
        best.rhs,
        best.error
    );
    Ok(())
}

fn bench() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let repeats: usize = args
        .next()
        .as_deref()
        .unwrap_or("3")
        .parse()
        .map_err(|_| "expected a positive repetition count")?;
    if repeats == 0 || args.next().is_some() {
        return Err("usage: ries-harness [positive-repetition-count]".into());
    }
    let bin = binary()
        .canonicalize()
        .map_err(|e| format!("locating RIES executable: {e}"))?;
    println!("case,trial,exit_code,elapsed_ms,peak_rss_kib,generated,matches,best_lhs_postfix,best_rhs_postfix,best_verified_abs_error,verification_calls,cpu_seconds,pair_comparisons");
    for i in 1..=repeats {
        for case in [&GAUSSIAN, &NEIGHBORS, &DEFAULT_LEVEL, &DEEP] {
            trial(&bin, case, i).map_err(|e| format!("{} trial {i}: {e}", case.name))?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match bench() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
