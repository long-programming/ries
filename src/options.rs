//! Apply options that emit diagnostics or need the native search precision.
use crate::cli::{enable_debug, Command, OptionId::*};
use crate::settings::*;
use crate::symbols::MAX_NAME;
use libc::{c_char, c_int, printf};
use ries_verify::Decimal;
use std::ffi::CStr;
use std::io::{self, Write};

extern "C" {
    fn brief_help();
    fn print_end(code: c_int) -> !;
    fn show_version(profile: *mut c_char);
    fn read_native_target(text: *mut c_char, last_digit: usize) -> c_int;
    fn ries_equate_value(input: *mut c_char, maximum: c_int, digits: *mut c_char) -> c_int;
    fn ries_trig_value(input: *mut c_char, cycles: c_int, digits: *mut c_char) -> c_int;
}

unsafe fn target(spelling: *mut c_char) -> bool {
    let Some(decimal) = CStr::from_ptr(spelling)
        .to_str()
        .ok()
        .and_then(Decimal::parse)
    else {
        return false;
    };
    let mut text = decimal.text.into_bytes();
    text.push(0);
    read_native_target(text.as_mut_ptr().cast(), decimal.last_digit) != 0
}

unsafe fn usage() -> ! {
    brief_help();
    print_end(-1);
}

// Preserve argv bytes, including filenames outside UTF-8, on both streams.
pub unsafe fn apply(cmd: &Command, program: *mut c_char) {
    let spelling = cmd.spelling;
    let value = cmd.value;
    let n = cmd.number;
    macro_rules! invalid {
        ($format:expr $(, $arg:expr)*) => {{
            printf($format.as_ptr(), program $(, $arg)*);
            usage();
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
            show_version(value);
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
            let mut digits = [0; 100];
            let out = digits.as_mut_ptr();
            let (status, success, error) = match cmd.option {
                MaxEquateValue => (ries_equate_value(value, 1, out),
                    c"Equations will have both sides at most %s\n",
                    c"%s: --max-equate-value argument must be greater than --min-equate-value argument.\n"),
                MinEquateValue => (ries_equate_value(value, 0, out),
                    c"Equations will have both sides at least %s\n",
                    c"%s: --min-equate-value argument must be less than --max-equate-value argument.\n"),
                MaxTrigCycles => (ries_trig_value(value, 1, out),
                    c"Arguments of trig functions will be restricted to %s cycles on either side of zero.\n",
                    c"%s: --max-trig-cycles must be between 0.0 and 100.0\n\n"),
                _ => (ries_trig_value(value, 0, out),
                    c"Argument of trig functions will be scaled by %s\n",
                    c"%s: --trig-argument-scale must be between 0.0 and 100.0\n\n"),
            };
            match status {
                -1 => invalid!(c"%s: %s should be followed by a numeric argument.\n\n", spelling),
                0 => invalid!(error),
                _ => printf(success.as_ptr(), out),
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
            usage();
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
            print_end(-1);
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
