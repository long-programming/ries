//! Search center, pruning limits and high-precision verifier ownership.
use crate::{settings::*, symbols};
use libc::printf;
use ries_verify::{Target, Verifier};
use std::io::Write;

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
    unsafe fn thresholds(&mut self, target: &Target) -> bool {
        let program = self.program.as_ptr();
        let value = target.value;
        let magnitude = value.abs();
        let debug = self.debug[b'z' as usize] != 0;
        let (dx, automatic) = margin(magnitude, self.derivative_margin);
        self.vanished_dx = dx;
        if automatic {
            printf(c"Auto-setting --derivative-margin %g\n".as_ptr(), dx);
        }
        let prune = dx / 1e4;
        self.overflow = magnitude / prune;
        if debug {
            printf(
                c"fabs(g_target) == %g; k_vanished_dx == %g;\n".as_ptr(),
                magnitude,
                dx,
            );
            printf(
                c"fabs(g_target) * k_vanished_dx == %g\n".as_ptr(),
                magnitude * dx,
            );
            printf(
                c"k_prune_deriv == %g; p_ovr == %g\n".as_ptr(),
                prune,
                self.overflow,
            );
        }
        // Negative option values are fractions of the shifted center.
        let distance = |d: f64| if d < 0.0 { magnitude * -d } else { d };
        self.min_match_distance = distance(self.min_match_distance);
        self.initial_distance = distance(self.max_match_distance);
        let (invalid, risk, narrow) = self.inputs.limits(&self.machine, dx, self.initial_distance);
        if invalid {
            printf(c"%s: With this --derivative-margin option (%g) and\n  target value (%g), I cannot compute any expressions.  Either\n  use a smaller target value, or a derivative margin below %g\n\n".as_ptr(), program, dx, value, 1.0 / magnitude);
            self.print_end(-1);
        }
        if risk && self.repeated_x() {
            let safe_target = 10.0 / DEFAULT_MARGIN;
            if self.derivative_margin > 0.0 {
                printf(c"WARNING: Your --derivative-margin option (%g)\n  is so small that RIES might report tautologies like x/x = 1. To avoid\n  this warning, use the option -Ox or give a target value smaller than\n  %g.\n\n".as_ptr(), dx, safe_target);
            } else {
                printf(c"WARNING: Your target value is so large that RIES might report tautologies\n  like x/(x/3) = 3. To avoid this warning, use the option -Ox or give a\n  target value smaller than %g.\n\n".as_ptr(), safe_target);
            }
        }
        if self.debug[b'q' as usize] != 0 {
            printf(
                c"Initial match threshold = %g\n".as_ptr(),
                self.initial_distance,
            );
        }
        if target.magnitude != 0 {
            self.min_best_match = magnitude * 8.0 * self.precision_ulp;
            if debug {
                let size = if target.magnitude > 0 {
                    c"Large"
                } else {
                    c"Small"
                };
                printf(
                    c"%s target, setting kmbm=%g\n".as_ptr(),
                    size.as_ptr(),
                    self.min_best_match,
                );
            }
        }
        narrow
    }

    pub unsafe fn prepare(&mut self) -> Option<(bool, Verifier)> {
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
        } else if self.match_all_digits {
            printf(c"Ignoring --match-all-digits option because I could not determine\nthe magnitude of the ULP (unit in the last place).\n".as_ptr());
        }
        let narrow = self.thresholds(&target);
        let text = self.target.as_deref()?;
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
        let Some(verifier) = verifier else {
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(self.program.to_bytes());
            let _ = err.write_all(b": invalid decimal target for verification: ");
            let _ = err.write_all(text.to_bytes());
            let _ = err.write_all(b"\n");
            return None;
        };
        if self.anagram {
            self.one_sided = true;
        }
        if self.enable_output {
            ries_verify::target_banner(&target.digits, self.usable_digits, crate::search::emit);
        }
        Some((narrow, verifier))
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
