//! Shallow nonlinear expressions. Every search sample is computed from
//! operand prefixes, independently of the check on full decimals.
use super::{decimal, eval, linear, real, solve, verify, Evidence, Float, Number};
use std::collections::BTreeSet;

const UNARY: &[&str] = &[
    "^2", "^3", "1/", "sqrt", "ln", "exp", "W", "gamma", "exp2inv",
];

impl Number {
    pub(super) fn expression(name: &str) -> Result<Self, String> {
        if let Some((op, arg)) = name.strip_suffix(')').and_then(|s| s.split_once('(')) {
            if let Some(i) = super::GEOMETRY.iter().position(|&k| k == op) {
                return Ok(super::geometry(&Self::atom(arg)?)?.swap_remove(i));
            }
        }
        for &op in UNARY {
            let arg = match op {
                "^2" | "^3" => name.strip_suffix(op),
                "1/" => name.strip_prefix(op),
                _ => name
                    .strip_prefix(op)
                    .and_then(|s| s.strip_prefix('('))
                    .and_then(|s| s.strip_suffix(')')),
            };
            if let Some(x) = arg {
                return Self::atom(x)?.unary(op);
            }
        }
        if let Some((a, b)) = name.split_once(['*', '/']) {
            return Self::atom(a)?.product(&Self::atom(b)?, name.contains('/'));
        }
        Self::atom(name)
    }

    /// Base values needed to reproduce this term. Atomic values have none.
    pub fn operands(&self) -> impl Iterator<Item = &str> {
        self.source
            .strip_prefix("derived:")
            .into_iter()
            .flat_map(|s| s.split(','))
    }

    pub(super) fn derived(
        name: String,
        operands: &[&Number],
        sample: Float,
        full: Float,
        delta: Float,
    ) -> Result<Self, String> {
        // Round uncertainty up to a decimal unit. Never claim more places
        // than the least precise operand, even for contractive transforms.
        let mut places = operands.iter().map(|v| v.places).min().unwrap();
        let mut unit = decimal(&format!("1e-{places}"));
        while delta > unit && places > 25 {
            places -= 1;
            unit *= 10;
        }
        if !full.is_finite()
            || !sample.is_finite()
            || !delta.is_finite()
            || delta > unit
            || *full.as_abs() < 1e-14
            || *full.as_abs() > 1e12
            || sample.is_zero()
        {
            return Err(format!("Unsupported transform range for {name}"));
        }
        let source = format!(
            "derived:{}",
            operands
                .iter()
                .map(|v| v.name())
                .collect::<Vec<_>>()
                .join(",")
        );
        Ok(Self {
            name,
            text: full.to_string_radix(10, Some(125)),
            places,
            source,
            full,
            sample,
            unit,
        })
    }

    fn unary(&self, op: &str) -> Result<Self, String> {
        if self.full <= 0
            || (op == "exp2inv" && self.full < 0.03125)
            || (matches!(op, "exp" | "gamma") && self.full > 12)
        {
            return Err(format!("Unsupported argument for {op}"));
        }
        let name = match op {
            "^2" | "^3" => format!("{}{op}", self.name),
            "1/" => format!("1/{}", self.name),
            _ => format!("{op}({})", self.name),
        };
        let f = |x: &Float| match op {
            "gamma" => Ok(x.clone().gamma()),
            "exp2inv" => Ok(x.clone().recip().exp2()),
            _ => eval(
                match op {
                    "^2" => "xs",
                    "^3" => "xsx*",
                    "1/" => "xr",
                    "sqrt" => "xq",
                    "ln" => "xl",
                    "exp" => "xE",
                    "W" => "xW",
                    _ => unreachable!(),
                },
                x,
                None,
            ),
        };
        let (lo, hi) = (real(&self.full - &self.unit), real(&self.full + &self.unit));
        if op == "gamma"
            && lo.clone().digamma().is_sign_negative() != hi.clone().digamma().is_sign_negative()
        {
            return Err("Gamma interval crosses its minimum".into());
        }
        let full = f(&self.full)?;
        let delta = (f(&lo)? - &full).abs().max(&(f(&hi)? - &full).abs());
        Self::derived(name, &[self], f(&self.sample)?, full, delta)
    }

