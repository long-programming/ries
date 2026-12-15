//! Opt-in discovery. Keep high-precision work separate from the ordinary search.
#![forbid(unsafe_code)]
use ries::recognize::{algebraic, linear, triples, Evidence, Number, BASIS};
use std::{collections::BTreeMap, process::ExitCode};

const HELP: &str =
    "Usage: ries-recognize MODE [--height N] [--degree N] [--triple-height N] [--tsv]
  --algebraic VALUE       Try polynomials of degree 1 through N (default 8, max 8)
  --pslq VALUE,TERM,...   Integer relation involving VALUE (2–9 terms total)
  --catalog               Scan catalog polynomials, basis relations and triples
  --height N              PSLQ coefficient limit (default 64, max 10000)
  --triple-height N       Catalog triple coefficient limit (default 12, max 32)
VALUE is a catalog or basis name, or a fixed-point decimal with 30–100 places.
Results are numerical candidates. No proof of identity or minimality.";

fn formula(names: &[&str], row: &[i32]) -> String {
    let mut text = String::new();
    let poly = names.len() == 1;
    for (i, &k) in row.iter().enumerate().rev() {
        if k == 0 {
            continue;
        }
        if !text.is_empty() {
            text.push_str(if k < 0 { " - " } else { " + " })
        } else if k < 0 {
            text.push('-')
        }
        let term = if poly {
            match i {
                0 => "1".to_owned(),
                1 => "x".to_owned(),
                _ => format!("x^{i}"),
            }
        } else if names[i].starts_with('-') {
            format!("({})", names[i])
        } else {
            names[i].to_owned()
        };
        if term == "1" || k.abs() != 1 {
            text.push_str(&k.abs().to_string());
        }
        if term != "1" {
            if k.abs() != 1 {
                text.push('*')
            }
            text.push_str(&term);
        }
    }
    if poly {
        format!("{text} = 0 (x = {})", names[0])
    } else {
        format!("{text} = 0")
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut height, mut degree, mut th) = (64, 8, 12);
    let mut tsv = false;
    let mut explicit = Vec::new();
    let mut mode = None;
    while let Some(opt) = args.next() {
        if matches!(opt.as_str(), "--height" | "--degree" | "--triple-height") {
            explicit.push(opt.clone());
        }
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("Missing argument to {opt}"))
        };
        match opt.as_str() {
            "--catalog" | "--pslq" | "--algebraic" if mode.is_none() => {
                let input = if opt == "--catalog" {
                    String::new()
                } else {
                    next()?
                };
                mode = Some((opt, input));
            }
            "--height" => height = next()?.parse().map_err(|_| "Invalid height")?,
            "--degree" => degree = next()?.parse().map_err(|_| "Invalid degree")?,
            "--triple-height" => th = next()?.parse().map_err(|_| "Invalid triple height")?,
            "--tsv" => tsv = true,
            "--help" | "-h" => {
                println!(
                    "{HELP}\nBasis terms: {}",
                    BASIS.iter().map(|v| v.0).collect::<Vec<_>>().join(", ")
                );
                return Ok(());
            }
            _ => return Err(format!("Unknown or conflicting option: {opt}")),
        }
    }
    let (mode, input) = mode.ok_or(HELP)?;
    let catalog = mode == "--catalog";
    if !catalog
        && explicit
            .iter()
            .any(|o| o == "--triple-height" || (mode == "--pslq" && o == "--degree"))
    {
        return Err("Option does not apply to this mode".into());
    }
    let values = if catalog {
        Number::catalog()
    } else {
        input
            .split(',')
            .map(Number::parse)
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut hits = BTreeMap::new();
    let mut record = |method: &str, vs: &[&Number], hit: Evidence| {
        let mut terms: Vec<_> = vs
            .iter()
            .map(|v| v.name())
            .zip(hit.coefficients.iter().copied())
            .filter(|t| t.1 != 0)
            .collect();
        let (names, row) = if vs.len() == 1 {
            (vec![vs[0].name()], hit.coefficients)
        } else {
            terms.sort_unstable();
            let sign = terms.last().unwrap().1.signum();
            terms.into_iter().map(|(n, k)| (n, k * sign)).unzip()
        };
        let equation = formula(&names, &row);
        let coefficients = row.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
        let data = format!("{method}\t{}\t{coefficients}", names.join(","));
        hits.entry(equation)
            .or_insert((data, hit.residual, hit.bound));
    };
    if mode == "--pslq" {
        let vs: Vec<_> = values.iter().collect();
        if let Some(hit) = linear(&vs, height)? {
            record("pslq", &vs, hit)
        }
    } else {
        if !catalog && values.len() != 1 {
            return Err("Expected one value".into());
        }
        let count = if catalog {
            values.len() - BASIS.len()
        } else {
            values.len()
        };
        for x in &values[..count] {
            if let Some(hit) = algebraic(x, degree, height)? {
                record("polynomial", &[x], hit)
            }
        }
    }
    if catalog {
        for basis in [
            "1,pi,ln2,ln3,ln5,euler_gamma",
            "1,pi2,pi4,apery,zeta_5,catalan",
            "1,pi,e,sqrt2,sqrt3,phi",
            "1,pi2,ln2_sq,pi_ln2,apery",
        ] {
            let terms: Vec<_> = basis
                .split(',')
                .map(|n| values.iter().find(|x| x.name() == n).unwrap())
                .collect();
            for x in &values {
                if terms.iter().any(|t| t.name() == x.name()) {
                    continue;
                }
                let vs: Vec<_> = std::iter::once(x).chain(terms.iter().copied()).collect();
                if let Some(hit) = linear(&vs, height)? {
                    if hit.coefficients.iter().filter(|&&k| k != 0).count() >= 3 {
                        record("pslq", &vs, hit)
                    }
                }
            }
        }
        for (ids, hit) in triples(&values, th)? {
            record("indexed", &ids.map(|i| &values[i]), hit)
        }
    }
    if tsv {
        for x in &values {
            let (text, places, source) = x.provenance();
            println!("value\t{}\t{text}\t{places}\t{source}", x.name());
        }
    }
    for (eq, (data, residual, bound)) in &hits {
        if tsv {
            println!("hit\t{data}\t{residual:.12e}\t{bound:.12e}\t{eq}")
        } else {
            println!("{eq}  (residual {residual:.12e}, budget {bound:.12e})")
        }
    }
    if tsv {
        println!("#\t{}\t{}", values.len(), hits.len());
    } else {
        println!(
            "{} numerical candidates. No proof of identity or minimality.",
            hits.len()
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
