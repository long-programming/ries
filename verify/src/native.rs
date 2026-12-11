//! Integer powers for decimal conversion and postfix squares. Keep each
//! multiplication in the selected search precision, including subnormals.

fn powi<T: Copy>(
    mut base: T,
    exponent: i32,
    one: T,
    multiply: impl Fn(T, T) -> T,
    reciprocal: impl Fn(T) -> T,
) -> T {
    let mut n = exponent.unsigned_abs();
    let mut value = one;
    while n != 0 {
        if n & 1 != 0 {
            value = multiply(value, base);
        }
        n >>= 1;
        if n != 0 {
            base = multiply(base, base);
        }
    }
    if exponent < 0 {
        reciprocal(value)
    } else {
        value
    }
}

#[no_mangle]
pub extern "C" fn ries_powi64(base: f64, exponent: i32) -> f64 {
    powi(base, exponent, 1.0, |a, b| a * b, f64::recip)
}

// The C caller checks the native format. Only read/write the ten value bytes:
// the trailing SysV long-double padding can be uninitialized.
#[cfg(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
))]
mod x87 {
    use super::powi;
    use ::x87::f80;
    type Value = [u8; 10];
    /// # Safety
    /// base and out point to native x87 values, and may alias.
    #[no_mangle]
    pub unsafe extern "C" fn ries_powi80(base: *const Value, exponent: i32, out: *mut Value) {
        let mut bits = [0u8; 16];
        bits[..10].copy_from_slice(&base.read());
        let value = f80::from_bits(u128::from_le_bytes(bits));
        let one = f80::from(1.0);
        out.write(powi(value, exponent, one, |a, b| a * b, |v| one / v).to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let x = [1, 0, 0, 0, 0, 0, 0, 128, 255, 63];
        for (exponent, bits) in [(2, 2), (3, 3)] {
            let mut result = [0; 10];
            unsafe {
                super::x87::ries_powi80(&x, exponent, &mut result);
            }
            assert_eq!(result, [bits, 0, 0, 0, 0, 0, 0, 128, 255, 63]);
        }
    }
}
