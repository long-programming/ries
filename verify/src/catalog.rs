//! Finite decimal inputs. The offline refresh step supplies both provenance
//! and the number of decimal places supported by each source.
#![forbid(unsafe_code)]
use crate::{input::scan, Settings};
use std::ffi::CStr;

#[non_exhaustive]
pub struct Constant {
    pub code: u8,
    pub name: &'static CStr,
    pub decimal: &'static CStr,
    pub places: u32,
    pub source: &'static str,
}

const fn entry(
    code: u8,
    name: &'static CStr,
    decimal: &'static CStr,
    places: u32,
    source: &'static str,
) -> Constant {
    Constant {
        code,
        name,
        decimal,
        places,
        source,
    }
}

pub const CATALOG: &[Constant] = include!("../constants.in");

impl Constant {
    pub fn text(&self) -> &'static str {
        self.decimal.to_str().expect("decimal ASCII")
    }
}

impl Settings {
    pub fn enable_constant(&mut self, entry: &'static Constant) {
        if !self
            .machine
            .extras
            .iter()
            .any(|&(c, _)| c.code == entry.code)
        {
            let value = scan(&self.machine, entry.decimal).expect("valid catalog decimal");
            self.machine.extras.push((entry, value));
        }
    }
}

impl Constant {
    /// Generate right-hand expressions once with this input, then screen them
    /// against all other selected targets in order of increasing complexity.
    pub fn relations(
        &'static self,
        entries: &[&'static Constant],
        double: bool,
        level: f64,
    ) -> Result<Vec<(usize, String, u32)>, String> {
        use crate::{Float, MAX_ELEN};
        let mut settings = Settings::new(double);
        settings.level = level;
        settings.enable_constant(self);
        settings.configure_machine();
        let registry = settings.registry().map_err(|e| e.to_string())?;
        let alphabet = settings.alphabet(&registry);
        // Use one bound for all selections. The catalog permits one integer
        // digit, so 10 / 1e-10 covers every target's ordinary overflow limit.
        settings.overflow = 1e11;
        let mut targets = Vec::new();
        for (i, &a) in entries.iter().enumerate() {
            if a.code == self.code {
                continue;
            }
            // Hold back all digits after the first 14 fractional places.
            let prefix = a.text()[..16].parse::<f64>().unwrap();
            let places = a.places.min(self.places).min(70) - 3;
            let full = Float::with_val(384, Float::parse(a.text()).unwrap());
            let tolerance = Float::with_val(384, Float::parse(format!("1e-{places}")).unwrap());
            targets.push((prefix, i, full, tolerance, places));
        }
        targets.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut hits = Vec::new();
        if targets.is_empty() {
            return Ok(hits);
        }
        let symbols = settings.display();
        crate::walk::screen(&settings, &alphabet, |v, expr| {
            // A wide native window allows for loss of accuracy. Only the
            // independent full-precision check can accept a relation.
            const WINDOW: f64 = 1e-8;
            if !expr.contains(&self.code) || !v.is_finite() || expr.contains(&b'x') {
                return;
            }
            let mut pos = targets.partition_point(|t| t.0 < v - WINDOW);
            while let Some((prefix, i, full, tolerance, places)) = targets.get(pos) {
                if *prefix > v + WINDOW {
                    break;
                }
                let rhs = std::str::from_utf8(expr).expect("ASCII postfix");
                if crate::eval(rhs, full, None).is_ok_and(|x| (x - full).abs() <= *tolerance) {
                    let rendered = crate::display::render(
                        expr,
                        &symbols,
                        2,
                        false,
                        MAX_ELEN as usize * 48,
                        None,
                        MAX_ELEN as usize,
                    );
                    hits.push((*i, String::from_utf8(rendered.text).unwrap(), *places));
                    targets.remove(pos);
                } else {
                    pos += 1;
                }
            }
        })
        .map_err(|e| format!("catalog search failed: {e:?}"))?;
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_out_digits_distinguish_overlapping_target_windows() {
        static IMPOSTOR: Constant = entry(
            b'Z',
            c"impostor",
            c"1.37752462975164157858584725710187001962215",
            40,
            "test",
        );
        let b = CATALOG.iter().find(|c| c.code == b'B').unwrap();
        let d = CATALOG.iter().find(|c| c.code == b'D').unwrap();
        for double in [false, true] {
            assert_eq!(
                b.relations(&[&IMPOSTOR, b, d], double, -1.).unwrap(),
                [(2, "1+bstar".into(), 37)]
            );
        }
    }
}
