//! Decode raw argv bytes and profile operands in command order.
use crate::profile::{ries_profile_read, Profile};
use std::{
    ffi::{c_char, c_int, CStr},
    ptr, slice,
};

include!(concat!(env!("OUT_DIR"), "/cli-options.rs"));
use OptionId::*;

type Arg = *mut c_char;
type Apply = extern "C" fn(OptionId, Arg, Arg, usize, *const Arg, c_int);
const MAX_FILE_DEPTH: usize = 27;

enum Operands {
    None,
    Next,
    Word,
    Words,
    Attached,
}

fn classify(name: &[u8]) -> (OptionId, Operands) {
    use Operands::*;
    match name {
        b"--any-exponents" => (AnyExponents, None),
        b"--any-subexpressions" => (AnySubexpressions, None),
        b"--any-trig-args" => (AnyTrigArgs, None),
        b"--canon-reduction" => (CanonReduction, Word),
        b"--canon-simplify" => (CanonSimplify, None),
        b"--derivative-margin" => (DerivativeMargin, Next),
        b"--eval-expression" => (EvalExpression, Words),
        b"--explicit-multiply" => (ExplicitMultiply, None),
        b"--find-expression" => (FindExpression, Words),
        b"--match-all-digits" | b"--mad" => (MatchAllDigits, None),
        b"--max-equate-value" => (MaxEquateValue, Next),
        b"--max-match-distance" => (MaxMatchDistance, Next),
        b"--max-matches" => (MaxMatches, Next),
        [b'-', b'n', ..] => (MaxMatches, Attached),
        b"--max-memory" => (MaxMemory, Next),
        b"--memory-abort-threshold" => (MemoryAbortThreshold, Next),
        b"--min-equate-value" => (MinEquateValue, Next),
        b"--min-match-distance" => (MinMatchDistance, Next),
        b"--max-trig-cycles" => (MaxTrigCycles, Next),
        b"--min-memory" => (MinMemory, Next),
        b"--no-canon-simplify" => (NoCanonSimplify, None),
        b"--no-refinement" => (NoRefinement, None),
        b"--no-slow-messages" => (NoSlowMessages, None),
        b"--no-solve-for-x" => (NoSolveForX, None),
        b"--numeric-anagram" => (NumericAnagram, Word),
        b"--one-sided" => (OneSided, None),
        b"--rational-exponents" => (RationalExponents, None),
        b"--rational-trig-args" => (RationalTrigArgs, None),
        b"--relative-roots" => (RelativeRoots, None),
        b"--show-work" => (ShowWork, None),
        b"--significance-loss-margin" => (SignificanceLossMargin, Next),
        b"--symbol-names" => (SymbolNames, Words),
        b"--symbol-weights" => (SymbolWeights, Words),
        b"--trig-argument-scale" => (TrigArgumentScale, Next),
        b"--try-solve-for-x" | [b'-', b's', ..] => (TrySolveForX, None),
        b"--version" => (Version, None),
        b"--wide" | b"--wide-output" => (WideOutput, None),
        b"--algebraic-subexpressions" | [b'-', b'a', ..] => (AlgebraicSubexpressions, None),
        b"--constructible-subexpressions" | [b'-', b'c', ..] => (ConstructibleSubexpressions, None),
        [b'-', b'D', ..] => (Debug, Attached),
        [b'-', b'E', ..] => (EnableSymbols, Attached),
        [b'-', b'F', ..] => (Format, Attached),
        b"--integer-subexpressions" | [b'-', b'i', ..] => (IntegerSubexpressions, None),
        b"-el" | b"-l" | b"-le" | b"--liouvillian-subexpressions" => {
            (LiouvillianSubexpressions, None)
        }
        [b'-', b'l', ..] => (Level, Attached),
        [b'-', b'N', ..] => (DisableSymbols, Attached),
        [b'-', b'O', ..] => (OnceSymbols, Attached),
        b"--rational-subexpressions" | [b'-', b'r', ..] => (RationalSubexpressions, None),
        [b'-', b'S', ..] => (OnlySymbols, Attached),
        b"-x" | b"--absolute-roots" => (AbsoluteRoots, None),
        _ => (Target, None),
    }
}

