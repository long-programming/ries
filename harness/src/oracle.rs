//! Independent numerical check for the built-in postfix expressions in our fixtures.
use rug::{float::Constant, ops::Pow, Float};

const BITS: u32 = 256;

pub fn decimal(text: &str) -> Result<Float, String> {
    let value = Float::with_val(BITS, Float::parse(text).map_err(|e| e.to_string())?);
    value
        .is_finite()
        .then_some(value)
        .ok_or_else(|| format!("non-finite decimal {text}"))
}

fn pop(stack: &mut Vec<Float>) -> Result<Float, String> {
    stack.pop().ok_or_else(|| "postfix stack underflow".into())
}

fn eval(expr: &str, x: &Float) -> Result<Float, String> {
    let mut stack = Vec::new();
    for op in expr.chars() {
        let value = match op {
            'x' => x.clone(),
            '1'..='9' => Float::with_val(BITS, op.to_digit(10).unwrap()),
            'p' => Float::with_val(BITS, Constant::Pi),
            'e' => Float::with_val(BITS, 1).exp(),
            'f' => (Float::with_val(BITS, 5).sqrt() + 1) / 2,
            'n' => -pop(&mut stack)?,
            'r' => pop(&mut stack)?.recip(),
            's' => pop(&mut stack)?.square(),
            'q' => pop(&mut stack)?.sqrt(),
            'l' => pop(&mut stack)?.ln(),
            'E' => pop(&mut stack)?.exp(),
            'S' => pop(&mut stack)?.sin_pi(),
            'C' => pop(&mut stack)?.cos_pi(),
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

/// Refine the reported root on its local branch and measure against the original
/// decimal. All evaluation, including conversion of both input strings, uses MPFR.
pub fn root_error(lhs: &str, rhs: &str, target: &Float, offset: &Float) -> Result<Float, String> {
    let residual = |x: &Float| Ok::<_, String>(eval(lhs, x)? - eval(rhs, x)?);
    let mut x = target.clone() + offset;
    let tolerance = Float::with_val(BITS, 1) >> 160u32;
    for _ in 0..20 {
        let scale = x.clone().abs().max(&Float::with_val(BITS, 1));
        let h = scale.clone() >> 80u32;
        let slope = (residual(&(x.clone() + &h))? - residual(&(x.clone() - &h))?) / (h * 2u32);
        if slope.is_zero() {
            return Err(format!("zero numerical derivative for {lhs} = {rhs}"));
        }
        let step = residual(&x)? / slope;
        x -= &step;
        if step.abs() <= scale * &tolerance && residual(&x)?.abs() <= tolerance {
            return Ok((x - target).abs());
        }
    }
    Err(format!("root did not converge for {lhs} = {rhs}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postfix_operand_order_and_domains() {
        let zero = decimal("0").unwrap();
        for (expr, expected) in [
            ("23-", -1),
            ("84/", 2),
            ("23^", 8),
            ("83v", 2),
            ("8n3v", -2),
            ("82L", 3),
        ] {
            assert_eq!(eval(expr, &zero).unwrap(), expected);
        }
        assert!(eval("21A", &zero).unwrap() > 1);
        for expr in ["+", "12", "1nq", "?"] {
            assert!(eval(expr, &zero).is_err());
        }
        assert!(root_error("x", "x", &zero, &zero).is_err());
    }
}
