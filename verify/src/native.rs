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

// Keep index and stack records copyable without borrowing MPFR limbs or
// relying on the target's C long-double representation.
#[cfg(not(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
)))]
pub(crate) mod software {
    use rug::{
        float::Round,
        ops::{AssignRound, Pow},
        Float,
    };
    use std::{
        cmp::Ordering,
        ffi::CStr,
        ops::{Add, Div, Mul, Neg, Sub},
    };

    #[derive(Copy, Clone)]
    pub struct Extended(u128);

    // The sign occupies bit 127. The low bits contain the fraction with
    // its leading one omitted, preceded by a 15-bit biased exponent.
    const SIGN: u128 = 1 << 127;
    const ONE: u128 = 1 << (Extended::BITS - 1);
    const INF: u128 = 0x7fff * ONE;

    impl Extended {
        pub const STORED_BYTES: usize = size_of::<Self>();
        pub const BITS: u32 = if cfg!(all(
            target_os = "linux",
            any(
                target_arch = "aarch64",
                target_arch = "loongarch64",
                target_arch = "riscv64",
                target_arch = "s390x",
                target_arch = "sparc64"
            )
        )) {
            113
        } else {
            64
        };

        fn round<T>(v: T) -> Self
        where
            Float: AssignRound<T, Round = Round, Ordering = Ordering>,
        {
            let (x, dir) = Float::with_val_round(Self::BITS, v, Round::Nearest);
            Self::encode(x, dir)
        }

        fn encode(mut x: Float, dir: Ordering) -> Self {
            // Carry the original rounding direction through gradual underflow.
            x.subnormalize_round(-16381, dir, Round::Nearest);
            let sign = if x.is_sign_negative() { SIGN } else { 0 };
            let Some(e) = x.get_exp() else {
                return Self(
                    sign | if x.is_zero() {
                        0
                    } else {
                        INF + u128::from(x.is_nan())
                    },
                );
            };
            if e > 16384 {
                return Self(sign | INF);
            }
            let biased = e + 16382;
            let (n, _) = x.abs().to_integer_exp().unwrap();
            // After subnormalization this shift is at most BITS - 1.
            let significand = n.to_u128().unwrap() >> (1 - biased).max(0);
            Self(sign | (biased.max(0) as u128 * ONE) | (significand & (ONE - 1)))
        }
        fn float(self) -> Float {
            let mag = self.0 & !SIGN;
            let e = (mag / ONE) as i32;
            let frac = mag & (ONE - 1);
            let value = if mag >= INF {
                Float::with_val(
                    Self::BITS,
                    if mag == INF { f64::INFINITY } else { f64::NAN },
                )
            } else {
                let n = if e == 0 { frac } else { ONE + frac };
                Float::with_val(Self::BITS, n) << (e.max(1) - 16382 - Self::BITS as i32)
            };
            if self.0 & SIGN == 0 {
                value
            } else {
                -value
            }
        }
        pub fn principal_w(self) -> Option<Self> {
            let x = Float::with_val(Self::BITS * 2 + 32, self.float());
            crate::eval::lambert_w(x).ok().map(Self::round)
        }

        pub fn parse(text: &CStr) -> Option<Self> {
            // Find the same numeric prefix as the original options parser.
            // Round decimal digits directly, even beyond the binary64 range.
            let mut end = std::ptr::null_mut();
            let x = unsafe { libc::strtod(text.as_ptr(), &mut end) };
            let n = unsafe { end.offset_from(text.as_ptr()) } as usize;
            if n == 0 {
                return None;
            }
            let prefix = std::str::from_utf8(&text.to_bytes()[..n])
                .ok()?
                .trim_start();
            let unsigned = prefix.trim_start_matches(['+', '-']);
            if let Some(hex) = unsigned
                .strip_prefix("0x")
                .or_else(|| unsigned.strip_prefix("0X"))
            {
                let (digits, power) = hex.split_once(['p', 'P']).unwrap_or((hex, "0"));
                let Ok(power) = power.parse::<i32>() else {
                    return Some(Self::widen(x));
                };
                let mantissa = Float::parse_radix(digits, 16).ok()?;
                let (v, dir) = Float::with_val_round(Self::BITS, mantissa, Round::Nearest);
                let value = Self::encode(v << power, dir);
                return Some(if prefix.starts_with('-') {
                    -value
                } else {
                    value
                });
            }
            Float::parse(prefix).ok().map(Self::round)
        }
        pub fn widen(x: f64) -> Self {
            Self::round(x)
        }
        pub fn narrow(self) -> f64 {
            self.float().to_f64()
        }
        pub fn magnitude(self) -> Self {
            Self(self.0 & !SIGN)
        }
        pub fn is_integral(self) -> bool {
            self.magnitude().0 == INF || self.float().is_integer()
        }
        pub fn square_root(self) -> Self {
            Self::round(self.float().sqrt_ref())
        }
        pub fn root_step(self, rhs: Self, dx: f64) -> f64 {
            ((rhs - self) / Self::widen(dx)).narrow()
        }

        pub fn transcendental(self, op: u8, b: Self) -> Self {
            let a = self.float();
            match op {
                b'g' => Self::round(a.log10().floor()),
                b'l' => Self::round(a.ln_ref()),
                b'E' => Self::round(a.exp_ref()),
                b'^' => Self::round((&a).pow(&b.float())),
                b'S' => Self::round(a.sin_ref()),
                b'C' => Self::round(a.cos_ref()),
                b'T' => Self::round(a.tan_ref()),
                b'A' if a.is_zero() && b.magnitude().0 == 0 => Self(0),
                b'A' => Self::round(a.atan2_ref(&b.float())),
                _ => unreachable!(),
            }
        }

        pub fn angle_slope(self, b: Self, da: f64, db: f64) -> Result<f64, i16> {
            // MPFR's exponent range holds even the squares of extreme inputs.
            let (y, x) = (self.float(), b.float());
            if !y.is_finite()
                || !x.is_finite()
                || (y.is_zero() && (x.is_zero() || (x < 0 && da != 0.)))
            {
                return Err(-22);
            }
            let cross = x.clone() * da - y.clone() * db;
            let nonzero = !cross.is_zero();
            let d = (cross / (x.square() + y.square())).to_f64();
            if !d.is_finite() {
                Err(-22)
            } else if nonzero && d == 0. {
                Err(-23)
            } else {
                Ok(d)
            }
        }
    }
    impl PartialEq for Extended {
        fn eq(&self, b: &Self) -> bool {
            self.partial_cmp(b) == Some(Ordering::Equal)
        }
    }
    impl PartialOrd for Extended {
        fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
            let signed = |v: Self| {
                let mag = v.magnitude().0;
                (mag <= INF).then_some(if v.0 & SIGN == 0 {
                    mag as i128
                } else {
                    -(mag as i128)
                })
            };
            Some(signed(*self)?.cmp(&signed(*b)?))
        }
    }
    impl Neg for Extended {
        type Output = Self;
        fn neg(self) -> Self {
            Self(self.0 ^ SIGN)
        }
    }
    macro_rules! binary {
        ($trait:ident, $method:ident, $op:tt) => {
            impl $trait for Extended {
                type Output = Self;
                fn $method(self, b: Self) -> Self {
                    Self::round(&self.float() $op &b.float())
                }
            }
        };
    }
    binary!(Add, add, +);
    binary!(Sub, sub, -);
    binary!(Mul, mul, *);
    binary!(Div, div, /);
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
