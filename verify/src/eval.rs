use rug::{float::Constant, ops::Pow, Float};

fn pop(stack: &mut Vec<Float>) -> Result<Float, String> {
    stack.pop().ok_or_else(|| "postfix stack underflow".into())
}

pub fn eval(expr: &str, x: &Float, trig_scale: Option<&Float>) -> Result<Float, String> {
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
                    'A' => a.atan2(&b),
                    _ => unreachable!(),
                }
            }
            _ => return Err(format!("unsupported postfix symbol {op} in {expr}")),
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

// Principal real branch, as used by the optional RIES stand-alone math build.
// w*exp(w) is monotone on [-1, infinity).
fn lambert_w(z: Float) -> Result<Float, String> {
    let bits = z.prec();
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
    for _ in 0..bits + 8 {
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
