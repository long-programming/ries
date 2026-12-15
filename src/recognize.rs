//! Bounded integer relations on decimal inputs. Screening uses only a prefix.
//! A match is numerical evidence, even when the recorded residual rounds to zero.
mod geometry;
pub use geometry::{geometry, GEOMETRY};
mod nonlinear;
mod pslq;
pub use nonlinear::nonlinear;
use ries_verify::{eval, Float, CATALOG, DISCOVERY};
use rug::Assign;

fn real<T>(v: T) -> Float
where
    Float: Assign<T>,
{
    Float::with_val(512, v)
}

fn decimal(s: &str) -> Float {
    real(Float::parse(s).unwrap())
}

/// Additional high-precision basis terms, expressed in RIES postfix.
pub const BASIS: &[(&str, &str)] = &[
    ("1", "1"),
    ("pi", "p"),
    ("e", "e"),
    ("phi", "f"),
    ("sqrt2", "2q"),
    ("sqrt3", "3q"),
    ("ln2", "2l"),
    ("ln3", "3l"),
    ("ln5", "5l"),
    ("pi2", "ps"),
    ("pi3", "psp*"),
    ("pi4", "pss"),
    ("ln2_sq", "2ls"),
    ("pi_ln2", "p2l*"),
];

/// A named or supplied value, with precision limited by its source.
#[derive(Clone)]
pub struct Number {
    name: String,
    text: String,
    source: String,
    places: u32,
    full: Float,
    sample: Float,
    unit: Float,
}

impl Number {
    /// Resolve an atomic name, signed fixed-point decimal or shallow expression.
    pub fn parse(name: &str) -> Result<Self, String> {
        Self::expression(name)
    }

    fn atom(name: &str) -> Result<Self, String> {
        let (text, places, source) = if let Some(c) = CATALOG
            .iter()
            .chain(DISCOVERY)
            .find(|c| c.name.to_bytes() == name.as_bytes())
        {
            (c.text().to_owned(), c.places, c.source)
        } else if let Some(&(_, expr)) = BASIS.iter().find(|(n, _)| *n == name) {
            let value = eval(expr, &real(0), None)?;
            (value.to_string_radix(10, Some(108)), 100, expr)
        } else {
            let valid = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
            let Some((_, frac)) = name
                .strip_prefix('-')
                .unwrap_or(name)
                .split_once('.')
                .filter(|(w, f)| {
                    valid(w) && valid(f) && w.len() <= 4 && (30..=100).contains(&f.len())
                })
            else {
                return Err(format!(
                    "Unknown name or invalid decimal '{name}' (expected 30–100 fractional digits)"
                ));
            };
            (name.to_string(), frac.len() as u32, "user")
        };
        let full = decimal(&text);
        if *full.as_abs() < decimal("1e-8") || *full.as_abs() >= 10000 {
            return Err("Expected a magnitude in [1e-8, 10000)".into());
        }
        // Truncate text before parsing, even if the last retained digit is zero.
        let sample = if let Some(dot) = text.find('.').filter(|_| !text.contains('e')) {
            decimal(&text[..dot + 1 + training(places) as usize])
        } else {
            let scale = decimal(&format!("1e{}", training(places)));
            real(&full * &scale).trunc() / scale
        };
        Ok(Self {
            name: name.to_owned(),
            text,
            places,
            source: source.to_owned(),
            full,
            sample,
            unit: decimal(&format!("1e-{places}")),
        })
    }

    /// All catalog entries followed by the built-in basis terms.
    pub fn catalog() -> Vec<Self> {
        CATALOG
            .iter()
            .chain(DISCOVERY)
            .map(|c| c.name.to_str().unwrap())
            .chain(BASIS.iter().map(|b| b.0))
            .map(|name| Self::parse(name).unwrap())
            .collect()
    }

    /// Stable identifier within a search.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Decimal, supported fractional places and original URL or basis expression.
    pub fn provenance(&self) -> (&str, u32, &str) {
        (&self.text, self.places, &self.source)
    }
}

fn training(places: u32) -> u32 {
    (places - 12).min(42)
}

/// A primitive vector, ordered like the inputs or by ascending polynomial degree.
#[derive(Debug)]
pub struct Evidence {
    /// Integer coefficients including any internal zeros.
    pub coefficients: Vec<i32>,
    /// Absolute residual with the original decimals.
    pub residual: Float,
    /// Residual budget from the precision of the participating inputs.
    pub bound: Float,
}

fn normalize(row: &mut [i32]) {
    let mut gcd = 0;
    for k in row.iter() {
        let mut n = k.abs();
        while n != 0 {
            (gcd, n) = (n, gcd % n);
        }
    }
    let divisor = if row.iter().rev().find(|k| **k != 0).is_some_and(|k| *k < 0) {
        -gcd
    } else {
        gcd
    };
    for k in row {
        *k /= divisor;
    }
}

fn solve(v: &[Float], places: u32, height: i32) -> Option<Vec<i32>> {
    let tolerance = decimal(&format!("1e-{}", training(places))) * height * 100;
    let mut row = pslq::solve(v, height, &tolerance)?;
    normalize(&mut row);
    Some(row)
}

