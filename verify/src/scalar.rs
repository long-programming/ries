//! Select binary64 or the target's extended arithmetic once per search loop.
use crate::stack::Raw;
use std::{
    mem::MaybeUninit,
    ops::{Add, Div, Mul, Neg, Sub},
};

#[cfg(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
))]
pub(crate) use crate::extended::Extended;
#[cfg(not(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
)))]
pub(crate) use crate::native::software::Extended;

pub struct Machine {
    pub(crate) constants: [Raw; 19],
    pub(crate) x: Raw,
    pub x_tag: i16,
    pub(crate) tags: [i16; 3],
    pub(crate) exp_restrict: i16,
    pub(crate) trig_restrict: i16,
    pub(crate) default_scale: u8,
    pub(crate) format: u8,
    pub(crate) trace: u8,
    pub(crate) extras: Vec<(&'static crate::Constant, Raw)>,
}

impl Machine {
    pub const fn new(double: bool) -> Self {
        let zero = Raw([MaybeUninit::new(0); 16]);
        Self {
            constants: [zero; 19],
            x: zero,
            x_tag: 0,
            tags: [0; 3],
            exp_restrict: 0,
            trig_restrict: 0,
            default_scale: 0,
            format: if double { 1 } else { 2 },
            trace: 0,
            extras: Vec::new(),
        }
    }
    pub const fn value_bytes(&self) -> usize {
        if self.format == 1 {
            size_of::<f64>()
        } else {
            Extended::STORED_BYTES
        }
    }
    pub const fn mantissa_bits(&self) -> i32 {
        if self.format == 1 {
            f64::MANTISSA_DIGITS as i32
        } else {
            Extended::BITS as i32
        }
    }

    #[inline]
    pub fn variable(&self) -> Raw {
        self.x
    }
}

// Select the numeric type once per native entry, outside the loops.
macro_rules! native_precision {
    ($machine:expr, $number:ident, $body:expr) => {
        if $machine.format == 1 {
            type $number = f64;
            $body
        } else {
            type $number = $crate::scalar::Extended;
            $body
        }
    };
}
pub(crate) use native_precision;

const POWER_SLOTS: usize = 2048;

#[derive(Default)]
pub(crate) struct MathCache {
    angle: Option<[Extended; 3]>,
    powers: Vec<[Extended; 3]>,
}

impl crate::Stack<'_> {
    // Optional workspace for repeated extended powers in the search loop.
    pub fn cache_powers(&mut self) {
        let table = &mut self.cache.powers;
        if table.try_reserve_exact(POWER_SLOTS).is_ok() {
            table.resize(POWER_SLOTS, [Extended::widen(0.); 3]);
        }
    }
}

pub trait Real:
    Copy
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    fn load(raw: Raw, m: &Machine) -> Self;
    fn pack(self) -> Raw;
    fn new(v: f64, m: &Machine) -> Self;
    fn double(self) -> f64;
    fn correction(self, rhs: Self, dx: f64, m: &Machine) -> f64 {
        ((rhs - self) / Self::new(dx, m)).double()
    }
    fn abs(self) -> Self;
    fn integral(self, m: &Machine) -> bool;
    fn sqrt(self, m: &Machine) -> Self;
    fn math(self, op: u8, b: Self, m: &Machine) -> Self;
    fn power(self, b: Self, m: &Machine, _: &mut MathCache) -> Self {
        self.math(b'^', b, m)
    }
    fn lambert(self) -> Option<Self>;
    fn slope(self, b: Self, da: f64, db: f64, m: &Machine) -> Result<f64, i16>;
    fn sin_cos(self, m: &Machine, _: &mut MathCache) -> (Self, Self) {
        (self.math(b'S', self, m), self.math(b'C', self, m))
    }
}

impl Real for f64 {
    fn lambert(self) -> Option<Self> {
        crate::eval::lambert_w(rug::Float::with_val(160, self))
            .ok()
            .map(|w| w.to_f64())
    }

    fn slope(self, b: Self, da: f64, db: f64, _: &Machine) -> Result<f64, i16> {
        Extended::widen(self).angle_slope(Extended::widen(b), da, db)
    }
    fn math(self, op: u8, b: Self, _: &Machine) -> Self {
        match op {
            b'g' => self.log10().floor(),
            b'l' => self.ln(),
            b'E' => self.exp(),
            b'^' => self.powf(b),
            b'S' => self.sin(),
            b'C' => self.cos(),
            b'T' => self.tan(),
            b'A' if self == 0. && b == 0. => 0.,
            b'A' => self.atan2(b),
            _ => unreachable!(),
        }
    }

    fn load(raw: Raw, _: &Machine) -> Self {
        unsafe { raw.read() }
    }
    fn pack(self) -> Raw {
        Raw::new(self)
    }
    fn new(v: f64, _: &Machine) -> Self {
        v
    }
    fn double(self) -> f64 {
        self
    }
    fn sqrt(self, _: &Machine) -> Self {
        f64::sqrt(self)
    }
    fn integral(self, _: &Machine) -> bool {
        self == self.floor()
    }
    fn abs(self) -> Self {
        self.abs()
    }
}

