//! Apply options that emit diagnostics or need the native search precision.
use crate::cli::{enable_debug, Command, OptionId::*};
use crate::search::emit;
use crate::settings::*;
use crate::symbols::MAX_NAME;
use libc::{c_char, c_int, printf};
use ries_verify::{Bound, Decimal, InputError};
use std::ffi::CStr;
use std::io::{self, Write};

impl Settings {
    pub unsafe fn finish(&mut self) -> crate::symbols::Registry {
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
        if self.debug[b'z' as usize] != 0 {
            let (block, stack) = (BLOCK_BYTES, size_of::<ries_verify::Stack>());
            let max = MAX_ELEN as usize;
            let sym = size_of::<crate::symbols::Symbol>();
            let engine = size_of::<ries_verify::Engine>();
            let sizes = format!(
                "Struct sizes:
  ALLOC_SIZE == {block}
  candidate verification: Rust/MPFR (at least 256 bits)
  MAX_ELEN == {max}, TS_ALLOC_L == {}, TS_ALLOC_R == {}
  sizeof(sym_attr_block) == {sym}
  sizeof(struct ries_engine) == {engine}
  sizeof(metastack) == {stack}
",
                max + 1,
                (max + 1) * 4
            );
            emit(sizes.as_bytes());
            printf(
                c"init_num: nominal %d digits, usable %d\ninit_num: ulps are %g, %g ; kmbm=%g\n"
                    .as_ptr(),
                self.nominal_digits,
                self.usable_digits,
                self.precision_ulp,
                self.precision_ulp * 0.5,
                self.min_best_match,
            );
            self.machine
                .print_constants(self.nominal_digits as usize, emit);
        }
        let (pi_units, radians, zero) = self.inputs.startup(&self.machine);
        let registry = self.register(pi_units, radians);
        if zero {
            let mut err = io::stderr().lock();
            let _ = err.write_all(self.program.to_bytes());
            let _ = err.write_all(b": Target number cannot be zero.\n");
            std::process::exit(-1);
        }
        registry
    }

    pub unsafe fn missing_target(&self) -> ! {
        let program = self.program.as_ptr();
        printf(c"%s: Please specify a target number.\n\n".as_ptr(), program);
        self.usage(1);
    }

    unsafe fn read_target(&mut self, spelling: *mut c_char) -> bool {
        let Some(decimal) = CStr::from_ptr(spelling)
            .to_str()
            .ok()
            .and_then(Decimal::parse)
        else {
            return false;
        };
        let Some(ulp) = self.inputs.read_target(&self.machine, decimal) else {
            return false;
        };
        self.mag_ulp = ulp;
        true
    }

    pub fn usage(&self, status: i32) -> ! {
        ries_verify::print_help(emit);
        self.print_end(status);
    }

