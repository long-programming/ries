use rug::{
    float::{Constant, OrdFloat},
    ops::Pow,
    Float,
};
use std::collections::HashMap;

// OrdFloat keeps the full MPFR operands, including signed zeros on the branch cut.
pub(super) type Angles = HashMap<(u32, OrdFloat, OrdFloat), Float>;

fn atan2(y: Float, x: Float, angles: Option<&mut Angles>) -> Float {
    let Some(cache) = angles else {
        return y.atan2(&x);
    };
    let bits = y.prec();
    let key = (bits, y.into(), x.into());
    if let Some(angle) = cache.get(&key) {
        return angle.clone();
    }
    let angle = Float::with_val(bits, key.1.as_float().atan2_ref(key.2.as_float()));
    // Keep up to 1024 entries at the usual 256 bits. Longer inputs need more
    // storage per operand and result, so retain proportionally fewer entries.
    const CACHE_BITS: u32 = 1024 * 256;
    if cache.len() >= (CACHE_BITS / bits).max(1) as usize {
        cache.clear();
    }
    cache.insert(key, angle.clone());
    angle
}

fn pop(stack: &mut Vec<Float>) -> Result<Float, String> {
    stack.pop().ok_or_else(|| "postfix stack underflow".into())
}

pub fn eval(expr: &str, x: &Float, trig_scale: Option<&Float>) -> Result<Float, String> {
    eval_with_angles(expr, x, trig_scale, None, &[])
}

pub(super) fn eval_with_angles(
    expr: &str,
    x: &Float,
    trig_scale: Option<&Float>,
    mut angles: Option<&mut Angles>,
    extras: &[crate::Constant],
) -> Result<Float, String> {
    let mut stack = Vec::new();
    for op in expr.chars() {
        let value = match op {
            ' ' => continue,
            'I' => pop(&mut stack)?,
            'x' => x.clone(),
            '1'..='9' => Float::with_val(x.prec(), op.to_digit(10).unwrap()),
            'p' => Float::with_val(x.prec(), Constant::Pi),
            'e' => Float::with_val(x.prec(), 1).exp(),
            'f' => (Float::with_val(x.prec(), 5).sqrt() + 1) / 2,
            'n' => -pop(&mut stack)?,
            'r' => pop(&mut stack)?.recip(),
            's' => pop(&mut stack)?.square(),
            'q' => pop(&mut stack)?.sqrt(),
            'W' => lambert_w(pop(&mut stack)?)?,
            'l' => pop(&mut stack)?.ln(),
            'E' => pop(&mut stack)?.exp(),
            'S' if trig_scale.is_some() => (pop(&mut stack)? * trig_scale.unwrap()).sin(),
            'S' => pop(&mut stack)?.sin_pi(),
            'C' if trig_scale.is_some() => (pop(&mut stack)? * trig_scale.unwrap()).cos(),
            'C' => pop(&mut stack)?.cos_pi(),
            'T' if trig_scale.is_some() => (pop(&mut stack)? * trig_scale.unwrap()).tan(),
            'T' => pop(&mut stack)?.tan_pi(),
            '+' | '-' | '*' | '/' | '^' | 'v' | 'L' | 'A' => {
                let b = pop(&mut stack)?;
                let a = pop(&mut stack)?;
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => a / b,
                    '^' => a.pow(b),
                    'v' if b == 3 => a.cbrt(),
                    'v' => a.pow(b.recip()),
                    'L' => a.ln() / b.ln(),
                    'A' => atan2(a, b, angles.as_deref_mut()),
                    _ => unreachable!(),
                }
            }
            _ => {
                let entry = extras
                    .iter()
                    .chain(crate::CATALOG)
                    .find(|c| char::from(c.code) == op)
                    .ok_or_else(|| format!("unsupported postfix symbol {op} in {expr}"))?;
                Float::with_val(x.prec(), Float::parse(entry.text()).unwrap())
            }
        };
        if !value.is_finite() {
            return Err(format!("non-finite value evaluating {expr}"));
        }
        stack.push(value);
    }
    if stack.len() != 1 {
        return Err(format!("invalid postfix expression {expr}"));
    }
    pop(&mut stack)
}

// Principal real branch, shared by the search and the high-precision verifier.
// w*exp(w) is monotone on [-1, infinity).
pub(crate) fn lambert_w(z: Float) -> Result<Float, String> {
    let bits = z.prec();
    if !z.is_finite() {
        return Err("Nonfinite Lambert W input".into());
    }
    if z.is_zero() {
        return Ok(z);
    }
    let one = Float::with_val(bits, 1);
    let (mut lo, mut hi) = if z < 0 {
        if z < -one.clone().exp().recip() {
            return Err("Lambert W outside its real domain".into());
        }
        ((z.clone() * 3u32).max(&-one), z.clone())
    } else {
        (Float::new(bits), z.clone().ln().max(&one).min(&z))
    };
    // Newton from the upper end stays above the root for this convex
    // branch. Fall back to bisection if rounding takes us out of bounds.
    for _ in 0..bits + 8 {
        let exp = hi.clone().exp();
        let step = (hi.clone() * &exp - &z) / ((hi.clone() + 1u32) * exp);
        let next = hi.clone() - step;
        if next >= hi {
            return Ok(hi);
        }
        if next > lo && next < hi {
            hi = next;
            continue;
        }
        let mid = (lo.clone() + &hi) / 2u32;
        if mid == lo || mid == hi {
            return Ok(mid);
        }
        if mid.clone() * mid.clone().exp() < z {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok((lo + hi) / 2u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_angles_keep_signed_zero_precision_and_close_operands() {
        let mut cache = Angles::new();
        for bits in [256, 384, 256] {
            let one = Float::with_val(bits, 1);
            let close = one.clone() + (one.clone() >> 180);
            for (y, x) in [
                (Float::with_val(bits, 0.0), -one.clone()),
                (Float::with_val(bits, -0.0), -one.clone()),
                (Float::with_val(bits, 0.0), Float::with_val(bits, -0.0)),
                (Float::with_val(bits, 0.0), Float::with_val(bits, 0.0)),
                (one.clone(), one.clone()),
                (one, close),
            ] {
                let expected = y.clone().atan2(&x);
                let got = atan2(y, x, Some(&mut cache));
                assert_eq!(got.prec(), bits);
                assert_eq!(got.as_ord(), expected.as_ord());
            }
        }
    }
}
