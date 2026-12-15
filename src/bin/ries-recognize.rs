//! Opt-in discovery. Keep high-precision work separate from the ordinary search.
#![forbid(unsafe_code)]
use ries::recognize::{
    algebraic, geometry, linear, nonlinear, triples, Evidence, Number, BASIS, GEOMETRY,
};
use std::{collections::BTreeMap, process::ExitCode};

const HELP: &str =
    "Usage: ries-recognize MODE [--height N] [--degree N] [--triple-height N] [--tsv]
  --algebraic VALUE       Try polynomials of degree 1 through N (default 8, max 8)
  --pslq VALUE,TERM,...   Integer relation involving VALUE (2–9 terms total)
  --catalog               Scan catalog polynomials, basis relations and triples
  --geometry SLOPE        Test deadline geometry for a slope between 1 and 2
  --nonlinear             Search sums of transforms, products and quadratics
  --focus NAME            Limit nonlinear discovery to one catalog input
  --height N              PSLQ coefficient limit (default 64, max 10000)
  --triple-height N       Catalog triple coefficient limit (default 12, max 32)
VALUE is a catalog or basis name, or a fixed-point decimal with 30–100 places.
Terms include a*b, a/b, a^2, a^3, 1/a, sqrt(a), ln(a), exp(a), W(a), gamma(a), exp2inv(a).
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
    let mut focus = None;
    while let Some(opt) = args.next() {
        if matches!(opt.as_str(), "--height" | "--degree" | "--triple-height") {
            explicit.push(opt.clone());
        }
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("Missing argument to {opt}"))
        };
        match opt.as_str() {
            "--catalog" | "--nonlinear" | "--geometry" | "--pslq" | "--algebraic"
                if mode.is_none() =>
            {
                let input = if matches!(opt.as_str(), "--catalog" | "--nonlinear") {
                    String::new()
                } else {
                    next()?
                };
                mode = Some((opt, input));
            }
            "--height" => height = next()?.parse().map_err(|_| "Invalid height")?,
            "--degree" => degree = next()?.parse().map_err(|_| "Invalid degree")?,
            "--triple-height" => th = next()?.parse().map_err(|_| "Invalid triple height")?,
            "--focus" => focus = Some(next()?),
            "--tsv" => tsv = true,
            "--help" | "-h" => {
                println!(
                    "{HELP}\nBasis terms: {}",
                    BASIS.iter().map(|v| v.0).collect::<Vec<_>>().join(", ")
                );
                println!("Geometry terms: {}", GEOMETRY.join(", "));
                return Ok(());
            }
            _ => return Err(format!("Unknown or conflicting option: {opt}")),
        }
    }
    let (mode, input) = mode.ok_or(HELP)?;
    let catalog = mode == "--catalog";
    let geometric = mode == "--geometry";
    let nonlinear_mode = mode == "--nonlinear";
    if focus.is_some() && !nonlinear_mode
        || nonlinear_mode && explicit.iter().any(|o| o == "--degree")
    {
        return Err("Use --focus only with --nonlinear and --degree only with polynomials".into());
    }
    if !catalog
        && !nonlinear_mode
        && explicit
            .iter()
            .any(|o| o == "--triple-height" || (mode == "--pslq" && o == "--degree"))
    {
        return Err("Option does not apply to this mode".into());
    }
    let mut values = if nonlinear_mode {
        Vec::new()
    } else if catalog {
        Number::catalog()
    } else {
        input
            .split(',')
            .map(Number::parse)
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut hits = BTreeMap::new();
    let mut derived = BTreeMap::new();
    let mut record = |method: &str, vs: &[&Number], hit: Evidence| {
        if tsv {
            for (v, &k) in vs.iter().zip(&hit.coefficients) {
                if k != 0 && v.operands().next().is_some() {
                    derived
                        .entry(v.name().to_owned())
                        .or_insert_with(|| (*v).clone());
                }
            }
        }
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
    if nonlinear_mode {
        values = nonlinear(focus.as_deref(), height, th, &mut record)?;
    } else if mode == "--pslq" {
        let vs: Vec<_> = values.iter().collect();
        if let Some(hit) = linear(&vs, height)? {
            record("pslq", &vs, hit)
        }
    } else {
        if !catalog && values.len() != 1 {
            return Err("Expected one value".into());
        }
        if geometric {
            values.extend(geometry(&values[0])?);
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
    if geometric {
        let one = Number::parse("1")?;
        for (i, x) in values.iter().enumerate().skip(1) {
            for y in &values[i + 1..] {
                let vs = [&values[0], x, y, &one];
                if let Some(hit) = linear(&vs, height)? {
                    if hit.coefficients[1] != 0 || hit.coefficients[2] != 0 {
                        record("geometry", &vs, hit)
                    }
                }
            }
        }
        values.push(one);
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
        for x in values.iter().filter(|v| v.operands().next().is_some()) {
            derived.insert(x.name().to_owned(), x.clone());
        }
        values.retain(|v| v.operands().next().is_none());
        for x in derived.into_values() {
            for name in x.operands() {
                if !values.iter().any(|v| v.name() == name) {
                    values.push(Number::parse(name)?);
                }
            }
            values.push(x);
        }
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
