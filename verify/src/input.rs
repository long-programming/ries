//! Parse CLI values directly in the selected native representation.
use crate::scalar::{native_precision, Extended, Machine, Real};
use crate::stack::Raw;
use crate::{format::render, Decimal};
use std::{ffi::CStr, mem::MaybeUninit};

pub enum Bound {
    Minimum,
    Maximum,
    Cycles,
    Scale,
}

#[repr(C)]
pub struct Inputs {
    pub(crate) target: Raw,
    pub(crate) minimum: Raw,
    pub(crate) maximum: Raw,
    pub(crate) scale: Raw,
    pub(crate) cycles: Raw,
}

fn scan(m: &Machine, text: &CStr) -> Option<Raw> {
    if m.format == 1 {
        let mut x = 0_f64;
        let count = unsafe { libc::sscanf(text.as_ptr(), c"%lf".as_ptr(), &mut x as *mut f64) };
        (count == 1).then(|| Raw::new(x))
    } else {
        Some(Raw::new(Extended::parse(text)?))
    }
}

const PI: &CStr = c"3.14159265358979323846264338327950288419716";

impl Machine {
    pub fn print_constants(&self, digits: usize, emit: crate::report::Output) {
        for (i, (name, reference)) in [
            ("phi", c"1.61803398874989484820458683436563811772030"),
            ("e", c"2.71828182845904523536028747135266249775724"),
            ("pi", PI),
        ]
        .into_iter()
        .enumerate()
        {
            let expected = scan(self, reference).unwrap();
            native_precision!(self, N, {
                let value = N::load(self.constants[i], self);
                let check = N::load(expected, self);
                let delta = crate::report::number((check - value).double(), c"%.*g", 6);
                let show = |v| render(self, v, 100, 0, digits.clamp(1, 35));
                let line = format!(
                    "init_num: k_{name} {} chk {} diff {delta}\n",
                    show(value),
                    show(check)
                );
                emit(line.as_ptr(), line.len());
            })
        }
    }

    pub fn configure(
        &mut self,
        inputs: &mut Inputs,
        restrictions: [i16; 3],
        has_target: bool,
        loss: f64,
        trace: bool,
    ) {
        let [class, exp, trig] = restrictions;
        self.x = inputs.target;
        self.exp_restrict = exp;
        self.trig_restrict = trig;
        self.trace = u8::from(trace);
        self.constants[3] = inputs.scale;
        self.constants[4] = inputs.cycles;
        self.constants[5] = scan(self, c"0.99999").unwrap();
        self.constants[6] = scan(self, c"-0.367879441171442321595523770161460867445811").unwrap();
        let pi = scan(self, PI).unwrap();
        native_precision!(self, N, {
            self.default_scale = u8::from(N::load(self.constants[3], self) == N::load(pi, self));
            self.x_tag = crate::operations::init_constants::<N>(
                self,
                has_target.then_some(&inputs.target),
                class,
                loss,
            );
        });
        inputs.scale = self.constants[3];
    }
}

pub struct Target {
    pub digits: String,
    pub value: f64,
    pub magnitude: i32,
    pub too_large: bool,
    pub pi_units: bool,
}

impl Inputs {
    const ZERO: Raw = Raw([MaybeUninit::new(0); 16]);
    pub const EMPTY: Self = Self {
        target: Self::ZERO,
        minimum: Self::ZERO,
        maximum: Self::ZERO,
        scale: Self::ZERO,
        cycles: Self::ZERO,
    };

    pub fn initialize(&mut self, m: &Machine) {
        native_precision!(m, N, {
            self.target = N::new(1., m).pack();
            self.minimum = N::new(-9.9e99, m).pack();
            self.maximum = N::new(9.9e99, m).pack();
            self.cycles = self.target;
        })
    }

    pub fn pi_units(&mut self) {
        self.scale = Self::ZERO;
    }

    // Use a neighboring decimal to detect when --mad's last digit rounds away.
    pub fn read_target(&mut self, m: &Machine, decimal: Decimal) -> Option<f64> {
        let mut bytes = decimal.text.into_bytes();
        bytes.push(0);
        let last = decimal.last_digit;
        if !bytes.get(last)?.is_ascii_digit() {
            return None;
        }
        let exact_zero = !bytes[..=last].iter().any(|b| matches!(b, b'1'..=b'9'));
        let target = scan(m, CStr::from_bytes_with_nul(&bytes).ok()?)?;
        bytes[last] = if bytes[last] == b'0' {
            b'1'
        } else {
            bytes[last] - 1
        };
        let neighbor = scan(m, CStr::from_bytes_with_nul(&bytes).ok()?)?;
        native_precision!(m, N, {
            let value = N::load(target, m);
            let next = N::load(neighbor, m);
            let inf = N::new(f64::INFINITY, m);
            if value.abs() >= inf || (!exact_zero && value == N::new(0., m)) {
                return None;
            }
            self.target = target;
            Some(if next.abs() < inf {
                (next - value).abs().double()
            } else {
                0.
            })
        })
    }

    pub fn startup(&self, m: &Machine) -> (bool, bool, bool) {
        native_precision!(m, N, {
            let scale = N::load(self.scale, m);
            (
                scale == N::load(m.constants[2], m),
                scale == N::new(1., m),
                N::load(self.target, m) == N::new(0., m),
            )
        })
    }

    // Keep all tests near representable boundaries in the search precision.
    // The displayed value and -i cutoff use the unshifted target.
    pub fn shift(&mut self, m: &mut Machine, half: f64, max_int: f64, precision: i32) -> Target {
        let result = native_precision!(m, N, {
            let num = |x| N::new(x, m);
            let original = N::load(self.target, m);
            let offset = num(half);
            let center = original + if original < num(0.) { -offset } else { offset };
            self.target = center.pack();
            Target {
                digits: render(m, original, 100, 0, precision.clamp(1, 35) as usize),
                value: center.double(),
                magnitude: i32::from(center.abs() > num(1.)) - i32::from(center.abs() < num(0.25)),
                too_large: original.abs() > num(max_int),
                pi_units: N::load(self.scale, m) == N::load(m.constants[2], m),
            }
        });
        m.x = self.target;
        result
    }

    pub fn limits(&self, m: &Machine, margin: f64, distance: f64) -> (bool, bool, bool) {
        native_precision!(m, N, {
            let num = |x| N::new(x, m);
            let x = N::load(self.target, m);
            (
                num(margin) >= num(1.) / x.abs(),
                num(x.double().abs()) / num(margin) >= num(1e15),
                num(distance) < num(0.001) * x,
            )
        })
    }

    pub fn set(
        &mut self,
        m: &Machine,
        bound: Bound,
        text: &CStr,
        digits: i32,
    ) -> Result<String, InputError> {
        let raw = scan(m, text).ok_or(InputError::Number)?;
        native_precision!(m, N, {
            let v = N::load(raw, m);
            let zero = N::new(0., m);
            let hundred = N::new(100., m);
            match bound {
                Bound::Minimum if v < N::load(self.maximum, m) => self.minimum = raw,
                Bound::Maximum if v > N::load(self.minimum, m) => self.maximum = raw,
                Bound::Cycles if v > zero && v <= hundred => self.cycles = raw,
                Bound::Scale if v >= zero && v < hundred => self.scale = raw,
                _ => return Err(InputError::Range),
            }
            let shown = if matches!(bound, Bound::Cycles) {
                v * N::new(0.5, m)
            } else {
                v
            };
            Ok(render(m, shown, 100, 0, digits.clamp(1, 35) as usize))
        })
    }
}

pub enum InputError {
    Number,
    Range,
}
