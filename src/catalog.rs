//! Explicit catalog selection and pairwise searches with held-out target digits.
#![forbid(unsafe_code)]
use ries_verify::{diag, Constant, Destination, Float, Settings, CATALOG};
use std::ffi::CString;

#[derive(Default)]
pub struct Selection {
    pub entries: Vec<&'static Constant>,
    pub relations: bool,
    pub level: Option<f64>,
    pub other_options: bool,
}

impl Selection {
    pub fn add(&mut self, names: &str) -> Result<(), String> {
        for name in names.split(',') {
            if name == "all" {
                self.entries = CATALOG.iter().collect();
                continue;
            }
            let c = CATALOG
                .iter()
                .find(|c| c.name.to_bytes() == name.as_bytes())
                .ok_or_else(|| format!("Unknown constant '{name}'. See --list-constants.\n"))?;
            if !self.entries.iter().any(|e| e.code == c.code) {
                self.entries.push(c);
            }
        }
        Ok(())
    }

    pub fn search(&mut self, threads: usize) -> Result<(), String> {
        if self.other_options {
            return Err(
                "--relations accepts only --constants, -l and --threads. Omit the target.".into(),
            );
        }
        if self.entries.is_empty() {
            self.add("all")?;
        }
        relations(&self.entries, self.level.unwrap_or(-1.), threads)
    }
}

pub fn list() {
    diag("Code  Name  Decimal input  Source places  Source\n");
    for c in CATALOG {
        diag(format!(
            "{}  {}  {}  {}  {}\n",
            char::from(c.code),
            c.name.to_string_lossy(),
            c.text(),
            c.places,
            c.source
        ));
    }
}

// Hold back all target digits after the first 14 fractional places. The
// independent check evaluates the original RHS with all source digits.
fn relations(entries: &[&'static Constant], level: f64, threads: usize) -> Result<(), String> {
    if entries.len() < 2 {
        return Err("Select at least two constants for --relations.".into());
    }
    if !level.is_finite() || !(-4.0..=5.0).contains(&level) {
        return Err("Choose a relation search level between -4 and 5.".into());
    }
    let mut hits = 0;
    for &a in entries {
        let prefix = CString::new(&a.text()[..16]).unwrap();
        let full = Float::with_val(384, Float::parse(a.text()).unwrap());
        for &b in entries {
            if a.code == b.code {
                continue;
            }
            let mut options = Settings::new(cfg!(feature = "double"));
            options.one_sided = true;
            options.level = level;
            options.threads = threads;
            options.enable_constant(b);
            let run = (|| {
                options.read_target(&prefix)?;
                options.configure_machine();
                let registry = options.registry()?;
                options.run(&registry, Destination::Collect)
            })()
            .map_err(|e| e.to_string())?;
            let places = a.places.min(b.places).min(70) - 3;
            let tolerance = Float::with_val(256, Float::parse(format!("1e-{places}")).unwrap());
            for m in run.matches {
                if !m.rhs.as_bytes().contains(&b.code) || m.lhs != "x" || m.rhs.contains('x') {
                    continue;
                }
                let residual = (ries_verify::eval(&m.rhs, &full, None)? - &full).abs();
                if residual > tolerance {
                    continue;
                }
                let label = if matches!((a.code, b.code), (b'D', b'B') | (b'B', b'D')) {
                    "known control"
                } else {
                    "candidate"
                };
                diag(format!(
                    "[{label}] {} {}  (absolute residual <= 1e-{places})\n",
                    a.name.to_string_lossy(),
                    m.equation.trim_start_matches("x ")
                ));
                hits += 1;
                break;
            }
        }
    }
    diag(format!("{} directed pairs searched, {hits} numerical matches including controls. No proof of identity.\n", entries.len() * (entries.len() - 1)));
    Ok(())
}
