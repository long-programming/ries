//! Native x87 register arithmetic on the glibc x86-64 ABI. Keep the explicit
//! significand and sign/exponent in integer registers between x87 operations.
use std::{
    arch::asm,
    cmp::Ordering,
    mem::MaybeUninit,
    ops::{Add, Div, Mul, Neg, Sub},
};

#[repr(C, align(16))]
#[derive(Copy, Clone)]
pub struct Extended {
    significand: u64,
    sign_exp: u16,
}

impl Extended {
    #[inline]
    pub fn widen(v: f64) -> Self {
        let bits = v.to_bits();
        let e = (bits >> 52) & 0x7ff;
        let sign = ((bits >> 63) as u16) << 15;
        if bits << 1 == 0 {
            return Self {
                significand: 0,
                sign_exp: sign,
            };
        }
        if e != 0 && e != 0x7ff {
            return Self {
                significand: (bits << 11) | (1 << 63),
                sign_exp: sign | (e as u16 + (16383 - 1023)),
            };
        }
        let mut out = MaybeUninit::<Self>::uninit();
        unsafe {
            asm!("fld qword ptr [{v}]", "fstp tbyte ptr [{out}]",
                v = in(reg) &v, out = in(reg) out.as_mut_ptr(),
                out("st(0)") _, options(nostack, preserves_flags));
            out.assume_init()
        }
    }
    #[inline]
    pub fn narrow(self) -> f64 {
        let mut v = 0.0;
        unsafe {
            asm!("fld tbyte ptr [{v}]", "fstp qword ptr [{out}]",
                v = in(reg) &self, out = in(reg) &mut v,
                out("st(0)") _, options(nostack, preserves_flags));
        }
        v
    }
    // The derivative and the resulting correction are doubles. Keep the
    // difference and quotient in x87 registers through the final rounding.
    #[inline]
    pub fn root_step(self, rhs: Self, dx: f64) -> f64 {
        let mut out = 0.;
        unsafe {
            asm!("fld tbyte ptr [{rhs}]", "fld tbyte ptr [{lhs}]", "fsubp",
                "fdiv qword ptr [{dx}]", "fstp qword ptr [{out}]",
                lhs = in(reg) &self, rhs = in(reg) &rhs, dx = in(reg) &dx, out = in(reg) &mut out,
                out("st(0)") _, out("st(1)") _, options(nostack, preserves_flags));
        }
        out
    }
    #[inline]
    pub fn magnitude(self) -> Self {
        Self {
            sign_exp: self.sign_exp & 0x7fff,
            ..self
        }
    }
    #[inline]
    pub fn square_root(self) -> Self {
        let mut out = MaybeUninit::<Self>::uninit();
        unsafe {
            asm!("fld tbyte ptr [{a}]", "fsqrt", "fstp tbyte ptr [{out}]",
                a = in(reg) &self, out = in(reg) out.as_mut_ptr(),
                out("st(0)") _, options(nostack, preserves_flags));
            out.assume_init()
        }
    }
    #[inline]
    pub fn is_integral(self) -> bool {
        let e = self.sign_exp & 0x7fff;
        match e.checked_sub(0x3fff) {
            None => self.significand == 0,
            Some(power @ 0..=62) => self.significand << (power + 1) == 0,
            _ => !self.nan(),
        }
    }
    #[inline]
    fn nan(self) -> bool {
        self.sign_exp & 0x7fff == 0x7fff && self.significand != 1u64 << 63
    }
}

// All native inputs and arithmetic results use canonical x87 encodings.
// Their sign and lexicographic exponent/significand order give IEEE comparisons.
impl PartialEq for Extended {
    #[inline]
    fn eq(&self, b: &Self) -> bool {
        self.significand == b.significand
            && ((self.sign_exp == b.sign_exp && !self.nan())
                || (self.significand == 0 && (self.sign_exp | b.sign_exp) & 0x7fff == 0))
    }
}
impl PartialOrd for Extended {
    #[inline]
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        if self.nan() || b.nan() {
            return None;
        }
        let a = (self.sign_exp & 0x7fff, self.significand);
        let v = (b.sign_exp & 0x7fff, b.significand);
        let sign = self.sign_exp >> 15;
        if sign != b.sign_exp >> 15 {
            return Some(if a == (0, 0) && v == (0, 0) {
                Ordering::Equal
            } else if sign != 0 {
                Ordering::Less
            } else {
                Ordering::Greater
            });
        }
        Some(if sign == 0 { a.cmp(&v) } else { v.cmp(&a) })
    }
}

macro_rules! binary {
    ($trait:ident,$method:ident,$instruction:literal) => {
        impl $trait for Extended {
            type Output = Self;
            #[inline]
            fn $method(self, b: Self) -> Self {
                let mut out = MaybeUninit::<Self>::uninit();
                unsafe {
                    asm!("fld tbyte ptr [{a}]", "fld tbyte ptr [{b}]", $instruction, "fstp tbyte ptr [{out}]",
                        a = in(reg) &self, b = in(reg) &b, out = in(reg) out.as_mut_ptr(),
                        out("st(0)") _, out("st(1)") _, options(nostack, preserves_flags));
                    out.assume_init()
                }
            }
        }
    }
}
binary!(Add, add, "faddp");
binary!(Sub, sub, "fsubp");
binary!(Mul, mul, "fmulp");
binary!(Div, div, "fdivp");
impl Neg for Extended {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self {
            sign_exp: self.sign_exp ^ 0x8000,
            ..self
        }
    }
}