    // Preserve argv bytes, including filenames outside UTF-8, on both streams.
    pub unsafe fn apply_option(&mut self, cmd: &Command) {
        let program = self.program.as_ptr();
        let spelling = cmd.spelling;
        let value = cmd.value;
        let n = cmd.number;
        macro_rules! invalid {
            ($format:expr $(, $arg:expr)*) => {{
                printf($format.as_ptr(), program $(, $arg)*);
                self.usage(-1);
            }};
        }
        match cmd.option {
            Target => {
                if !self.read_target(spelling) {
                    invalid!(c"%s: Invalid decimal target or unknown option '%s'\n\n", spelling);
                }
                self.target = Some(CStr::from_ptr(spelling).to_owned());
            }
            Version => {
                let profile = (!value.is_null()).then(|| CStr::from_ptr(value));
                let precision = if cfg!(feature = "double") { "double" } else { "long double" };
                ries_verify::print_version(precision, self.nominal_digits, self.usable_digits,
                    i32::from(MAX_ELEN), profile, emit);
                std::process::exit(0);
            }
            ShowWork => self.debug[b's' as usize] = 1,
            Debug => {
                enable_debug(&mut self.debug, CStr::from_ptr(value).to_bytes());
            }
            FindExpression | EvalExpression => {
                if cmd.count == 0 {
                    invalid!(c"%s: %s should be followed by compact postfix expression(s).\n\n", spelling);
                }
                if cmd.count > MAX_FIND_EXPR - self.expressions.len() {
                    invalid!(c"%s: %s takes at most %d arguments.\n", spelling, MAX_FIND_EXPR as c_int);
                }
                for &expr in std::slice::from_raw_parts(cmd.words, cmd.count) {
                    self.expressions.push(CStr::from_ptr(expr).to_owned());
                }
                self.enable_output = false;
                self.eval_expr |= matches!(cmd.option, EvalExpression);
            }
            MaxEquateValue | MinEquateValue | MaxTrigCycles | TrigArgumentScale => {
                let (bound, success, error) = match cmd.option {
                    MaxEquateValue => (Bound::Maximum,
                        c"Equations will have both sides at most %s\n",
                        c"%s: --max-equate-value argument must be greater than --min-equate-value argument.\n"),
                    MinEquateValue => (Bound::Minimum,
                        c"Equations will have both sides at least %s\n",
                        c"%s: --min-equate-value argument must be less than --max-equate-value argument.\n"),
                    MaxTrigCycles => (Bound::Cycles,
                        c"Arguments of trig functions will be restricted to %s cycles on either side of zero.\n",
                        c"%s: --max-trig-cycles must be between 0.0 and 100.0\n\n"),
                    _ => (Bound::Scale,
                        c"Argument of trig functions will be scaled by %s\n",
                        c"%s: --trig-argument-scale must be between 0.0 and 100.0\n\n"),
                };
                if value.is_null() {
                    invalid!(c"%s: %s should be followed by a numeric argument.\n\n", spelling);
                }
                match self.inputs.set(&self.machine, bound, CStr::from_ptr(value), self.usable_digits) {
                    Err(InputError::Number) => invalid!(c"%s: %s should be followed by a numeric argument.\n\n", spelling),
                    Err(InputError::Range) => invalid!(error),
                    Ok(mut text) => {
                        if matches!(cmd.option, TrigArgumentScale) {
                        self.trig_scale = Some(CStr::from_ptr(value).to_owned());
                    }
                        text.push('\0');
                        printf(success.as_ptr(), text.as_ptr());
                    }
                };
            }
            DerivativeMargin => {
                if n < 0.0 {
                    invalid!(c"%s: --derivative-margin must be positive (I got %g).\n\n", n);
                } else if n > 1e-4 {
                    invalid!(c"%s: --derivative-margin value should be at most 1.0e-4.\n\n");
                }
                self.derivative_margin = n;
                printf(c"Allowing d/dx to be as small as value times %g.\n".as_ptr(), n);
            }
            MaxMatchDistance => {
                self.max_match_distance = n;
                self.match_all_digits = false;
                if n < 0.0 {
                    printf(c"First match must be closer than %g times your target value.\n".as_ptr(), -n);
                } else if n == 0.0 {
                    printf(c"Only give an 'exact' match (if any) then exit.\n".as_ptr());
                } else {
                    printf(c"First match must be closer than %g.\n".as_ptr(), n);
                }
            }
            MinMatchDistance => {
                self.min_match_distance = n;
                if n == 0.0 {
                    printf(c"Will exit if an 'exact' match is found.\n".as_ptr());
                    self.exact_exit = true;
                } else if n < -0.1 {
                    invalid!(c"%s: --min-match-distance argument can be negative but not less than -0.1\n\n");
                } else if n < 0.0 {
                    printf(c"Using a minimum match distance of %g times your target value.\n".as_ptr(), n);
                } else {
                    printf(c"Using minimum match distance: %g\n".as_ptr(), n);
                }
            }
            MaxMemory => {
                self.max_memory = n.abs();
                printf(c"Will not use more than %g bytes of memory.\n".as_ptr(), self.max_memory);
            }
            MinMemory => {
                self.min_memory = n.abs();
                printf(c"Memory-hogging safeguard disabled for the first %g bytes.\n".as_ptr(), self.min_memory);
            }
            MemoryAbortThreshold if n > 1.0 => {
                self.slowdown_ratio = n;
                printf(c"Memory slowness abort ratio: %g.\n".as_ptr(), n);
            }
            SignificanceLossMargin if (0.0..100.0).contains(&n) => {
                self.significance_loss = 10f64.powf(-n);
                printf(c"Using significance loss margin: %g\n".as_ptr(), self.significance_loss);
            }
            RelativeRoots if self.match_all_digits => {
                printf(c"Note: Ignoring '%s' because '--match-all-digits' is set.\n".as_ptr(), spelling);
            }
            AbsoluteRoots if self.wide_output => {
                printf(c"Note: '%s' option with '--wide' is redundant.\n".as_ptr(), spelling);
            }
            RelativeRoots | AbsoluteRoots => self.relative_x = matches!(cmd.option, RelativeRoots),
            ProfileOpen | ProfileRead => {
                let path = CStr::from_ptr(value).to_bytes();
                let mut stderr = io::stderr().lock();
                let _ = stderr.write_all(CStr::from_ptr(program).to_bytes());
                let message = if matches!(cmd.option, ProfileOpen) {
                    [b": Could not open '".as_slice(),path,b"' or '",path,b".ries' for reading.\n\n\n"].concat()
                } else {
                    [b": Could not read profile '".as_slice(),path,b"'.\n"].concat()
                };
                let _ = stderr.write_all(&message);
                drop(stderr);
                self.usage(-1);
            }
            RenameSymbol | ReweightSymbol | InvalidSymbolName | InvalidSymbolWeight | SymbolNames | SymbolWeights => {
                match cmd.option {
                    RenameSymbol => printf(c"%s: Symbol name can be at most %d characters\n(I got '%s')\n".as_ptr(), program, MAX_NAME as c_int, value),
                    ReweightSymbol => printf(c"%s: Symbol weight may not be %f or less.\n".as_ptr(), program, 0.0f64),
                    InvalidSymbolName => printf(c"%s: --symbol-names argument syntax is :<sym>:name, for example\n  :-:deme   to set name of '-' to 'deme'\n  Instead I got '%s'\n".as_ptr(), program, spelling),
                    InvalidSymbolWeight => printf(c"%s: --symbol-weights argument syntax is NUMBER:<sym>, for example\n  12:^   to set weight of '^' to 12\n  Instead I got '%s'\n".as_ptr(), program, spelling),
                    SymbolNames => printf(c"%s: --symbol-names should be followed by one or more tuples\n  of the form <sym>:name, for example:\n  :-:deme   to set name of '-' to 'deme'\n".as_ptr(),program),
                    _ => printf(c"%s: --symbol-weights should be followed by one or more tuples\n  of the form NUMBER:<sym>, for example 12:^   to set weight of '^' to 12\n".as_ptr(),program),
                };
                self.print_end(-1);
            }
            Format => invalid!(c"%s: -F requires an output format from 0 to 3.\n\n"),
            CanonReduction => invalid!(c"%s: --canon-reduction requires a set of reduction types, e.g. 'nr25'\n\n"),
            NumericAnagram => invalid!(c"%s: --numeric-anagram should be followed by a string of digits.\n\n"),
            MemoryAbortThreshold => invalid!(c"%s: --memory-abort-threshold should be at least 1.0, and values less than about 1.5 are unlikely to be of much use.\n\n"),
            SignificanceLossMargin => invalid!(c"%s: --significance-loss-margin must be between 0.0 and 100.0\n\n"),
            InvalidNumber => invalid!(c"%s: %s should be followed by a numeric argument.\n\n", spelling),
            InvalidMaxMatches => invalid!(c"%s: --max-matches should be followed by a numeric argument.\nexamples:  -n7  or  --max-matches 7\n\n"),
            InsufficientMatches => invalid!(c"%s: -n or --max-matches argument should be 1 or more.\nexamples:  -n7  or  --max-matches 7\n\n"),
            InvalidMemoryThreshold => invalid!(c"%s: --memory-abort-threshold should be followed by a numeric\nargument larger than 1.0 (larger than 1.5 is recommended).\n\n"),
            InvalidLevel => invalid!(c"%s: -l parameter requires a number, e.g. '-l3'\n\n"),
            MissingDefault => invalid!(c"%s: got -p option, but could not find .ries_profile or ries_profile.txt\nin home directory.\n"),
            MissingInclude => invalid!(c"%s: --include requires a filename, e.g. '--include trig.ries'\n\n"),
            EmptyInclude => invalid!(c"%s: -p parameter requires a filename, e.g. '-ptrig.ries'\n\n"),
            ProfileDepth => invalid!(c"%s: -p parameters nested too deep (max %d levels).\n\n", cmd.modifier),
            _ => unreachable!("settings and symbols handle other commands"),
        }
    }
}