    fn product(&self, y: &Self, ratio: bool) -> Result<Self, String> {
        if self.full <= 0 || y.full <= 0 || self.full == y.full || self.full == 1 || y.full == 1 {
            return Err("Use distinct positive non-unit product or ratio operands".into());
        }
        let f = |x: &Float, y: &Float| if ratio { real(x / y) } else { real(x * y) };
        let full = f(&self.full, &y.full);
        let dy = if ratio {
            -y.unit.clone()
        } else {
            y.unit.clone()
        };
        let upper = f(&real(&self.full + &self.unit), &real(&y.full + dy));
        let name = if ratio {
            format!("{}/{}", self.name, y.name)
        } else {
            format!(
                "{}*{}",
                self.name().min(y.name()),
                self.name().max(y.name())
            )
        };
        let delta = (upper - &full).abs();
        let args = if ratio || self.name < y.name {
            [self, y]
        } else {
            [y, self]
        };
        Self::derived(name, &args, f(&self.sample, &y.sample), full, delta)
    }
}

// Index small multiples of transformed prefixes. The integer sign accounts
// for negative logarithms. Only MPFR checks on source decimals emit results.
type Multiple = (f64, usize, i32);
fn near(index: &[Multiple], value: f64, scale: f64) -> impl Iterator<Item = Multiple> + '_ {
    let w = 1e-12 * scale.max(1.);
    let start = index.partition_point(|v| v.0 < value - w);
    index[start..]
        .iter()
        .copied()
        .take_while(move |v| v.0 <= value + w)
}

/// Search transformed sums, products, and bivariate quadratics. A focus
/// restricts all matches to the selected catalog input. The two affine
/// deadline aliases are never used together in a focused search.
pub fn nonlinear(
    focus: Option<&str>,
    height: i32,
    limit: i32,
    mut emit: impl FnMut(&str, &[&Number], Evidence),
) -> Result<Vec<Number>, String> {
    if !(1..=32).contains(&limit) || !(1..=10000).contains(&height) {
        return Err("Use height 1–10000 and triple height 1–32".into());
    }
    let mut values = Number::catalog();
    // Use one representation for powers and products already in BASIS.
    values.retain(|v| !matches!(v.name(), "pi2" | "pi3" | "pi4" | "ln2_sq" | "pi_ln2"));
    if let Some(n) = focus {
        if n == "1" {
            return Err("Choose a non-unit focus".into());
        }
        values.retain(|v| !matches!((n, v.name()), ("deadline", "bstar") | ("bstar", "deadline")));
        let pos = values
            .iter()
            .position(|v| v.name() == n)
            .ok_or("Expected a catalog or primitive basis name")?;
        values.swap(0, pos);
    }
    let count = values.len();
    let mut owners: Vec<_> = (0..count).collect();
    for i in 0..count {
        if values[i].full == 1 {
            continue;
        }
        for op in UNARY {
            if let Ok(v) = values[i].unary(op) {
                values.push(v);
                owners.push(i);
            }
        }
    }
    let mut index = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let x = v.sample.to_f64();
        for k in 1..=limit {
            index.push((x.abs() * f64::from(k), i, if x < 0. { -k } else { k }));
        }
    }
    index.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut proportional = BTreeSet::new();
    let mut alias = vec![false; values.len()];
    for &(x, i, a) in &index {
        for (_, j, b) in near(&index, x, x) {
            if i >= j {
                continue;
            }
            let vs = [&values[i], &values[j]];
            if let Some(hit) = verify(&vs, vec![a, -b]) {
                proportional.extend([(i, j), (j, i)]);
                if i < count && j >= count {
                    alias[j] = true;
                    if owners[i] != owners[j]
                        && values[i].full != 1
                        && (focus.is_none() || owners[i] == 0 || owners[j] == 0)
                    {
                        emit("transform", &vs, hit);
                    }
                }
            }
        }
    }
    // Report the simpler identity once instead of rediscovering it inside
    // unrelated equations (e.g. W(e) or exp(ln 2) in the deadline control).
    index.retain(|m| !alias[m.1]);
    sums(
        &values,
        &owners,
        count,
        &index,
        &proportional,
        focus.is_some(),
        &mut emit,
    );
    let one = Number::parse("1")?;
    for i in 0..count {
        let x = &values[i];
        if x.full == 1 {
            continue;
        }
        for (j, y) in values.iter().enumerate().take(count).skip(i + 1) {
            if y.full == 1 {
                continue;
            }
            let product = x.sample.to_f64() * y.sample.to_f64();
            for a in 1..=limit {
                let z = product * f64::from(a);
                for (_, k, c) in near(&index, z, z) {
                    if owners[k] == i
                        || owners[k] == j
                        || c < 0
                        || (focus.is_some() && i != 0 && owners[k] != 0)
                    {
                        continue;
                    }
                    if let Ok(p) = x.product(y, false) {
                        let vs = [&p, &values[k]];
                        if let Some(hit) = verify(&vs, vec![a, -c]) {
                            emit("product", &vs, hit)
                        }
                    }
                }
            }
            if focus.is_some() && i != 0 {
                // The focus must participate along with both other inputs.
                let (xy, ratio, reverse) = (
                    x.product(y, false)?,
                    x.product(y, true)?,
                    y.product(x, true)?,
                );
                let vs = [&values[0], x, y, &xy, &ratio, &reverse, &one];
                if let Some(hit) = linear(&vs, height)? {
                    if hit.coefficients[3..=5].iter().any(|&k| k != 0) {
                        emit("mixed", &vs, hit);
                    }
                }
                continue;
            }
            let (xx, yy, xy) = (x.unary("^2")?, y.unary("^2")?, x.product(y, false)?);
            let vs = [x, y, &xy, &xx, &yy, &one];
            let samples = vs.map(|v| v.sample.clone());
            let places = vs.iter().map(|v| v.places).min().unwrap();
            if let Some(c) = solve(&samples, places, height) {
                if (c[0] != 0 || c[2] != 0 || c[3] != 0)
                    && (c[1] != 0 || c[2] != 0 || c[4] != 0)
                    && (c[2] != 0 || c[3] != 0 || c[4] != 0)
                {
                    if let Some(hit) = verify(&vs, c) {
                        if linear(&[x, y, &one], height)?.is_none() {
                            emit("quadratic", &vs, hit);
                        }
                    }
                }
            }
        }
    }
    values.truncate(count);
    Ok(values)
}

