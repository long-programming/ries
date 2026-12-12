//! High-precision verification at the C search engine's promotion boundary.
pub mod cli;
mod decimal;
mod display;
mod eval;
#[cfg(all(
    target_arch = "x86_64",
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64"
))]
mod extended;
mod format;
mod forms;
mod history;
mod index;
mod interpreter;
mod messages;
mod native;
mod operations;
mod profile;
mod report;
mod rules;
mod scalar;
mod select;
mod solve;
mod stack;
mod structure;
mod walk;
use decimal::Decimal;
pub use eval::eval;
use eval::{eval_with_angles, Angles};
pub use messages::{search_advice, search_exhausted};
pub use report::print_progress;
use rug::Float;
use std::{
    ffi::{c_char, CStr},
    ptr,
};

pub struct Verifier {
    history: history::History,
    target: Float,
    angles: Angles,
    trig_scale: Option<Float>,
    match_radius: Option<Float>,
    best: Option<(Float, i32)>,
}

impl Verifier {
    fn new(text: &str, match_digits: bool, scale: Option<&str>) -> Option<Self> {
        let input = Decimal::parse(text)?;
        let text = &input.text;
        // Keep guard bits even for targets containing more than 77 decimal digits.
        let bits = u32::try_from(text.len().max(scale.map_or(0, str::len)))
            .ok()?
            .checked_mul(4)?
            .checked_add(64)?
            .max(256);
        let parse = |s: &str| {
            let f = Float::with_val(bits, Float::parse(s).ok()?);
            f.is_finite().then_some(f)
        };
        let mut target = parse(text)?;
        let match_radius = if match_digits {
            // --match-all-digits treats the input as a truncated decimal.
            // Construct the center shift in decimal before rounding to MPFR.
            let shift_exp = input.unit_exponent.checked_sub(1)?;
            let half_ulp = parse(&format!("5e{shift_exp}"))?;
            if target < 0 {
                target -= &half_ulp;
            } else {
                target += &half_ulp;
            }
            Some(half_ulp)
        } else {
            None
        };
        if !target.is_finite() {
            return None;
        }
        let trig_scale = match scale {
            Some(s) => Some(parse(s)?),
            None => None,
        };
        Some(Self {
            target,
            angles: Angles::default(),
            trig_scale,
            match_radius,
            history: history::History::default(),
            best: None,
        })
    }

    fn offset(&mut self, lhs: &str, rhs: &str, seed: f64) -> Option<Float> {
        let mut eval = |expr, x: &Float| {
            eval_with_angles(expr, x, self.trig_scale.as_ref(), Some(&mut self.angles)).ok()
        };
        let target = &self.target;
        let constant_rhs = if rhs.contains('x') {
            None
        } else {
            Some(eval(rhs, target)?)
        };
        if lhs == "x" {
            if let Some(value) = constant_rhs {
                return Some(value - target);
            }
        }
        let mut residual = |x: &Float| {
            let right = match &constant_rhs {
                Some(value) => value.clone(),
                None => eval(rhs, x)?,
            };
            Some((eval(lhs, x)? - &right, right))
        };

        // Use two distinct samples to reject locally constant identities.
        let mut x = target.clone() + seed;
        let bits = target.prec();
        let scale = if x.is_zero() {
            Float::with_val(bits, 1)
        } else {
            x.clone().abs()
        };
        let tolerance = scale.clone() >> (bits - 32);
        let mut previous = x.clone() + (scale >> (bits / 3));
        let (mut old_residual, _) = residual(&previous)?;
        let (mut value, mut right) = residual(&x)?;
        for _ in 0..24 {
            let difference = old_residual - &value;
            if difference.is_zero() {
                return None;
            }
            let step = (previous - &x) * &value / difference;
            previous = x.clone();
            x -= &step;
            old_residual = value.clone();
            // An MPFR step can round back to the same sample. Keep ±0 distinct.
            if x.as_ord() != previous.as_ord() {
                (value, right) = residual(&x)?;
            }
            if step.abs() <= tolerance {
                let bound = right.abs().max(&Float::with_val(bits, 1)) >> (bits - 32);
                // Rounding a nonzero correction into the target is ambiguous.
                if (&x == target && !value.is_zero()) || value.abs() > bound {
                    return None;
                }
                return Some(x - target);
            }
        }
        None
    }

