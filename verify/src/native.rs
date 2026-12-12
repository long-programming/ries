//! Integer powers for decimal conversion. Keep each
//! multiplication in the selected search precision, including subnormals.

pub(crate) fn powi<T: Copy + std::ops::Mul<Output = T> + std::ops::Div<Output = T>>(
    mut base: T,
    exponent: i32,
    one: T,
) -> T {
    let mut n = exponent.unsigned_abs();
    let mut value = one;
    while n != 0 {
        if n & 1 != 0 {
            value = value * base;
        }
        n >>= 1;
        if n != 0 {
            base = base * base;
        }
    }
    if exponent < 0 {
        one / value
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ries_powi64(x: f64, exp: i32) -> f64 {
        powi(x, exp, 1.)
    }

    #[test]
    fn signed_exponents_and_zero_keep_the_native_sign() {
        assert_eq!(ries_powi64(-0.0, -3), f64::NEG_INFINITY);
        assert_eq!(ries_powi64(-2.0, -3), -0.125);
        assert_eq!(ries_powi64(-1.0, i32::MIN), 1.0);
        assert_eq!(ries_powi64(f64::NAN, 0), 1.0);
        assert_eq!(ries_powi64(-0.0, 2).to_bits(), 0);
    }

    #[cfg(all(
        target_arch = "x86_64",
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64"
    ))]
    #[test]
    fn powers_preserve_bits_below_binary64_precision() {
        // x = 1 + 2^-63. The linear term determines the rounded result.
        let x = [1u8, 0, 0, 0, 0, 0, 0, 128, 255, 63];
        for (exponent, bits) in [(2, 2), (3, 3)] {
            use crate::{extended::Extended, stack::Raw};
            let v = unsafe { Raw::new(x).read::<Extended>() };
            let result =
                unsafe { Raw::new(powi(v, exponent, Extended::widen(1.))).read::<[u8; 10]>() };
            assert_eq!(result, [bits, 0, 0, 0, 0, 0, 0, 128, 255, 63]);
        }
    }
}