unsafe fn format(value: Arg) -> c_int {
    if *value == 0 {
        return 3;
    }
    let mut end = ptr::null_mut();
    let n = libc::strtol(value, &mut end, 10);
    if end != value
        && (0..=3).contains(&n)
        && CStr::from_ptr(end)
            .to_bytes()
            .iter()
            .all(|&c| matches!(c, b' ' | 9..=13))
    {
        n as c_int
    } else {
        -1
    }
}

struct Parser<'a> {
    default: Arg,
    profiles: &'a mut *mut Profile,
    apply: Apply,
}

impl Parser<'_> {
    fn error(&self, error: OptionId, value: Arg) {
        (self.apply)(
            error,
            ptr::null_mut(),
            value,
            0,
            ptr::null(),
            MAX_FILE_DEPTH as c_int,
        );
    }

    unsafe fn include(&mut self, filename: Arg, depth: usize) {
        if filename.is_null() {
            self.error(MissingInclude, filename);
            return;
        }
        if *filename == 0 {
            self.error(EmptyInclude, filename);
            return;
        }
        let mut len = 0;
        let mut argv = ptr::null_mut();
        match ries_profile_read(filename, self.profiles, &mut len, &mut argv) {
            0 if len == 0 => (),
            0 if depth < MAX_FILE_DEPTH => self.parse(slice::from_raw_parts(argv, len), depth),
            0 => self.error(ProfileDepth, filename),
            1 => self.error(ProfileOpen, filename),
            _ => self.error(ProfileRead, filename),
        }
    }

    unsafe fn parse(&mut self, mut rest: &[Arg], depth: usize) {
        while let Some((&spelling, tail)) = rest.split_first() {
            let name = CStr::from_ptr(spelling).to_bytes();
            rest = tail;
            match name {
                b"--ries-arguments-end" => break,
                b"-" => continue,
                b"-p" => {
                    if self.default.is_null() {
                        self.error(MissingDefault, spelling);
                    } else {
                        self.include(self.default.add(2), depth + 1);
                    }
                }
                b"--include" => self.include(
                    rest.split_off_first().copied().unwrap_or(ptr::null_mut()),
                    depth + 1,
                ),
                [b'-', b'p', ..] => self.include(spelling.add(2), depth + 1),
                _ => {
                    let (option, arity) = classify(name);
                    let is_word = |p: &Arg| **p != 0 && **p != b'-' as c_char;
                    let count = match arity {
                        Operands::Next => usize::from(!rest.is_empty()),
                        Operands::Word => usize::from(rest.first().is_some_and(is_word)),
                        Operands::Words => rest.iter().take_while(|p| is_word(p)).count(),
                        _ => 0,
                    };
                    let (words, tail) = rest.split_at(count);
                    rest = tail;
                    let value = if matches!(arity, Operands::Attached) {
                        spelling.add(2)
                    } else {
                        words.first().copied().unwrap_or(ptr::null_mut())
                    };
                    let modifier = match option {
                        Format => format(value),
                        CanonReduction if !value.is_null() => {
                            CStr::from_ptr(value).to_bytes().iter().fold(0, |ops, c| {
                                ops | match c {
                                    b'n' => 1,
                                    b'r' => 2,
                                    b'5' => 4,
                                    b'2' => 8,
                                    _ => 0,
                                }
                            })
                        }
                        _ => c_int::from(name.get(2) == Some(&b'e')),
                    };
                    (self.apply)(option, spelling, value, count, words.as_ptr(), modifier);
                }
            }
        }
    }
}

/// # Safety
/// argv holds count writable C strings. default is null or a "-pPATH" C string.
/// profiles owns the argument buffers until shutdown. apply may mutate operands.
#[no_mangle]
pub unsafe extern "C" fn ries_parse_args(
    count: usize,
    argv: *const Arg,
    default: *const c_char,
    profiles: &mut *mut Profile,
    apply: Apply,
) {
    let mut args = slice::from_raw_parts(argv, count);
    let mut parser = Parser {
        default: default.cast_mut(),
        profiles,
        apply,
    };
    if args
        .first()
        .is_some_and(|p| CStr::from_ptr(*p).to_bytes() == b"-p")
    {
        args = &args[1..];
    } else if !default.is_null() {
        parser.include(parser.default.add(2), 1);
    }
    parser.parse(args, 0);
}