fn sums(
    values: &[Number],
    owners: &[usize],
    count: usize,
    index: &[Multiple],
    proportional: &BTreeSet<(usize, usize)>,
    focused: bool,
    emit: &mut impl FnMut(&str, &[&Number], Evidence),
) {
    // Full scans anchor on a raw value. Focused scans also anchor on
    // transforms of the requested input, for example ln(deadline).
    for &(x, i, a) in index {
        if (focused && owners[i] != 0) || (!focused && i >= count) {
            continue;
        }
        // Both lookup windows move monotonically as y increases.
        let mut plus = index.partition_point(|m| m.0 < x - 1e-12 * x.max(1.));
        let mut minus = index.partition_point(|m| m.0 < x);
        for &(y, j, b) in index {
            if owners[i] == owners[j] {
                continue;
            }
            // For x=y+z enumerate the smaller addend first. If x is
            // itself an addend, x+y=z already covers the other orientation.
            for (z, s) in [(x + y, 1), (x - y, -1)] {
                if s < 0 && y > x * 0.500000000001 {
                    continue;
                }
                let w = 1e-12 * (x + y).max(1.);
                let start = if s > 0 {
                    while plus < index.len() && index[plus].0 < z - w {
                        plus += 1;
                    }
                    plus
                } else {
                    while minus > 0 && index[minus - 1].0 >= z - w {
                        minus -= 1;
                    }
                    minus
                };
                for &(v, k, c) in &index[start..] {
                    if v > z + w {
                        break;
                    }
                    if owners[k] == owners[i]
                        || owners[k] == owners[j]
                        || (i < count && j < count && k < count)
                        || proportional.contains(&(i, j))
                        || proportional.contains(&(i, k))
                        || proportional.contains(&(j, k))
                    {
                        continue;
                    }
                    let row = if s == 1 {
                        vec![a, b, -c]
                    } else {
                        vec![a, -b, -c]
                    };
                    let vs = [&values[i], &values[j], &values[k]];
                    if let Some(hit) = verify(&vs, row) {
                        emit("sum", &vs, hit)
                    }
                }
            }
        }
    }
}
