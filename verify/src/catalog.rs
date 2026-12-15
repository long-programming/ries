//! Finite decimal inputs. The offline refresh step supplies both provenance
//! and the number of decimal places supported by each source.
#![forbid(unsafe_code)]
use crate::{input::scan, Settings};
use std::ffi::CStr;

#[derive(Clone, Copy)]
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

/// Discovery operands receive local codes in selection order.
pub const SLOTS: &[u8] = b"VNRXO@";
pub const DISCOVERY: &[Constant] = include!("../oeis.in");

impl Settings {
    pub fn enable_constant(&mut self, entry: &'static Constant) -> Result<(), String> {
        let extras = &self.machine.extras;
        if extras.iter().any(|(c, _)| c.name == entry.name) {
            return Ok(());
        }
        let mut c = *entry;
        if c.code == SLOTS[0] {
            c.code = SLOTS.iter().copied().find(|code| !extras.iter().any(|(x,_)| x.code == *code))
                .ok_or("Select at most six additional OEIS constants per expression search. Use --relations for larger sets.")?;
        }
        let value = scan(&self.machine, c.decimal).expect("valid catalog decimal");
        self.machine.extras.push((c, value));
        Ok(())
    }
}

pub struct Relation {
    pub target: usize,
    pub formula: String,
    /// The source operand is normalized to x, independent of its assigned code.
    pub postfix: String,
    pub weight: i32,
    pub places: u32,
    pub residual: String,
}

fn decimal(s: &str) -> crate::Float {
    crate::Float::with_val(384, crate::Float::parse(s).unwrap())
}

impl Constant {
    /// Keep the original library interface for callers needing only the formula and threshold.
    pub fn relations(
        &'static self,
        entries: &[&'static Constant],
        double: bool,
        level: f64,
    ) -> Result<Vec<(usize, String, u32)>, String> {
        Ok(self
            .discover(entries, double, level)?
            .into_iter()
            .map(|r| (r.target, r.formula, r.places))
            .collect())
    }

    /// Generate expressions once with this input and screen all other targets.
    pub fn discover(
        &'static self,
        entries: &[&'static Constant],
        double: bool,
        level: f64,
    ) -> Result<Vec<Relation>, String> {
        use crate::MAX_ELEN;
        let mut settings = Settings::new(double);
        settings.level = level;
        settings.enable_constant(self)?;
        settings.configure_machine();
        let registry = settings.registry().map_err(|e| e.to_string())?;
        let alphabet = settings.alphabet(&registry);
        // Use one bound for all selections. The catalog permits one integer
        // digit, so 10 / 1e-10 covers every target's ordinary overflow limit.
        settings.overflow = 1e11;
        let mut targets = Vec::new();
        for (i, &a) in entries.iter().enumerate() {
            if a.name == self.name {
                continue;
            }
            // Hold back all digits after the first 14 fractional places.
            let prefix = a.text()[..16].parse::<f64>().unwrap();
            targets.push((prefix, i));
        }
        targets.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut hits = Vec::new();
        if targets.is_empty() {
            return Ok(hits);
        }
        let symbols = settings.display();
        let input = decimal(self.text());
        crate::walk::screen(&settings, &alphabet, |v, expr| {
            // A wide native window allows for loss of accuracy. Only the
            // independent full-precision check can accept a relation.
            const WINDOW: f64 = 1e-8;
            if !expr.contains(&self.code) || !v.is_finite() || expr.contains(&b'x') {
                return;
            }
            let mut pos = targets.partition_point(|t| t.0 < v - WINDOW);
            while let Some(&(prefix, i)) = targets.get(pos) {
                if prefix > v + WINDOW {
                    break;
                }
                let a = entries[i];
                let places = a.places.min(self.places).min(70) - 3;
                let full = decimal(a.text());
                let tolerance = decimal(&format!("1e-{places}"));
                let postfix = std::str::from_utf8(expr)
                    .unwrap()
                    .replace(char::from(self.code), "x");
                if let Some(residual) = check(&postfix, &input, &full, &tolerance) {
                    let rendered = crate::display::render(
                        expr,
                        &symbols,
                        2,
                        false,
                        MAX_ELEN as usize * 48,
                        None,
                        MAX_ELEN as usize,
                    );
                    hits.push(Relation {
                        target: i,
                        formula: String::from_utf8(rendered.text).unwrap(),
                        postfix,
                        weight: expr
                            .iter()
                            .map(|&op| i32::from(settings.symbols[op as usize].weight))
                            .sum(),
                        places,
                        residual,
                    });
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

// Reject expressions that merely mention the input (e.g. x/x). A finite
// difference is a numerical filter, not a proof of functional dependence.
fn check(
    expr: &str,
    input: &crate::Float,
    target: &crate::Float,
    tolerance: &crate::Float,
) -> Option<String> {
    let value = crate::eval(expr, input, None).ok()?;
    let error = (value.clone() - target).abs();
    if error > *tolerance {
        return None;
    }
    let shifted = input.clone() + decimal("1e-10");
    if (crate::eval(expr, &shifted, None).ok()? - value).abs() <= *tolerance {
        return None;
    }
    Some(format!("{error:.10e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_cancellation_is_not_a_relation() {
        assert!(check("xx/", &decimal("0.7"), &decimal("1"), &decimal("1e-67")).is_none());
    }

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
