//! Geometry of the affine-deadline domain. Elliptic functions take the
//! parameter m (the square of the modulus). Their use here is heuristic.
use super::{real, Float, Number};

/// Unary geometry terms available in explicit PSLQ vectors.
pub const GEOMETRY: [&str; 11] = [
    "extent", "corner", "cross", "Kpi", "Kcpi", "Epi", "Ecpi", "tau", "nome", "klein", "alpha",
];

// DLMF 19.8.5–6. K and E are divided by pi. The correction to E starts at m/2.
fn periods(m: &Float) -> (Float, Float) {
    let (mut a, mut b) = (real(1), real(1 - m).sqrt());
    let mut correction = real(m / 2);
    for i in 0..12 {
        let c = real(&a - &b) / 2;
        if c == 0 {
            break;
        }
        correction += real(&c * &c) << i;
        (a, b) = (real(&a + &b) / 2, real(&a * &b).sqrt());
    }
    let k = a.recip() / 2;
    let e = real(1 - correction) * &k;
    (k, e)
}

fn terms(c: &Float) -> [Float; GEOMETRY.len()] {
    let pi = real(rug::float::Constant::Pi);
    let a2 = real(2 / c).exp2();
    let b = real(c - 1);
    // (U-1) U^b = 2. Newton on U-1-2U^(-b), with 2 <= U <= 3.
    let mut u = real(2);
    for _ in 0..14 {
        let t = (-u.clone().ln() * &b).exp() * 2;
        let step = (real(&u - 1) - &t) / (real(&b * &t) / &u + 1);
        if step == 0 {
            break;
        }
        u -= step;
    }
    let corner = (real(&a2 - 1).sqrt() * c).atan() / &pi;
    let alpha = (real(1 - &corner) * 2i32).recip();
    let m = real(1 - u.clone().square().recip()) * (1 - a2.recip());
    let mc = real(1 - &m);
    let (k, e) = periods(&m);
    let (kc, ec) = periods(&mc);
    let tau = real(&kc / &k);
    let nome = (-pi * &tau).exp();
    let p = real(&m * &mc);
    let v = real(1 - &p);
    let klein = v.clone().square() * v * 4 / (p.square() * 27);
    [u, corner, m, k, kc, e, ec, tau, nome, klein, alpha]
}

/// Derived terms at a slope in (1,2), in the order given by [GEOMETRY].
/// Endpoint changes estimate sensitivity, without certifying the source.
pub fn geometry(slope: &Number) -> Result<Vec<Number>, String> {
    if slope.operands().next().is_some() || slope.full <= 1 || slope.full >= 2 {
        return Err("Expected an atomic slope strictly between 1 and 2".into());
    }
    let sample = terms(&slope.sample);
    let lo = terms(&real(&slope.full - &slope.unit));
    let hi = terms(&real(&slope.full + &slope.unit));
    terms(&slope.full)
        .into_iter()
        .enumerate()
        .map(|(i, y)| {
            let change = real(&lo[i] - &y).abs().max(&real(&hi[i] - &y).abs());
            Number::derived(
                format!("{}({})", GEOMETRY[i], slope.name()),
                &[slope],
                sample[i].clone(),
                y,
                change,
            )
        })
        .collect()
}