impl Real for Extended {
    fn sin_cos(self, m: &Machine, cache: &mut MathCache) -> (Self, Self) {
        // Sine and cosine often visit the same argument consecutively.
        // Numeric equality conflates signed zeros, so recompute those.
        if let Some([a, sin, cos]) = cache.angle {
            if self == a && a != Self::widen(0.) {
                return (sin, cos);
            }
        }
        let (sin, cos) = (self.math(b'S', self, m), self.math(b'C', self, m));
        cache.angle = Some([self, sin, cos]);
        (sin, cos)
    }
    fn power(self, b: Self, m: &Machine, cache: &mut MathCache) -> Self {
        if cache.powers.is_empty() || self == Self::widen(0.) {
            return self.math(b'^', b, m);
        }
        // Only the slot selection rounds to binary64. A collision or a
        // near miss must still compare both operands at native precision.
        let hash = (self.double().to_bits() ^ b.double().to_bits().rotate_left(9))
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let i = (hash >> (64 - POWER_SLOTS.ilog2())) as usize;
        let entry = &mut cache.powers[i];
        if entry[0] == self && entry[1] == b {
            return entry[2];
        }
        let value = self.math(b'^', b, m);
        *entry = [self, b, value];
        value
    }
    fn slope(self, b: Self, da: f64, db: f64, _: &Machine) -> Result<f64, i16> {
        self.angle_slope(b, da, db)
    }
    fn math(self, op: u8, b: Self, _: &Machine) -> Self {
        self.transcendental(op, b)
    }
    fn lambert(self) -> Option<Self> {
        self.principal_w()
    }
    fn load(raw: Raw, _: &Machine) -> Self {
        unsafe { raw.read() }
    }
    fn pack(self) -> Raw {
        Raw::new(self)
    }
    #[inline]
    fn new(v: f64, _: &Machine) -> Self {
        Self::widen(v)
    }
    fn double(self) -> f64 {
        self.narrow()
    }
    fn correction(self, rhs: Self, dx: f64, _: &Machine) -> f64 {
        self.root_step(rhs, dx)
    }
    fn sqrt(self, _: &Machine) -> Self {
        self.square_root()
    }
    fn integral(self, _: &Machine) -> bool {
        self.is_integral()
    }
    fn abs(self) -> Self {
        self.magnitude()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memoized_math_keeps_native_operands_and_signed_zeros() {
        let m = Machine::new(false);
        let x = Extended::widen;
        let mut stack = crate::Stack::new(8, None);
        stack.cache_powers();
        let cache = &mut stack.cache;
        let one = x(1.);
        let near = one + x(2_f64.powi(-63));
        assert!(one != near && one.narrow() == near.narrow());
        for (a, b) in [
            (one, x(2.)),
            (near, x(2.)),
            (one, x(2.)),
            (x(8.), one),
            (x(8.), near),
            (x(8.), one),
        ] {
            let expected = a.math(b'^', b, &m);
            for _ in 0..2 {
                assert!(a.power(b, &m, cache) == expected);
            }
        }
        for a in [one, near, near, x(0.), x(-0.), x(0.)] {
            let (sin, cos) = a.sin_cos(&m, cache);
            assert!(sin == a.math(b'S', a, &m) && cos == a.math(b'C', a, &m));
            if a == x(0.) {
                assert_eq!(sin.narrow().to_bits(), a.narrow().to_bits());
                assert_eq!(
                    a.power(x(3.), &m, cache).narrow().to_bits(),
                    a.narrow().to_bits()
                );
            }
        }
    }

    #[test]
    fn system_math_keeps_precision_and_argument_order() {
        let x = Extended::widen;
        let one = x(1.);
        let tiny = x(2_f64.powi(1 - Machine::new(false).mantissa_bits()));
        assert!(one + tiny / x(2.) == one);
        assert!(one + tiny > one);
        assert!(Extended::parse(c"1.0000000000000000001").unwrap() > one);
        assert!(Extended::parse(c" -0x1.0000000000000002p1x").unwrap() < x(-2.));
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
        let least = crate::native::powi(x(0.5), 16381 + Extended::BITS as i32, one);
        assert!(least > x(0.) && least / x(2.) == x(0.));
        let sub = Extended::parse(c"1e-4940").unwrap();
        assert!(sub > x(0.) && sub + sub > sub);
        assert_eq!(sub.angle_slope(sub, 1., 0.), Err(-22));
        assert!(Extended::parse(c"1e-5500").unwrap() == x(0.));
        assert!(Extended::parse(c"1e5000").unwrap() == x(f64::INFINITY));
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
            if a.is_nan() {
                assert!(x.narrow().is_nan()); // MPFR can canonicalize the NaN sign.
            } else {
                assert_eq!(x.narrow().to_bits(), a.to_bits());
            }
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
