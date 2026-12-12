//! Process-wide settings for the single-threaded search.
#![allow(non_upper_case_globals)]
use crate::cli::{Command, OptionId::*};
use libc::c_int;

pub const BLOCK_BYTES: usize = 65_536;
pub const MAX_ELEN: i16 = match option_env!("RIES_MAX_EXPRESSION_LENGTH") {
    None => 21,
    Some(value) => match i16::from_str_radix(value, 10) {
        Ok(n) if n > 0 => n,
        _ => panic!("RIES_MAX_EXPRESSION_LENGTH must be in 1..=32767"),
    },
};

macro_rules! settings {
    ($ty:ty; $($name:ident = $default:expr),+ $(,)?) => { $(
        pub static mut $name: $ty = $default;
    )+ };
}
settings!(c_int;
    k_nominal_digits = 0,
    k_usable_digits = 0,
    g_anagram = 0,
    g_no_cv_simplify = 0,
    g_one_sided = 0,
    g_solve_for_x = 0,
    S_option = 0,
    NOS_options = 0,
    g_show_ss = 0,
    g_relative_x = 1,
    g_wide_output = 0,
    g_explicit_multiply = 0,
    g_match_all_digits = 0,
    g_exact_exit = 0,
    g_refinement = 1,
    g_allow_slow_message = 1,
    out_expr_format = 2,
    g_canon_ops = 0,
    g_got_target = 0,
);
settings!(i16;
    g_targ_tags = 0,
    g_restrict_subexpr = 0,
    g_restrict_exponents = 0,
    g_restrict_trig_args = 0,
    g_enable_output = 1,
    g_eval_expr = 0,
    g_num_find_expr = 0,
);
settings!(f64;
    g_mag_ulp = 0.0,
    k_vanished_dx = 0.0,
    g_init_match_dist = 0.0,
    p_ovr = 0.0,
    rv_maxint = 0.0,
    k_precision_ulp = 0.0,
    k_min_best_match = 0.0,
    g_levadj = 2.0,
    g_max_matches = 100.0,
    k_max_match_dist = -0.01,
    g_min_memory = 0.0,
    g_max_memory = 1.0e20,
    k_sig_loss = 0.01,
    k_derivative_margin = 0.0,
    g_min_matchsize = 0.0,
    g_mem_bad_ratio = 2.0,
);
pub const MAX_FIND_EXPR: usize = 16;
pub static mut g_find_expr: [*mut u8; MAX_FIND_EXPR] = [std::ptr::null_mut(); MAX_FIND_EXPR];
pub static mut g_argv0: *const libc::c_char = std::ptr::null();
pub static mut g_target_text: *const libc::c_char = std::ptr::null();
pub static mut debug_flags: [u8; 128] = [0; 128];

// Preserve RIES's display budget, roundoff margin and conservative -i cutoff.
// The original precision probe doubled the integer bound every two bits.
fn limits(bits: c_int) -> (c_int, c_int, f64, f64) {
    let digits = |b: c_int| (f64::from(b) * std::f64::consts::LOG10_2) as c_int;
    (
        digits(bits + 1) + 1,
        digits(bits - 3),
        2f64.powi(-bits),
        2f64.powi(bits / 2 - 2),
    )
}

pub unsafe fn initialize_precision() {
    extern "C" {
        static ries_mantissa_bits: c_int;
    }
    (
        k_nominal_digits,
        k_usable_digits,
        k_precision_ulp,
        rv_maxint,
    ) = limits(ries_mantissa_bits);
    k_min_best_match = 9.0072 * k_precision_ulp;
}

pub unsafe fn apply(command: &Command) -> bool {
    match command.option {
        AnyExponents => g_restrict_exponents = 0,
        AnySubexpressions => g_restrict_subexpr = 0,
        AnyTrigArgs => g_restrict_trig_args = 0,
        CanonSimplify => g_no_cv_simplify = 0,
        ExplicitMultiply => g_explicit_multiply = 1,
        MatchAllDigits => {
            g_match_all_digits = 1;
            k_max_match_dist = -0.01;
        }
        MaxMatches => g_max_matches = command.number,
        NoCanonSimplify => g_no_cv_simplify = 1,
        NoRefinement => g_refinement = 0,
        NoSlowMessages => g_allow_slow_message = 0,
        NoSolveForX => g_solve_for_x = 0,
        OneSided => g_one_sided = 1,
        RationalExponents => g_restrict_exponents = 5,
        RationalTrigArgs => g_restrict_trig_args = 5,
        TrySolveForX => g_solve_for_x = 1,
        WideOutput => {
            g_wide_output = 1;
            g_relative_x = 1;
        }
        Level => g_levadj = command.number,
        Format if command.modifier >= 0 => out_expr_format = command.modifier,
        CanonReduction if !command.value.is_null() => g_canon_ops = command.modifier,
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_precision_limits() {
        assert_eq!(limits(53), (17, 15, f64::EPSILON / 2.0, 16_777_216.0));
        assert_eq!(limits(64), (20, 18, 2f64.powi(-64), 1_073_741_824.0));
        assert_eq!(limits(113), (35, 33, 2f64.powi(-113), 2f64.powi(54)));
    }
}
