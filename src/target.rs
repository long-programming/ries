//! Search center, pruning limits and high-precision verifier ownership.
use crate::{
    options::{g_trig_scale_text, with_inputs},
    print_end,
    settings::*,
    symbols,
};
use libc::{c_char, printf};
use ries_verify::{Target, Verifier};
use std::{ffi::CStr, io::Write, ptr};

#[allow(non_upper_case_globals)]
pub(crate) static mut g_verifier: *mut Verifier = ptr::null_mut();
extern "C" fn close_verifier() {
    unsafe {
        drop(Box::from_raw(g_verifier));
    }
}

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

unsafe fn thresholds(program: *const c_char, target: &Target) -> bool {
    let value = target.value;
    let magnitude = value.abs();
    let debug = debug_flags[b'z' as usize] != 0;
    let (dx, automatic) = margin(magnitude, k_derivative_margin);
    k_vanished_dx = dx;
    if automatic {
        printf(c"Auto-setting --derivative-margin %g\n".as_ptr(), dx);
    }
    let prune = dx / 1e4;
    p_ovr = magnitude / prune;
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
        printf(c"k_prune_deriv == %g; p_ovr == %g\n".as_ptr(), prune, p_ovr);
    }
    // Negative option values are fractions of the shifted center.
    let distance = |d: f64| if d < 0.0 { magnitude * -d } else { d };
    g_min_matchsize = distance(g_min_matchsize);
    g_init_match_dist = distance(k_max_match_dist);
    let (invalid, risk, narrow) = with_inputs(|inputs, m| inputs.limits(m, dx, g_init_match_dist));
    if invalid {
        printf(c"%s: With this --derivative-margin option (%g) and\n  target value (%g), I cannot compute any expressions.  Either\n  use a smaller target value, or a derivative margin below %g\n\n".as_ptr(), program, dx, value, 1.0 / magnitude);
        print_end(-1);
    }
    if risk && symbols::repeated_x() {
        let safe_target = 10.0 / DEFAULT_MARGIN;
        if k_derivative_margin > 0.0 {
            printf(c"WARNING: Your --derivative-margin option (%g)\n  is so small that RIES might report tautologies like x/x = 1. To avoid\n  this warning, use the option -Ox or give a target value smaller than\n  %g.\n\n".as_ptr(), dx, safe_target);
        } else {
            printf(c"WARNING: Your target value is so large that RIES might report tautologies\n  like x/(x/3) = 3. To avoid this warning, use the option -Ox or give a\n  target value smaller than %g.\n\n".as_ptr(), safe_target);
        }
    }
    if debug_flags[b'q' as usize] != 0 {
        printf(
            c"Initial match threshold = %g\n".as_ptr(),
            g_init_match_dist,
        );
    }
    if target.magnitude != 0 {
        k_min_best_match = magnitude * 8.0 * k_precision_ulp;
        if debug {
            let size = if target.magnitude > 0 {
                c"Large"
            } else {
                c"Small"
            };
            printf(
                c"%s target, setting kmbm=%g\n".as_ptr(),
                size.as_ptr(),
                k_min_best_match,
            );
        }
    }
    narrow
}

pub unsafe fn prepare(program: *const c_char) -> Option<bool> {
    let shifted = g_match_all_digits != 0 && g_mag_ulp > 0.0;
    // The banner and integer fallback use the original target. The search
    // uses its native center, while MPFR reads the user's decimal spelling.
    let half_unit = if shifted { g_mag_ulp * 0.5 } else { 0.0 };
    let target = with_inputs(|inputs, m| inputs.shift(m, half_unit, rv_maxint, k_usable_digits));
    symbols::check_integer_mode(target.too_large);
    if shifted {
        k_max_match_dist = half_unit;
        with_inputs(|_, m| m.x_tag = m.x_tag.min(symbols::RATIONAL));
        if g_wide_output == 0 {
            g_relative_x = 0;
        }
    } else if g_match_all_digits != 0 {
        printf(c"Ignoring --match-all-digits option because I could not determine\nthe magnitude of the ULP (unit in the last place).\n".as_ptr());
    }
    let narrow = thresholds(program, &target);
    let text = CStr::from_ptr(g_target_text);
    let verifier = (|| {
        let scale = if target.pi_units || g_trig_scale_text.is_null() {
            None
        } else {
            Some(CStr::from_ptr(g_trig_scale_text).to_str().ok()?)
        };
        Verifier::new(text.to_str().ok()?, shifted, scale)
    })();
    let Some(verifier) = verifier else {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(CStr::from_ptr(program).to_bytes());
        let _ = err.write_all(b": invalid decimal target for verification: ");
        let _ = err.write_all(text.to_bytes());
        let _ = err.write_all(b"\n");
        return None;
    };
    g_verifier = Box::into_raw(Box::new(verifier));
    libc::atexit(close_verifier);
    if g_anagram != 0 {
        g_one_sided = 1;
    }
    if g_enable_output != 0 {
        ries_verify::target_banner(&target.digits, k_usable_digits, crate::search::emit);
    }
    Some(narrow)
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