// The SysV x86-64 ABI passes long doubles on the stack in 16-byte slots
// and returns one in st(0). Rust has no x87 ABI type. Keep the actual
// transcendental operations in the same system libm as the original solver.
unsafe extern "C" {
    fn logl();
    fn log10l();
    fn expl();
    fn powl();
    fn atan2l();
    fn sinl();
    fn cosl();
    fn tanl();
    fn floorl();
    fn scalbnl();
}

impl Extended {
    // Call only the libm symbols above. The extra slot is ignored by unary
    // functions. scalbnl receives its integer exponent in edi.
    unsafe fn libm(self, f: unsafe extern "C" fn(), b: Self, exponent: i32) -> Self {
        let mut out = MaybeUninit::<Self>::uninit();
        asm!(
            "sub rsp, 32",
            "fld tbyte ptr [{a}]",
            "fstp tbyte ptr [rsp]",
            "fld tbyte ptr [{b}]",
            "fstp tbyte ptr [rsp + 16]",
            "call {f}",
            "add rsp, 32",
            "fstp tbyte ptr [r12]",
            a = in(reg) &self, b = in(reg) &b, f = in(reg) f,
            in("edi") exponent, in("r12") out.as_mut_ptr(),
            clobber_abi("C"),
        );
        out.assume_init()
    }

    pub fn transcendental(self, op: u8, b: Self) -> Self {
        let zero = Self::widen(0.);
        let f = match op {
            b'l' => logl,
            b'E' => expl,
            b'^' => powl,
            b'S' => sinl,
            b'C' => cosl,
            b'T' => tanl,
            b'F' => floorl,
            b'A' if self == zero && b == zero => return zero,
            b'A' => atan2l,
            b'g' => return unsafe { self.libm(log10l, b, 0).libm(floorl, b, 0) },
            _ => unreachable!(),
        };
        unsafe { self.libm(f, b, 0) }
    }

    fn scale(self, n: i32) -> Self {
        unsafe { self.libm(scalbnl, self, n) }
    }

    // The original derivative uses long-double intermediates even for
    // binary64 searches. Normalize first to avoid squaring an extreme value.
    pub fn angle_slope(self, b: Self, da: f64, db: f64) -> Result<f64, i16> {
        let zero = Self::widen(0.);
        let a = self.magnitude();
        let scale = if a > b.magnitude() { a } else { b.magnitude() };
        if scale == zero || scale.sign_exp == 0x7fff || (self == zero && b < zero && da != 0.) {
            return Err(-22);
        }
        let shift = if scale.sign_exp == 0 {
            16381 + scale.significand.leading_zeros() as i32
        } else {
            16382 - i32::from(scale.sign_exp)
        };
        let (y, x) = (self.scale(shift), b.scale(shift));
        let cross = x * Self::widen(da) - y * Self::widen(db);
        let d = (cross / (x * x + y * y)).scale(shift).narrow();
        if !d.is_finite() {
            Err(-22)
        } else if cross != zero && d == 0. {
            Err(-23)
        } else {
            Ok(d)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_math_keeps_precision_and_argument_order() {
        let x = Extended::widen;
        let one = x(1.);
        let tiny = x(2_f64.powi(-63));
        assert_eq!(
            (one + tiny).transcendental(b'l', one).narrow(),
            tiny.narrow()
        );
        assert!(x(2.).transcendental(b'^', x(3.)) == x(8.));
        assert!(x(-0.).transcendental(b'A', x(-0.)) == x(0.));
        assert_eq!(x(1.).angle_slope(x(1.), 1., 0.), Ok(0.5));
        assert_eq!(x(0.).angle_slope(x(-1.), 1., 0.), Err(-22));
        for exp in [-1000, 1000] {
            let value = 2f64.powi(exp);
            assert_eq!(x(value).angle_slope(x(value), value, 0.), Ok(0.5));
        }
        let least = Extended {
            significand: 1,
            sign_exp: 0,
        };
        assert_eq!(least.angle_slope(least, 1., 0.), Err(-22));
    }

    #[test]
    fn widening_and_order_agree_with_binary64_at_boundaries() {
        let values = [
            f64::NEG_INFINITY,
            -1.,
            -0.,
            0.,
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            1.,
            f64::MAX,
            f64::INFINITY,
            f64::NAN,
        ];
        for a in values {
            let x = Extended::widen(a);
            assert_eq!(x.narrow().to_bits(), a.to_bits());
            assert_eq!(x.is_integral(), a == a.floor());
            for b in values {
                let y = Extended::widen(b);
                assert_eq!(x == y, a == b);
                assert_eq!(x.partial_cmp(&y), a.partial_cmp(&b));
            }
        }
        let one = Extended::widen(1.);
        let next = one + Extended::widen(2_f64.powi(-63));
        assert!(next > one && !next.is_integral());
        assert_eq!(next.narrow(), 1.);
        assert_eq!((next - one).narrow(), 2_f64.powi(-63));
    }
}
