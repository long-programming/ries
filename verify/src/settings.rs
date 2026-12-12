//! Configuration and numeric state owned by a single invocation.
#![forbid(unsafe_code)]
use crate::symbols::{Symbol, EMPTY};
use crate::{Inputs, Machine};
use libc::c_int;
use std::ffi::{CStr, CString};

pub const BLOCK_BYTES: usize = 65_536;
pub const MAX_ELEN: i16 = match option_env!("RIES_MAX_EXPRESSION_LENGTH") {
    None => 21,
    Some(value) => match i16::from_str_radix(value, 10) {
        Ok(n) if n > 0 => n,
        _ => panic!("RIES_MAX_EXPRESSION_LENGTH must be in 1..=32767"),
    },
};

/// Maximum thread budget for one search, including the index owner.
pub const MAX_THREADS: usize = 64;
pub const MAX_FIND_EXPR: usize = 16;

pub struct Settings {
    pub start: std::time::Instant,
    pub machine: Machine,
    pub inputs: Inputs,
    pub target: Option<CString>,
    pub trig_scale: Option<CString>,
    pub expressions: Vec<CString>,
    pub symbols: [Symbol; 256],
    pub debug: [u8; 128],
    pub nominal_digits: c_int,
    pub usable_digits: c_int,
    pub anagram: bool,
    pub no_cv_simplify: bool,
    pub one_sided: bool,
    pub solve_for_x: bool,
    pub only_symbols: bool,
    pub restricted_symbols: bool,
    pub show_symbols: bool,
    pub relative_x: bool,
    pub wide_output: bool,
    pub explicit_multiply: bool,
    pub match_all_digits: bool,
    pub exact_exit: bool,
    pub refinement: bool,
    pub allow_slow_message: bool,
    pub out_expr_format: c_int,
    pub canon_ops: c_int,
    pub target_tag: i16,
    pub restrict_subexpr: i16,
    pub restrict_exponents: i16,
    pub restrict_trig_args: i16,
    pub enable_output: bool,
    pub eval_expr: bool,
    pub mag_ulp: f64,
    pub vanished_dx: f64,
    pub initial_distance: f64,
    pub overflow: f64,
    pub max_integer: f64,
    pub precision_ulp: f64,
    pub min_best_match: f64,
    pub threads: usize,
    pub level: f64,
    pub max_matches: f64,
    pub max_match_distance: f64,
    pub min_memory: f64,
    pub max_memory: usize,
    pub significance_loss: f64,
    pub derivative_margin: f64,
    pub min_match_distance: f64,
    pub slowdown_ratio: f64,
}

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

impl Settings {
    pub fn new(double: bool) -> Self {
        let start = std::time::Instant::now();
        let machine = Machine::new(double);
        let mut inputs = Inputs::EMPTY;
        inputs.initialize(&machine);
        let (nominal_digits, usable_digits, precision_ulp, max_integer) =
            limits(machine.mantissa_bits());
        let mut settings = Self {
            start,
            machine,
            inputs,
            target: None,
            trig_scale: None,
            expressions: Vec::new(),
            symbols: [const { EMPTY }; 256],
            debug: [0; 128],
            nominal_digits,
            usable_digits,
            anagram: false,
            no_cv_simplify: false,
            one_sided: false,
            solve_for_x: false,
            only_symbols: false,
            restricted_symbols: false,
            show_symbols: false,
            relative_x: true,
            wide_output: false,
            explicit_multiply: false,
            match_all_digits: false,
            exact_exit: false,
            refinement: true,
            allow_slow_message: true,
            out_expr_format: 2,
            canon_ops: 0,
            target_tag: 0,
            restrict_subexpr: 0,
            restrict_exponents: 0,
            restrict_trig_args: 0,
            enable_output: true,
            eval_expr: false,
            mag_ulp: 0.0,
            vanished_dx: 0.0,
            initial_distance: 0.0,
            overflow: 0.0,
            max_integer,
            precision_ulp,
            min_best_match: 9.0072 * precision_ulp,
            threads: 1,
            level: 2.0,
            max_matches: 100.0,
            max_match_distance: -0.01,
            min_memory: 0.0,
            max_memory: usize::MAX,
            significance_loss: 0.01,
            derivative_margin: 0.0,
            min_match_distance: 0.0,
            slowdown_ratio: 2.0,
        };
        settings.symbols[b'W' as usize].allowed = 0;
        settings
    }

    pub fn budget(&self) -> f64 {
        2000.0 * 4.0_f64.powf(self.level + 2.0)
    }

    pub fn read_target(&mut self, spelling: &CStr) -> Result<(), crate::SearchError> {
        use crate::{Decimal, SearchError};
        let decimal = spelling
            .to_str()
            .ok()
            .and_then(Decimal::parse)
            .ok_or(SearchError::InvalidTarget)?;
        self.mag_ulp = self
            .inputs
            .read_target(&self.machine, decimal)
            .ok_or(SearchError::TargetOutOfRange)?;
        self.target = Some(spelling.to_owned());
        Ok(())
    }

    pub fn configure_machine(&mut self) {
        self.machine.configure(
            &mut self.inputs,
            [
                self.restrict_subexpr,
                self.restrict_exponents,
                self.restrict_trig_args,
            ],
            self.target.is_some(),
            self.significance_loss,
            self.debug[b'r' as usize] != 0,
        );
        self.target_tag = self.machine.x_tag;
    }

    pub fn registry(&mut self) -> Result<crate::Registry, crate::SearchError> {
        let (pi_units, radians, zero) = self.inputs.startup(&self.machine);
        let registry = self.register(pi_units, radians)?;
        if zero {
            return Err(crate::SearchError::ZeroTarget);
        }
        Ok(registry)
    }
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