/// Test an integer linear combination against the full inputs.
fn verify(values: &[&Number], mut coefficients: Vec<i32>) -> Option<Evidence> {
    normalize(&mut coefficients);
    let mut sum = real(0);
    let mut bound = real(0);
    for (v, &k) in values.iter().zip(&coefficients) {
        sum += real(&v.full * k);
        bound += real(&v.unit * k.abs());
    }
    let residual = sum.abs();
    (residual <= bound).then_some(Evidence {
        coefficients,
        residual,
        bound,
    })
}

/// Try PSLQ on two to nine distinct values. The first value must participate.
/// Height is the largest allowed absolute coefficient (1 to 10,000).
pub fn linear(values: &[&Number], height: i32) -> Result<Option<Evidence>, String> {
    if !(2..=9).contains(&values.len()) || !(1..=10000).contains(&height) {
        return Err("Use 2–9 terms and a coefficient limit of 1–10000".into());
    }
    // A basis term and the same expression evaluated from its operands
    // may differ by a few rounding bits in their stored decimals.
    fn key(v: &Number) -> &str {
        match v.name() {
            "pi^2" => "pi2",
            "pi^3" => "pi3",
            "ln2^2" => "ln2_sq",
            "ln2*pi" => "pi_ln2",
            _ => v.name(),
        }
    }
    if values.iter().enumerate().any(|(i, v)| {
        values[..i]
            .iter()
            .any(|w| v.full == w.full || key(v) == key(w))
    }) {
        return Err("Duplicate value in PSLQ basis".into());
    }
    let sample: Vec<_> = values.iter().map(|v| v.sample.clone()).collect();
    let places = values.iter().map(|v| v.places).min().unwrap();
    Ok(solve(&sample, places, height)
        .filter(|c| c[0] != 0)
        .and_then(|c| verify(values, c)))
}

/// Search ascending degrees, requiring a sign change within one source unit.
/// This does not establish irreducibility or identify the exact constant.
pub fn algebraic(x: &Number, degree: usize, height: i32) -> Result<Option<Evidence>, String> {
    if !(1..=8).contains(&degree) || !(1..=10000).contains(&height) {
        return Err("Use degree 1–8 and a coefficient limit of 1–10000".into());
    }
    let mut powers = vec![real(1)];
    for d in 1..=degree {
        powers.push(real(&powers[d - 1] * &x.sample));
        let Some(c) = solve(&powers, x.places, height) else {
            continue;
        };
        if c[0] == 0 || c[d] == 0 {
            continue;
        }
        let poly = |v: &Float| c.iter().rev().fold(real(0), |y, &k| y * v + k);
        let center = poly(&x.full);
        let lo = poly(&real(&x.full - &x.unit));
        let hi = poly(&real(&x.full + &x.unit));
        let bound = real(&lo - &center).abs().max(&real(&hi - &center).abs());
        let residual = center.abs();
        if !lo.is_zero()
            && !hi.is_zero()
            && lo.is_sign_negative() != hi.is_sign_negative()
            && residual <= bound
        {
            return Ok(Some(Evidence {
                coefficients: c,
                residual,
                bound,
            }));
        }
    }
    Ok(None)
}

/// Search distinct positive inputs for primitive three-term relations.
/// Indexing positive multiples turns a cubic enumeration into pair sums.
/// Skip triples containing a rationally proportional pair within this bound.
/// Returns indices into `values`, with coefficients in the same order.
pub fn triples(values: &[Number], height: i32) -> Result<Vec<([usize; 3], Evidence)>, String> {
    if !(1..=32).contains(&height) || values.iter().any(|v| v.full <= 0) {
        return Err("Use positive inputs and a triple coefficient limit of 1–32".into());
    }
    let mut multiples = Vec::new();
    for (i, v) in values.iter().enumerate() {
        for k in 1..=height {
            multiples.push((v.sample.to_f64() * f64::from(k), i, k));
        }
    }
    multiples.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    // A family of rational multiples would otherwise yield many combinations.
    let mut proportional = std::collections::HashSet::new();
    for (pos, &(x, i, a)) in multiples.iter().enumerate() {
        for &(y, j, b) in &multiples[pos + 1..] {
            if y - x > 1e-12 * x.max(1.) {
                break;
            }
            if i != j && verify(&[&values[i], &values[j]], vec![a, -b]).is_some() {
                proportional.extend([(i, j), (j, i)]);
            }
        }
    }
    let mut hits = Vec::new();
    for (pos, &(x, i, a)) in multiples.iter().enumerate() {
        for &(y, j, b) in &multiples[..pos] {
            if i == j {
                continue;
            }
            let sum = x + y;
            let window = 1e-12 * sum.max(1.);
            let start = multiples.partition_point(|m| m.0 < sum - window);
            for &(z, k, c) in &multiples[start..] {
                if z > sum + window {
                    break;
                }
                if i == k
                    || j == k
                    || proportional.contains(&(i, j))
                    || proportional.contains(&(i, k))
                    || proportional.contains(&(j, k))
                {
                    continue;
                }
                let mut terms = [(i, a), (j, b), (k, -c)];
                terms.sort_unstable();
                let indices = terms.map(|t| t.0);
                let row = terms.map(|t| t.1);
                if let Some(hit) = verify(&indices.map(|n| &values[n]), row.to_vec()) {
                    // Discard scaled copies of the same equation.
                    if hit.coefficients[2] == row[2].abs() {
                        hits.push((indices, hit));
                    }
                }
            }
        }
    }
    Ok(hits)
}
