//! Apply options that emit diagnostics or need the native search precision.
use crate::cli::{enable_debug, Command, OptionId::*};
use crate::search::emit;
use crate::settings::*;
use crate::symbols::MAX_NAME;
use libc::{c_char, c_int, printf};
use ries_verify::{Bound, Decimal, InputError, Inputs, Machine};
use std::ffi::CStr;
use std::io::{self, Write};

extern "C" {
    static ries_max_elen: i16;
    static ries_math_details: Option<extern "C" fn()>;
    static mut machine: Machine;
    static ries_debug_layout: [usize; 4];
}

#[no_mangle]
pub(crate) static mut ries_inputs: Inputs = Inputs::EMPTY;
#[allow(non_upper_case_globals)]
pub(crate) static mut g_trig_scale_text: *const c_char = std::ptr::null();

// Borrow the native state only for one option in the single-threaded parser.
pub(crate) unsafe fn with_inputs<T>(apply: impl FnOnce(&mut Inputs, &mut Machine) -> T) -> T {
    let inputs = &raw mut ries_inputs;
    let native = &raw mut machine;
    apply(&mut *inputs, &mut *native)
}

pub unsafe fn initialize() {
    with_inputs(|inputs, m| inputs.initialize(m));
}

pub unsafe fn finish() {
    with_inputs(|inputs, m| {
        m.configure(
            inputs,
            [
                g_restrict_subexpr,
                g_restrict_exponents,
                g_restrict_trig_args,
            ],
            g_got_target != 0,
            k_sig_loss,
            debug_flags[b'r' as usize] != 0,
        );
        g_targ_tags = m.x_tag;
    });
    if debug_flags[b'z' as usize] != 0 {
        let [block, partial, stack, expression] = ries_debug_layout;
        let max = usize::try_from(ries_max_elen).unwrap();
        let sym = size_of::<crate::symbols::Symbol>();
        let engine = size_of::<ries_verify::Engine>();
        let sizes = format!(
            "Struct sizes:
  ALLOC_SIZE == {block}
  candidate verification: Rust/MPFR (at least 256 bits)
  MAX_ELEN == {max}, TS_ALLOC_L == {}, TS_ALLOC_R == {}
  sizeof(sym_attr_block) == {sym}
  sizeof(struct ries_engine) == {engine}
  sizeof(pe) == {partial}
  sizeof(metastack) == {stack}
  sizeof(expr) == {expression}
",
            max + 1,
            (max + 1) * 4
        );
        emit(sizes.as_ptr(), sizes.len());
        printf(
            c"init_num: nominal %d digits, usable %d\ninit_num: ulps are %g, %g ; kmbm=%g\n"
                .as_ptr(),
            k_nominal_digits,
            k_usable_digits,
            k_precision_ulp,
            k_precision_ulp * 0.5,
            k_min_best_match,
        );
        with_inputs(|_, m| m.print_constants(k_nominal_digits as usize, emit));
    }
    let (pi_units, radians, zero) = with_inputs(|inputs, m| inputs.startup(m));
    crate::symbols::register(pi_units, radians, ries_math_details.is_some());
    if zero {
        let mut err = io::stderr().lock();
        let _ = err.write_all(CStr::from_ptr(g_argv0).to_bytes());
        let _ = err.write_all(b": Target number cannot be zero.\n");
        std::process::exit(-1);
    }
}

pub unsafe fn pi_units() {
    with_inputs(|inputs, _| inputs.pi_units());
    g_trig_scale_text = std::ptr::null();
}

pub unsafe fn missing_target(program: *const c_char) -> ! {
    printf(c"%s: Please specify a target number.\n\n".as_ptr(), program);
    usage(1);
}

unsafe fn target(spelling: *mut c_char) -> bool {
    let Some(decimal) = CStr::from_ptr(spelling)
        .to_str()
        .ok()
        .and_then(Decimal::parse)
    else {
        return false;
    };
    let Some(ulp) = with_inputs(|inputs, m| inputs.read_target(m, decimal)) else {
        return false;
    };
    g_mag_ulp = ulp;
    true
}

pub unsafe fn usage(status: i32) -> ! {
    ries_verify::print_help(emit);
    crate::print_end(status);
}