    fn consider(
        &mut self,
        lhs: &str,
        rhs: &str,
        seed: f64,
        limits: &Limits,
    ) -> Option<(Decision, f64)> {
        let delta = self.offset(lhs, rhs, seed)?;
        let native = delta.to_f64();
        if !native.is_finite() || (native == 0.0 && !delta.is_zero()) {
            return None;
        }
        let score = delta.abs();
        let outside_window = match &self.match_radius {
            Some(radius) => score > *radius,
            None => score > limits.maximum,
        };
        if outside_window || score < limits.minimum {
            return None;
        }
        let mut decision = Decision::Record;
        if limits.refine != 0 {
            if let Some((best, cost)) = &self.best {
                // Account for rounding the roots before subtracting their common
                // target. A genuine numerical zero takes precedence over a near hit.
                let gap = (score.clone() - best).abs();
                let scale = self.target.clone().abs().max(best).max(&score);
                let tie =
                    score.is_zero() == best.is_zero() && gap <= (scale >> (self.target.prec() - 8));
                if tie && limits.complexity < *cost {
                    decision = Decision::Simpler;
                } else if tie || score >= *best {
                    return None;
                }
            }
            self.best = Some((score, limits.complexity));
        }
        Some((decision, native))
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Decision {
    Record = 1,
    Simpler = 2,
}

// Keep this layout in sync with verify.h.
#[repr(C)]
pub struct Limits {
    minimum: f64,
    maximum: f64,
    complexity: i32,
    refine: i32,
}

/// # Safety
/// Each non-null string must be NUL-terminated and readable for this call.
#[no_mangle]
pub unsafe extern "C" fn ries_verifier_new(
    text: *const c_char,
    match_digits: i32,
    scale: *const c_char,
) -> *mut Verifier {
    if text.is_null() {
        return ptr::null_mut();
    }
    let Ok(text) = CStr::from_ptr(text).to_str() else {
        return ptr::null_mut();
    };
    let scale = if scale.is_null() {
        None
    } else {
        let Ok(s) = CStr::from_ptr(scale).to_str() else {
            return ptr::null_mut();
        };
        Some(s)
    };
    Verifier::new(text, match_digits != 0, scale)
        .map_or(ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}

/// # Safety
/// Pass the pointer returned by ries_verifier_new at most once (or null).
#[no_mangle]
pub unsafe extern "C" fn ries_verifier_free(verifier: *mut Verifier) {
    if !verifier.is_null() {
        drop(Box::from_raw(verifier));
    }
}

/// # Safety
/// The verifier must be live and exclusively borrowed, limits must be readable,
/// both postfix strings must be NUL-terminated,
/// and offset must point to an initialized writable double.
#[no_mangle]
pub unsafe extern "C" fn ries_verify_candidate(
    verifier: *mut Verifier,
    lhs: *const u8,
    rhs: *const u8,
    limits: *const Limits,
    offset: *mut f64,
) -> i32 {
    let (Some(verifier), Some(limits), Some(offset)) =
        (verifier.as_mut(), limits.as_ref(), offset.as_mut())
    else {
        return 0;
    };
    if lhs.is_null() || rhs.is_null() {
        return 0;
    }
    let (Ok(lhs), Ok(rhs)) = (
        CStr::from_ptr(lhs.cast()).to_str(),
        CStr::from_ptr(rhs.cast()).to_str(),
    ) else {
        return 0;
    };
    if let Some((decision, delta)) = verifier.consider(lhs, rhs, *offset, limits) {
        *offset = delta;
        return decision as i32;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(complexity: i32) -> Limits {
        Limits {
            minimum: 0.,
            maximum: 1.,
            complexity,
            refine: 1,
        }
    }

    #[test]
    fn orders_in_mpfr_even_if_native_offsets_round_together() {
        let mut v = Verifier::new("0.5", false, None).unwrap();
        // 1+2^-60 and 1 have offsets that both round to 0.5 as doubles.
        let (decision, first) = v.consider("x", "1269*6+^r+", 0.5, &limits(20)).unwrap();
        assert_eq!(decision, Decision::Record);
        assert_eq!(first, 0.5);
        assert_eq!(
            v.consider("x", "1", 0.5, &limits(25)),
            Some((Decision::Record, 0.5))
        );
        assert_eq!(
            v.consider("x", "1", 0.5, &limits(19)),
            Some((Decision::Simpler, 0.5))
        );
        assert_eq!(v.consider("x", "1", 0.5, &limits(19)), None);
    }

    #[test]
    fn refinement_reevaluates_a_variable_right_hand_side() {
        let mut verifier = Verifier::new("1.01", false, None).unwrap();
        let offset = verifier.offset("x", "xs", 0.).unwrap();
        assert_eq!(offset.to_f64(), -0.01);
    }

    #[test]
    fn rejects_failed_checks_without_changing_the_incumbent() {
        let mut v = Verifier::new("1", false, None).unwrap();
        for (lhs, rhs) in [("x", "1nq"), ("x", "4"), ("x", "x")] {
            assert!(v.consider(lhs, rhs, 0., &limits(10)).is_none());
            assert!(v.best.is_none());
        }
        assert_eq!(
            v.consider("x2*", "2", 0., &limits(10)),
            Some((Decision::Record, 0.))
        );
    }

    #[test]
    fn retains_decimal_digits_and_match_all_digits_centers() {
        let text = format!("1.{}1", "0".repeat(85));
        let mut v = Verifier::new(&text, false, None).unwrap();
        assert_eq!(v.offset("x", "1", 0.).unwrap().to_f64(), -1e-86);
        for (text, rhs) in [(" 1,2e-1", "8r"), ("-0.12", "8rn")] {
            let mut v = Verifier::new(text, true, None).unwrap();
            assert!(v.offset("x", rhs, 0.).unwrap().is_zero());
        }
    }

    #[test]
    fn honors_custom_trig_scale_identity_and_real_lambert_branch() {
        let mut v = Verifier::new("1", false, Some("1")).unwrap();
        let radians = v.offset("x", "1IS", 0.).unwrap().to_f64();
        assert!((radians - (1f64.sin() - 1.0)).abs() < 1e-16);
        for n in ["0.2", "-0.25", "20"] {
            let z = Float::with_val(256, Float::parse(n).unwrap());
            let w = eval("xW", &z, None).unwrap();
            assert!((w.clone() * w.exp() - z).abs() < 1e-60);
        }
    }
}
