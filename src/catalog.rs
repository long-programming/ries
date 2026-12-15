//! Explicit catalog selection and pairwise searches with held-out target digits.
#![forbid(unsafe_code)]
use ries_verify::{diag, Constant, CATALOG};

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

fn relations(entries: &[&'static Constant], level: f64, threads: usize) -> Result<(), String> {
    if entries.len() < 2 {
        return Err("Select at least two constants for --relations.".into());
    }
    if !level.is_finite() || !(-4.0..=5.0).contains(&level) {
        return Err("Choose a relation search level between -4 and 5.".into());
    }
    let count = threads.min(entries.len());
    let search = |start: usize| {
        let mut rows = Vec::new();
        for j in (start..entries.len()).step_by(count) {
            for (i, rhs, places) in
                entries[j].relations(entries, cfg!(feature = "double"), level)?
            {
                rows.push((i, j, rhs, places));
            }
        }
        Ok::<_, String>(rows)
    };
    // One independent search per input. Restore the original target-major
    // order after all workers finish, even when their costs differ.
    let mut rows = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for i in 1..count {
            workers.push(
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || search(i))
                    .map_err(|e| e.to_string())?,
            );
        }
        let mut rows = search(0)?;
        for worker in workers {
            rows.extend(worker.join().map_err(|_| "relation worker failed")??);
        }
        Ok::<_, String>(rows)
    })?;
    let hits = rows.len();
    rows.sort_unstable_by_key(|r| (r.0, r.1));
    for (i, j, rhs, places) in rows {
        let (a, b) = (entries[i], entries[j]);
        let label = if matches!((a.code, b.code), (b'D', b'B') | (b'B', b'D')) {
            "known control"
        } else {
            "candidate"
        };
        diag(format!(
            "[{label}] {} = {rhs}  (absolute residual <= 1e-{places})\n",
            a.name.to_string_lossy()
        ));
    }
    diag(format!("{} directed pairs searched, {hits} numerical matches including controls. No proof of identity.\n", entries.len() * (entries.len() - 1)));
    Ok(())
}
