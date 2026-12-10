//! Independent numerical check for the built-in postfix expressions in our fixtures.
use ries_verify::eval;
use rug::Float;

const BITS: u32 = 256;

pub fn decimal(text: &str) -> Result<Float, String> {
    let value = Float::with_val(BITS, Float::parse(text).map_err(|e| e.to_string())?);
    value
        .is_finite()
        .then_some(value)
        .ok_or_else(|| format!("non-finite decimal {text}"))
}

/// Refine the reported root on its local branch and measure against the original
/// decimal. All evaluation, including conversion of both input strings, uses MPFR.
pub fn root_error(lhs: &str, rhs: &str, target: &Float, offset: &Float) -> Result<Float, String> {
    let residual = |x: &Float| Ok::<_, String>(eval(lhs, x, None)? - eval(rhs, x, None)?);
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
            assert_eq!(eval(expr, &zero, None).unwrap(), expected);
        }
        assert!(eval("21A", &zero, None).unwrap() > 1);
        for expr in ["+", "12", "1nq", "?"] {
            assert!(eval(expr, &zero, None).is_err());
        }
        assert!(root_error("x", "x", &zero, &zero).is_err());
    }
}