// Preserve argv bytes, including filenames outside UTF-8, on both streams.
pub unsafe fn apply(cmd: &Command, program: *mut c_char) {
    let spelling = cmd.spelling;
    let value = cmd.value;
    let n = cmd.number;
    macro_rules! invalid {
        ($format:expr $(, $arg:expr)*) => {{
            printf($format.as_ptr(), program $(, $arg)*);
            usage(-1);
        }};
    }
    match cmd.option {
        Target => {
            if !target(spelling) {
                invalid!(c"%s: Invalid decimal target or unknown option '%s'\n\n", spelling);
            }
            g_got_target = 1;
            g_target_text = spelling;
        }
        Version => {
            let profile = (!value.is_null()).then(|| CStr::from_ptr(value));
            let precision = if cfg!(feature = "double") { "double" } else { "long double" };
            ries_verify::print_version(precision, k_nominal_digits, k_usable_digits,
                i32::from(ries_max_elen), profile, ries_math_details, emit);
            std::process::exit(0);
        }
        ShowWork => debug_flags[b's' as usize] = 1,
        Debug => {
            let flags = &raw mut debug_flags;
            enable_debug(&mut *flags, CStr::from_ptr(value).to_bytes());
        }
        FindExpression | EvalExpression => {
            if cmd.count == 0 {
                invalid!(c"%s: %s should be followed by compact postfix expression(s).\n\n", spelling);
            }
            if cmd.count > MAX_FIND_EXPR - g_num_find_expr as usize {
                invalid!(c"%s: %s takes at most %d arguments.\n", spelling, MAX_FIND_EXPR as c_int);
            }
            for &expr in std::slice::from_raw_parts(cmd.words, cmd.count) {
                g_find_expr[g_num_find_expr as usize] = expr.cast();
                g_num_find_expr += 1;
            }
            g_enable_output = 0;
            g_eval_expr |= i16::from(matches!(cmd.option, EvalExpression));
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
            match with_inputs(|inputs, m| inputs.set(m, bound, CStr::from_ptr(value), k_usable_digits)) {
                Err(InputError::Number) => invalid!(c"%s: %s should be followed by a numeric argument.\n\n", spelling),
                Err(InputError::Range) => invalid!(error),
                Ok(mut text) => {
                    if matches!(cmd.option, TrigArgumentScale) {g_trig_scale_text = value;}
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
            k_derivative_margin = n;
            printf(c"Allowing d/dx to be as small as value times %g.\n".as_ptr(), n);
        }
        MaxMatchDistance => {
            k_max_match_dist = n;
            g_match_all_digits = 0;
            if n < 0.0 {
                printf(c"First match must be closer than %g times your target value.\n".as_ptr(), -n);
            } else if n == 0.0 {
                printf(c"Only give an 'exact' match (if any) then exit.\n".as_ptr());
            } else {
                printf(c"First match must be closer than %g.\n".as_ptr(), n);
            }
        }
        MinMatchDistance => {
            g_min_matchsize = n;
            if n == 0.0 {
                printf(c"Will exit if an 'exact' match is found.\n".as_ptr());
                g_exact_exit = 1;
            } else if n < -0.1 {
                invalid!(c"%s: --min-match-distance argument can be negative but not less than -0.1\n\n");
            } else if n < 0.0 {
                printf(c"Using a minimum match distance of %g times your target value.\n".as_ptr(), n);
            } else {
                printf(c"Using minimum match distance: %g\n".as_ptr(), n);
            }
        }
        MaxMemory => {
            g_max_memory = n.abs();
            printf(c"Will not use more than %g bytes of memory.\n".as_ptr(), g_max_memory);
        }
        MinMemory => {
            g_min_memory = n.abs();
            printf(c"Memory-hogging safeguard disabled for the first %g bytes.\n".as_ptr(), g_min_memory);
        }
        MemoryAbortThreshold if n > 1.0 => {
            g_mem_bad_ratio = n;
            printf(c"Memory slowness abort ratio: %g.\n".as_ptr(), n);
        }
        SignificanceLossMargin if (0.0..100.0).contains(&n) => {
            k_sig_loss = 10f64.powf(-n);
            printf(c"Using significance loss margin: %g\n".as_ptr(), k_sig_loss);
        }
        RelativeRoots if g_match_all_digits != 0 => {
            printf(c"Note: Ignoring '%s' because '--match-all-digits' is set.\n".as_ptr(), spelling);
        }
        AbsoluteRoots if g_wide_output != 0 => {
            printf(c"Note: '%s' option with '--wide' is redundant.\n".as_ptr(), spelling);
        }
        RelativeRoots | AbsoluteRoots => g_relative_x = c_int::from(matches!(cmd.option, RelativeRoots)),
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
            usage(-1);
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
            crate::print_end(-1);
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
