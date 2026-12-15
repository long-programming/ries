//! RIES expression search and high-precision candidate verification.
mod catalog;
pub use catalog::{Constant, Relation, CATALOG, DISCOVERY, SLOTS};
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
mod input;
mod interpreter;
mod matching;
mod messages;
mod native;
mod operations;
#[cfg(all(feature = "profile-verifier", target_os = "linux"))]
#[path = "../../harness/profile-verifier.rs"]
mod profile;
mod promote;
mod report;
mod results;
mod roots;
mod rules;
mod scalar;
mod search;
mod select;
mod settings;
mod solve;
mod stack;
mod structure;
mod symbols;
mod target;
mod timing;
mod walk;
pub use decimal::Decimal;
pub use display::Symbols;
pub use eval::eval;
use eval::{eval_with_angles, Angles};
pub use index::ExprIndex;
pub use input::{Bound, InputError, Inputs, Target};
pub use interpreter::Evaluation;
pub use matching::Matching;
pub use messages::{search_advice, search_exhausted, target_banner};
pub use promote::{Outcome, Promotion, Stop};
pub use report::{
    diag, emit, number, print_help, print_progress, print_summary, print_version, short, Legend,
    SearchStats,
};
pub use results::{Match, MatchKind, SearchError, StopReason};
pub use rug::Float;
pub use rules::pruning_rules;
pub use scalar::Machine;
pub use search::{Destination, Run};
pub use select::Alphabet;
pub use settings::{Settings, BLOCK_BYTES, MAX_ELEN, MAX_FIND_EXPR, MAX_THREADS};
pub use stack::{Raw, Stack};
pub use symbols::{Registry, Restriction, Symbol, MAX_NAME, MAX_WEIGHT};
pub use walk::{Checks, Counters, Engine, Pass};

impl Inputs {
    pub fn bounds(&self) -> (Raw, Raw) {
        (self.minimum, self.maximum)
    }
}

pub struct Verifier {
    history: history::History,
    last: [Vec<u8>; 2],
    target: Float,
    angles: Angles,
    extras: Vec<Constant>,
    trig_scale: Option<Float>,
    match_radius: Option<Float>,
    best: Option<(Float, i32)>,
}

impl Verifier {
    pub fn new(text: &str, match_digits: bool, scale: Option<&str>) -> Option<Self> {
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
            extras: Vec::new(),
            trig_scale,
            match_radius,
            history: history::History::default(),
            last: Default::default(),
            best: None,
        })
    }

    fn offset(&mut self, lhs: &str, rhs: &str, seed: f64) -> Option<Float> {
        self.offset_at(lhs, rhs, seed, self.target.prec())
    }

    fn offset_at(&mut self, lhs: &str, rhs: &str, seed: f64, bits: u32) -> Option<Float> {
        let mut eval = |expr, x: &Float| {
            eval_with_angles(
                expr,
                x,
                self.trig_scale.as_ref(),
                Some(&mut self.angles),
                &self.extras,
            )
            .ok()
        };
        let target = &self.target;
        let constant = !rhs.contains('x');
        if lhs == "x" && constant {
            return Some(eval(rhs, target)? - target);
        }
        let mut x = Float::with_val(bits, target) + seed;
        let constant_rhs = if constant { Some(eval(rhs, &x)?) } else { None };
        let mut residual = |x: &Float| {
            let right = match &constant_rhs {
                Some(value) => value.clone(),
                None => eval(rhs, x)?,
            };
            Some((eval(lhs, x)? - &right, right))
        };

        // Use two distinct samples to reject locally constant identities.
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
                let bound = right.abs().max(&Float::with_val(bits, 1)) >> (target.prec() - 32);
                // Rounding a nonzero correction into the target is ambiguous.
                if &x == target && !value.is_zero() {
                    return None;
                }
                // Near a pole, rounding x can amplify the residual even after
                // the step converges. Retry once with extra working precision
                // and the same residual bound, including a fresh constant RHS.
                if value.abs() > bound {
                    if bits != target.prec() {
                        return None;
                    }
                    return self.offset_at(lhs, rhs, seed, bits.checked_add(64)?);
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
    ) -> Option<(Decision, Float)> {
        let delta = self.offset(lhs, rhs, seed)?;
        let native = delta.to_f64();
        if !native.is_finite() || (native == 0.0 && !delta.is_zero()) {
            return None;
        }
        let score = &*delta.as_abs();
        let outside_window = match &self.match_radius {
            Some(radius) => score > radius,
            None => *score > limits.maximum,
        };
        if outside_window || *score < limits.minimum {
            return None;
        }
        let mut decision = Decision::Record;
        if limits.refine != 0 {
            if let Some((best, cost)) = &self.best {
                // Account for rounding the roots before subtracting their common
                // target. A genuine numerical zero takes precedence over a near hit.
                let gap = (score.clone() - best).abs();
                let scale = self.target.clone().abs().max(best).max(score);
                let tie =
                    score.is_zero() == best.is_zero() && gap <= (scale >> (self.target.prec() - 8));
                if tie && limits.complexity < *cost {
                    decision = Decision::Simpler;
                } else if tie || score >= best {
                    return None;
                }
            }
            self.best = Some((score.clone(), limits.complexity));
        }
        Some((decision, delta))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Decision {
    Record,
    Simpler,
}

struct Limits {
    minimum: f64,
    maximum: f64,
    complexity: i32,
    refine: i32,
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
        assert_eq!(first.to_f64(), 0.5);
        assert_eq!(
            v.consider("x", "1", 0.5, &limits(25)),
            Some((Decision::Record, Float::with_val(256, 0.5)))
        );
        assert_eq!(
            v.consider("x", "1", 0.5, &limits(19)),
            Some((Decision::Simpler, Float::with_val(256, 0.5)))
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
            Some((Decision::Record, Float::with_val(256, 0)))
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
        for n in [
            "0.2",
            "-0.25",
            "-0.36787944117144232159552377016146",
            "20",
            "1e-300",
            "1e300",
            "1e4000",
        ] {
            let z = Float::with_val(256, Float::parse(n).unwrap());
            let w = eval("xW", &z, None).unwrap();
            assert!(w >= -1);
            assert!(((w.clone() * w.exp() - &z) / &z).abs() < 1e-60, "{n}");
        }
    }
}
