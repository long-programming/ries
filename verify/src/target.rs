//! Search center, pruning limits and high-precision verifier ownership.
#![forbid(unsafe_code)]
use crate::{diag, short};
use crate::{settings::*, symbols};

use crate::SearchError;
use crate::{Target, Verifier};
use std::ffi::CStr;

const DEFAULT_MARGIN: f64 = 1.0e-6;

fn margin(magnitude: f64, requested: f64) -> (f64, bool) {
    if requested > 0.0 {
        (requested, false)
    } else if magnitude * DEFAULT_MARGIN > 0.1 {
        (0.1 / magnitude, true)
    } else if magnitude < 1e-8 {
        (0.1 * magnitude, true)
    } else {
        (DEFAULT_MARGIN, false)
    }
}

impl Settings {
    fn thresholds(&mut self, target: &Target, program: Option<&CStr>) -> Result<bool, SearchError> {
        let value = target.value;
        let magnitude = value.abs();
        if program.is_none() && (!magnitude.is_finite() || magnitude == 0.0) {
            return Err(SearchError::TargetOutOfRange);
        }
        let debug = self.debug[b'z' as usize] != 0;
        let (dx, automatic) = margin(magnitude, self.derivative_margin);
        self.vanished_dx = dx;
        if automatic && program.is_some() {
            diag(format!("Auto-setting --derivative-margin {}\n", short(dx)));
        }
        let prune = dx / 1e4;
        self.overflow = magnitude / prune;
        if debug {
            diag(format!(
                "fabs(g_target) == {}; k_vanished_dx == {};\n",
                short(magnitude),
                short(dx)
            ));
            diag(format!(
                "fabs(g_target) * k_vanished_dx == {}\n",
                short(magnitude * dx)
            ));
            diag(format!(
                "k_prune_deriv == {}; p_ovr == {}\n",
                short(prune),
                short(self.overflow)
            ));
        }
        // Negative option values are fractions of the shifted center.
        let distance = |d: f64| if d < 0.0 { magnitude * -d } else { d };
        self.min_match_distance = distance(self.min_match_distance);
        self.initial_distance = distance(self.max_match_distance);
        let (invalid, risk, narrow) = self.inputs.limits(&self.machine, dx, self.initial_distance);
        if invalid {
            if let Some(name) = program {
                diag(name.to_bytes());
                diag(format!(": With this --derivative-margin option ({}) and\n  target value ({}), I cannot compute any expressions.  Either\n  use a smaller target value, or a derivative margin below {}\n\n",short(dx),short(value),short(1.0 / magnitude)));
            }
            return Err(SearchError::TargetOutOfRange);
        }
        if program.is_some() && risk && self.repeated_x() {
            let safe_target = 10.0 / DEFAULT_MARGIN;
            if self.derivative_margin > 0.0 {
                diag(format!("WARNING: Your --derivative-margin option ({})\n  is so small that RIES might report tautologies like x/x = 1. To avoid\n  this warning, use the option -Ox or give a target value smaller than\n  {}.\n\n",short(dx),short(safe_target)));
            } else {
                diag(format!("WARNING: Your target value is so large that RIES might report tautologies\n  like x/(x/3) = 3. To avoid this warning, use the option -Ox or give a\n  target value smaller than {}.\n\n",short(safe_target)));
            }
        }
        if self.debug[b'q' as usize] != 0 {
            diag(format!(
                "Initial match threshold = {}\n",
                short(self.initial_distance)
            ));
        }
        if target.magnitude != 0 {
            self.min_best_match = magnitude * 8.0 * self.precision_ulp;
            if debug {
                let size = if target.magnitude > 0 {
                    "Large"
                } else {
                    "Small"
                };
                diag(format!(
                    "{} target, setting kmbm={}\n",
                    size,
                    short(self.min_best_match)
                ));
            }
        }
        Ok(narrow)
    }

    pub(crate) fn prepare(
        &mut self,
        program: Option<&CStr>,
    ) -> Result<(bool, Verifier), SearchError> {
        let shifted = self.match_all_digits && self.mag_ulp > 0.0;
        // The banner and integer fallback use the original target. The search
        // uses its native center, while MPFR reads the user's decimal spelling.
        let half_unit = if shifted { self.mag_ulp * 0.5 } else { 0.0 };
        let target = self.inputs.shift(
            &mut self.machine,
            half_unit,
            self.max_integer,
            self.usable_digits,
        );
        self.check_integer_mode(target.too_large);
        if shifted {
            self.max_match_distance = half_unit;
            self.machine.x_tag = self.machine.x_tag.min(symbols::RATIONAL);
            if !self.wide_output {
                self.relative_x = false;
            }
        } else if self.match_all_digits && program.is_some() {
            diag("Ignoring --match-all-digits option because I could not determine\nthe magnitude of the ULP (unit in the last place).\n");
        }
        let narrow = self.thresholds(&target, program)?;
        let text = self.target.as_deref().ok_or(SearchError::InvalidTarget)?;
        let verifier = (|| {
            let scale = if target.pi_units {
                None
            } else {
                self.trig_scale
                    .as_deref()
                    .map(|s| s.to_str())
                    .transpose()
                    .ok()?
            };
            Verifier::new(text.to_str().ok()?, shifted, scale)
        })();
        let mut verifier = verifier.ok_or(SearchError::InvalidTarget)?;
        verifier
            .extras
            .extend(self.machine.extras.iter().map(|(c, _)| *c));
        if self.anagram {
            self.one_sided = true;
        }
        if self.enable_output {
            crate::target_banner(&target.digits, self.usable_digits, crate::emit);
        }
        Ok((narrow, verifier))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivative_margin_adapts_only_outside_the_default_range() {
        assert_eq!(margin(1e-8, 0.), (DEFAULT_MARGIN, false));
        assert_eq!(margin(1e5, 0.), (DEFAULT_MARGIN, false));
        assert_eq!(margin(1e-9, 0.), (0.1 * 1e-9, true));
        assert_eq!(margin(1e6, 0.), (0.1 / 1e6, true));
        assert_eq!(margin(1e6, 1e-8), (1e-8, false));
    }
}
