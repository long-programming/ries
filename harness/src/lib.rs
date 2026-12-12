pub mod oracle;

use rug::Float;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub struct Case {
    pub name: &'static str,
    pub target: &'static str,
    pub options: &'static [&'static str],
}

pub const GAUSSIAN: Case = Case {
    name: "gaussian",
    target: "1.25331413731550025",
    options: &["-s", "-l1"],
};
pub const NEIGHBORS: Case = Case {
    name: "neighbors",
    target: "3.688",
    options: &["-l-3"],
};
pub const DEFAULT_LEVEL: Case = Case {
    name: "default",
    target: DEEP.target,
    options: &[],
};
pub const DEEP: Case = Case {
    name: "deep",
    target: "2.50631415926535897932",
    options: &["-l4"],
};

pub fn binary() -> PathBuf {
    env::var_os("RIES_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../ries"))
}

pub fn command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.arg("-p").env("LC_ALL", "C"); // Leading -p disables the user's default profile.
    cmd
}

pub fn search_args(case: &Case) -> Vec<&str> {
    let mut args = vec!["-F0", case.target];
    args.extend_from_slice(case.options);
    args
}

pub fn search_text(output: &Output) -> Result<&str, String> {
    let text = std::str::from_utf8(&output.stdout).map_err(|e| e.to_string())?;
    match output.status.code() {
        Some(0) => Ok(text),
        Some(242) if text.contains("(Stopping now because") => Ok(text),
        code => Err(format!(
            "search exited {code:?}\n{text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        )),
    }
}

pub struct Candidate<'a> {
    pub lhs: &'a str,
    pub rhs: &'a str,
    pub reported: Float,
    pub error: Float,
}

pub fn candidates<'a>(text: &'a str, target: &str) -> Result<Vec<Candidate<'a>>, String> {
    let matches = search_results(text, target)?;
    if matches.is_empty() {
        return Err("no candidate equations in search output".into());
    }
    Ok(matches)
}

/// A completed search can explicitly report that it found no equations.
pub fn search_results<'a>(text: &'a str, target: &str) -> Result<Vec<Candidate<'a>>, String> {
    let target = oracle::decimal(target)?;
    let mut matches = Vec::new();
    for line in text.lines() {
        let (equation, offset) = if let Some((eq, detail)) = line.split_once("for x = T ") {
            let mut fields = detail.split_whitespace();
            let sign = fields.next().ok_or("missing sign")?;
            let magnitude = oracle::decimal(fields.next().ok_or("missing offset")?)?;
            let offset = match sign {
                "+" => magnitude,
                "-" => -magnitude,
                _ => return Err(format!("bad offset in {line}")),
            };
            (eq, offset)
        } else if let Some((eq, _)) = line.split_once("('exact' match)") {
            (eq, oracle::decimal("0")?)
        } else if line.trim_end().ends_with('}') && line.contains(" = ") {
            return Err(format!("unrecognized candidate in {line}"));
        } else {
            continue;
        };
        let (lhs, rhs) = equation
            .trim()
            .split_once(" = ")
            .ok_or_else(|| format!("bad equation in {line}"))?;
        let error = oracle::root_error(lhs, rhs, &target, &offset)?;
        matches.push(Candidate {
            lhs,
            rhs,
            reported: offset,
            error,
        });
    }
    let empty = text
        .lines()
        .any(|s| s.starts_with("No solution was found ("));
    if matches.is_empty() != empty {
        return Err("missing or contradictory search results".into());
    }
    Ok(matches)
}

pub fn generated(text: &str) -> Result<u64, String> {
    text.lines()
        .find_map(|line| line.trim_start().strip_prefix("expressions:"))
        .and_then(|counts| counts.split_whitespace().nth(2))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| "missing generated-expression count".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_incomplete_or_unrecognized_results() {
        let good = "x = 1 for x = T + 0.1 {20}";
        for bad in ["x = 2 for x = T ? 1 {20}", "x = 2 unknown match {20}"] {
            assert!(candidates(&format!("{good}\n{bad}"), "0.9").is_err());
        }
        assert!(candidates("No solution was found", "0.9").is_err());
        let empty = "No solution was found (try using -l-1).";
        assert!(search_results(empty, "0.9").unwrap().is_empty());
        assert!(search_results(&format!("{empty}\n{good}"), "0.9").is_err());
        assert!(search_results("truncated output", "0.9").is_err());
        assert!(generated("expressions: 12 11").is_err());
    }
}
