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

/// # Safety
/// A non-null derivative points to a writable double.
#[no_mangle]
pub unsafe extern "C" fn ries_square64(a: f64, da: f64, derivative: *mut f64) -> f64 {
    if !derivative.is_null() {
        derivative.write(2.0 * a * da);
    }
    a * a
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
    use std::arch::asm;

    type Value = [u8; 10];
    const ONE: Value = [0, 0, 0, 0, 0, 0, 0, 128, 255, 63];

    macro_rules! binary {
        ($name:ident, $instruction:literal) => {
            fn $name(a: Value, b: Value) -> Value {
                let mut out = [0; 10];
                unsafe {
                    asm!("fld tbyte ptr [{a}]", "fld tbyte ptr [{b}]", $instruction, "fstp tbyte ptr [{out}]",
                        a = in(reg) &a, b = in(reg) &b, out = in(reg) &mut out,
                        out("st(0)") _, out("st(1)") _, options(nostack, preserves_flags));
                }
                out
            }
        };
    }
    binary!(multiply, "fmulp");
    binary!(divide, "fdivp");

    /// # Safety
    /// base and out point to native x87 values, and may alias.
    #[no_mangle]
    pub unsafe extern "C" fn ries_powi80(base: *const Value, exponent: i32, out: *mut Value) {
        out.write(powi(base.read(), exponent, ONE, multiply, |v| {
            divide(ONE, v)
        }));
    }

    /// # Safety
    /// base and out point to x87 values. A non-null derivative is writable.
    #[no_mangle]
    pub unsafe extern "C" fn ries_square80(
        base: *const Value,
        da: f64,
        out: *mut Value,
        derivative: *mut f64,
    ) {
        if derivative.is_null() {
            asm!("fld tbyte ptr [{a}]", "fmul st(0), st(0)", "fstp tbyte ptr [{out}]",
                a = in(reg) base, out = in(reg) out, out("st(0)") _, options(nostack, preserves_flags));
        } else {
            // Keep 2*a*da in native precision through the final store to f64.
            asm!("fld tbyte ptr [{a}]", "fld st(0)", "fadd st(0), st(0)", "fmul qword ptr [{da}]",
                "fstp qword ptr [{d}]", "fmul st(0), st(0)", "fstp tbyte ptr [{out}]",
                a = in(reg) base, da = in(reg) &da, d = in(reg) derivative, out = in(reg) out,
                out("st(0)") _, out("st(1)") _, options(nostack, preserves_flags));
        }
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

        // A premature f64 conversion loses the bit that rounds the derivative.
        let a = [0, 4, 0, 0, 0, 0, 0, 128, 255, 63];
        let mut result = [0; 10];
        let mut d = 0.0;
        let da = f64::from_bits(1.0f64.to_bits() + 1);
        unsafe {
            super::x87::ries_square80(&a, da, &mut result, &mut d);
        }
        assert_eq!(d.to_bits(), 2.0f64.to_bits() + 2);
        assert_eq!(result, [0, 8, 0, 0, 0, 0, 0, 128, 255, 63]);
    }
}
