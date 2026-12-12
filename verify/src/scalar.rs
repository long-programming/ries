//! Arithmetic in the configured C search precision. The host math callback
//! selects the same transcendental library as the command-line build.
use crate::stack::{Operand, Raw};
use std::{
    cmp::Ordering,
    ops::{Add, Div, Mul, Neg, Sub},
};

type Math = unsafe extern "C" fn(i32, *const Raw, *const Raw, *mut Raw) -> i32;
type Angle = unsafe extern "C" fn(*const Raw, *const Raw, f64, f64, *mut f64) -> i32;
type Trace = unsafe extern "C" fn(u8, i32, *const Operand, *const Operand, *const Operand);

#[repr(C)]
pub struct Machine {
    pub constants: [Raw; 19],
    x: *const u8,
    pub x_tag: *const i16,
    pub tags: [i16; 3],
    pub exp_restrict: i16,
    pub trig_restrict: i16,
    pub default_scale: u8,
    pub format: u8,
    native_bytes: usize,
    math: Option<Math>,
    angle: Option<Angle>,
    pub trace: Option<Trace>,
}

impl Machine {
    #[inline]
    pub fn variable(&self) -> Raw {
        let mut value = Raw::new(0_u128);
        unsafe {
            std::ptr::copy_nonoverlapping(self.x.cast(), value.0.as_mut_ptr(), self.native_bytes);
        }
        value
    }
}

// Select the numeric type once per native entry, outside the loops.
macro_rules! native_precision {
    ($machine:expr, $number:ident, $body:expr) => {
        match $machine.format {
            1 => {
                type $number = f64;
                $body
            }
            #[cfg(all(
                target_arch = "x86_64",
                target_os = "linux",
                target_env = "gnu",
                target_pointer_width = "64"
            ))]
            2 => {
                type $number = $crate::extended::Extended;
                $body
            }
            _ => {
                type $number = $crate::scalar::Portable;
                $body
            }
        }
    };
}
pub(crate) use native_precision;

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
    fn integral(self, m: &Machine) -> bool {
        self == self.math(b'F', self, m)
    }
    fn sqrt(self, m: &Machine) -> Self {
        self.math(b'q', self, m)
    }
    fn native(self, op: u8, b: Self) -> Self;
    fn slope(self, b: Self, da: f64, db: f64, m: &Machine) -> Result<f64, i16> {
        if let Some(angle) = m.angle {
            let mut d = 0.;
            let code = unsafe { angle(&self.pack(), &b.pack(), da, db, &mut d) };
            return if code == 0 { Ok(d) } else { Err(code as i16) };
        }
        #[cfg(all(
            target_arch = "x86_64",
            target_os = "linux",
            target_env = "gnu",
            target_pointer_width = "64"
        ))]
        {
            use crate::extended::Extended;
            let widen = |v: Self| {
                if m.format == 1 {
                    Extended::widen(v.double())
                } else {
                    unsafe { v.pack().read::<Extended>() }
                }
            };
            widen(self).angle_slope(widen(b), da, db)
        }
        #[cfg(not(all(
            target_arch = "x86_64",
            target_os = "linux",
            target_env = "gnu",
            target_pointer_width = "64"
        )))]
        unreachable!()
    }
    fn sin_cos(self, m: &Machine) -> (Self, Self) {
        let Some(math) = m.math else {
            return (self.native(b'S', self), self.native(b'C', self));
        };
        let a = self.pack();
        let mut pair = [Raw::new(0_u128); 2];
        unsafe {
            math(i32::from(b'B'), &a, &a, pair.as_mut_ptr());
        }
        (Self::load(pair[0], m), Self::load(pair[1], m))
    }
    #[inline]
    fn math(self, op: u8, b: Self, m: &Machine) -> Self {
        let Some(math) = m.math else {
            return self.native(op, b);
        };
        let mut out = Raw::new(0_u128);
        unsafe {
            math(i32::from(op), &self.pack(), &b.pack(), &mut out);
        }
        Self::load(out, m)
    }
}

impl Real for f64 {
    fn native(self, op: u8, b: Self) -> Self {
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
            b'W' => 0.,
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

#[cfg(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
))]
impl Real for crate::extended::Extended {
    fn native(self, op: u8, b: Self) -> Self {
        if op == b'W' {
            Self::widen(0.)
        } else {
            self.transcendental(op, b)
        }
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

// The platform adapter handles arithmetic for other native representations,
// including IEEE binary128. No conversion to f64 occurs between operations.
#[derive(Copy, Clone)]
pub struct Portable {
    value: Raw,
    apply: Math,
}
impl Portable {
    fn operation(self, code: u8, b: Self) -> Self {
        let mut out = Raw::new(0_u128);
        unsafe {
            (self.apply)(i32::from(code), &self.value, &b.value, &mut out);
        }
        Self { value: out, ..self }
    }
}
impl Real for Portable {
    fn native(self, op: u8, b: Self) -> Self {
        self.operation(op, b)
    }
    fn load(value: Raw, m: &Machine) -> Self {
        Self {
            value,
            apply: m.math.unwrap(),
        }
    }
    fn pack(self) -> Raw {
        self.value
    }
    fn new(v: f64, m: &Machine) -> Self {
        let x = Self::load(Raw::new(v), m);
        x.operation(b'd', x)
    }
    fn double(self) -> f64 {
        unsafe { self.operation(b'D', self).value.read() }
    }
    fn abs(self) -> Self {
        self.operation(b'|', self)
    }
}
impl PartialOrd for Portable {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        let mut unused = Raw::new(0_u128);
        match unsafe { (self.apply)(i32::from(b'?'), &self.value, &b.value, &mut unused) } {
            -1 => Some(Ordering::Less),
            0 => Some(Ordering::Equal),
            1 => Some(Ordering::Greater),
            _ => None,
        }
    }
}
impl PartialEq for Portable {
    fn eq(&self, b: &Self) -> bool {
        self.partial_cmp(b) == Some(Ordering::Equal)
    }
}
macro_rules! binary {
    ($trait:ident,$method:ident,$op:expr) => {
        impl $trait for Portable {
            type Output = Self;
            fn $method(self, rhs: Self) -> Self {
                self.operation($op, rhs)
            }
        }
    };
}
binary!(Add, add, b'+');
binary!(Sub, sub, b'-');
binary!(Mul, mul, b'*');
binary!(Div, div, b'/');
impl Neg for Portable {
    type Output = Self;
    fn neg(self) -> Self {
        self.operation(b'n', self)
    }
}
