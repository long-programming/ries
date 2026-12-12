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
    #[cfg(test)]
    pub const ONE: Self = Self {
        significand: 1 << 63,
        sign_exp: 0x3fff,
    };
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let one = Extended::ONE;
        let next = one + Extended::widen(2_f64.powi(-63));
        assert!(next > one && !next.is_integral());
        assert_eq!(next.narrow(), 1.);
        assert_eq!((next - one).narrow(), 2_f64.powi(-63));
    }
}
