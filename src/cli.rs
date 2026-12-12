//! Decode raw argv bytes and profile operands in command order.
use crate::profile::{default_path, Profile};
use std::{
    ffi::{c_char, c_int, CStr, CString},
    ptr, slice,
};

#[derive(Clone, Copy)]
pub enum OptionId {
    AnyExponents,
    AnySubexpressions,
    AnyTrigArgs,
    CanonReduction,
    CanonSimplify,
    DerivativeMargin,
    EvalExpression,
    ExplicitMultiply,
    MatchAllDigits,
    MaxEquateValue,
    MaxMatchDistance,
    MaxMatches,
    MaxMemory,
    MemoryAbortThreshold,
    MinEquateValue,
    MinMatchDistance,
    MaxTrigCycles,
    MinMemory,
    NoCanonSimplify,
    NoRefinement,
    NoSlowMessages,
    NoSolveForX,
    NumericAnagram,
    OneSided,
    RationalExponents,
    RationalTrigArgs,
    RelativeRoots,
    ShowWork,
    SignificanceLossMargin,
    SymbolNames,
    SymbolWeights,
    TrigArgumentScale,
    TrySolveForX,
    Version,
    WideOutput,
    AlgebraicSubexpressions,
    ConstructibleSubexpressions,
    Debug,
    EnableSymbols,
    Format,
    IntegerSubexpressions,
    Level,
    LiouvillianSubexpressions,
    DisableSymbols,
    OnceSymbols,
    RationalSubexpressions,
    OnlySymbols,
    AbsoluteRoots,
    Target,
    FindExpression,
    MissingDefault,
    MissingInclude,
    EmptyInclude,
    ProfileOpen,
    ProfileRead,
    ProfileDepth,
    InvalidNumber,
    InvalidMaxMatches,
    InsufficientMatches,
    InvalidMemoryThreshold,
    InvalidLevel,
    RenameSymbol,
    ReweightSymbol,
    InvalidSymbolName,
    InvalidSymbolWeight,
}
use OptionId::*;

type Arg = *mut c_char;
const MAX_FILE_DEPTH: usize = 27;

enum Operands {
    None,
    Next,
    Number,
    AttachedNumber,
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
        b"--derivative-margin" => (DerivativeMargin, Number),
        b"--eval-expression" => (EvalExpression, Words),
        b"--explicit-multiply" => (ExplicitMultiply, None),
        b"--find-expression" => (FindExpression, Words),
        b"--match-all-digits" | b"--mad" => (MatchAllDigits, None),
        b"--max-equate-value" => (MaxEquateValue, Next),
        b"--max-match-distance" => (MaxMatchDistance, Number),
        b"--max-matches" => (MaxMatches, Number),
        [b'-', b'n', ..] => (MaxMatches, AttachedNumber),
        b"--max-memory" => (MaxMemory, Number),
        b"--memory-abort-threshold" => (MemoryAbortThreshold, Number),
        b"--min-equate-value" => (MinEquateValue, Next),
        b"--min-match-distance" => (MinMatchDistance, Number),
        b"--max-trig-cycles" => (MaxTrigCycles, Next),
        b"--min-memory" => (MinMemory, Number),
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
        b"--significance-loss-margin" => (SignificanceLossMargin, Number),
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
        [b'-', b'l', ..] => (Level, AttachedNumber),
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

pub struct Command {
    pub option: OptionId,
    pub spelling: Arg,
    pub value: Arg,
    pub count: usize,
    pub words: *const Arg,
    pub modifier: c_int,
    pub separator: u8,
    pub number: f64,
}

impl Command {
    fn new(option: OptionId, spelling: Arg) -> Self {
        Self {
            option,
            spelling,
            value: ptr::null_mut(),
            count: 0,
            words: ptr::null(),
            modifier: 0,
            separator: 0,
            number: 0.0,
        }
    }

    fn profile_error(option: OptionId, path: Arg) -> Self {
        Self {
            value: path,
            modifier: MAX_FILE_DEPTH as c_int,
            ..Self::new(option, ptr::null_mut())
        }
    }
}

// argv or an owned Profile supplies each frame. The pointed-to arrays and
// strings retain their addresses until the CLI is freed.
struct Frame {
    next: *const Arg,
    len: usize,
}

impl Frame {
    fn take(&mut self, n: usize) -> &[Arg] {
        assert!(n <= self.len);
        let words = unsafe { slice::from_raw_parts(self.next, n) };
        self.next = self.next.wrapping_add(n);
        self.len -= n;
        words
    }

    fn pop(&mut self) -> Option<Arg> {
        if self.len == 0 {
            None
        } else {
            Some(self.take(1)[0])
        }
    }

    fn words(&self) -> &[Arg] {
        unsafe { slice::from_raw_parts(self.next, self.len) }
    }

    unsafe fn decode(&mut self, spelling: Arg, name: &[u8]) -> Command {
        let (option, arity) = classify(name);
        let is_word = |p: &Arg| **p != 0 && **p != b'-' as c_char;
        let count = match arity {
            Operands::Next | Operands::Number => usize::from(self.len != 0),
            Operands::Word => usize::from(self.words().first().is_some_and(is_word)),
            Operands::Words => self.words().iter().take_while(|p| is_word(p)).count(),
            _ => 0,
        };
        let words = self.take(count);
        let value = if matches!(arity, Operands::Attached | Operands::AttachedNumber) {
            spelling.add(2)
        } else {
            words.first().copied().unwrap_or(ptr::null_mut())
        };
        let mut number: f64 = 0.0;
        if matches!(arity, Operands::Number | Operands::AttachedNumber)
            && (value.is_null()
                || libc::sscanf(value, c"%lf".as_ptr(), &mut number as *mut f64) != 1)
        {
            let error = match option {
                MaxMatches if name == b"-n" => InsufficientMatches,
                MaxMatches => InvalidMaxMatches,
                Level => InvalidLevel,
                MemoryAbortThreshold => InvalidMemoryThreshold,
                _ => InvalidNumber,
            };
            return Command::new(error, spelling);
        }
        if matches!(option, MaxMatches) && (number < 1.0 || number.is_nan()) {
            return Command::new(InsufficientMatches, spelling);
        }
        let modifier = match option {
            Format => format(value),
            CanonReduction if !value.is_null() => {
                CStr::from_ptr(value).to_bytes().iter().fold(0, |mask, c| {
                    mask | match c {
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
        Command {
            value,
            number,
            modifier,
            count,
            words: words.as_ptr(),
            ..Command::new(option, spelling)
        }
    }
}

// A multi-word option can yield multiple native updates. Decode one at a time
// so a later error cannot change previously applied settings.
struct SymbolOptions {
    kind: OptionId,
    words: Frame,
    separator: u8,
}

impl SymbolOptions {
    unsafe fn next(&mut self) -> Option<Command> {
        while let Some(word) = self.words.pop() {
            let bytes = CStr::from_ptr(word).to_bytes();
            if matches!(self.kind, SymbolNames) {
                match bytes {
                    [b':', symbol, b':', marker] if symbol == marker && self.separator == b' ' => {
                        self.separator = *marker;
                    }
                    [b':', symbol, b':', ..] => {
                        return Some(Command {
                            value: word.add(3),
                            modifier: (*symbol).into(),
                            separator: self.separator,
                            ..Command::new(RenameSymbol, word)
                        })
                    }
                    _ => return Some(Command::new(InvalidSymbolName, word)),
                }
            } else {
                let prefix = bytes
                    .iter()
                    .take_while(|&&c| c == b'.' || c.is_ascii_digit())
                    .count();
                let [b':', symbol, ..] = &bytes[prefix..] else {
                    return Some(Command::new(InvalidSymbolWeight, word));
                };
                return Some(Command {
                    modifier: (*symbol).into(),
                    number: libc::strtod(word, ptr::null_mut()),
                    ..Command::new(ReweightSymbol, word)
                });
            }
        }
        None
    }
}

pub struct Cli {
    frames: Vec<Frame>,
    profiles: Vec<Profile>,
    symbols: Option<SymbolOptions>,
    default: Option<CString>,
    initial: Option<Arg>,
}

impl Cli {
    fn default_arg(&self) -> Option<Arg> {
        self.default.as_ref().map(|s| s.as_ptr().cast_mut())
    }

    unsafe fn include(&mut self, file: Arg) -> Option<Command> {
        if file.is_null() {
            return Some(Command::profile_error(MissingInclude, file));
        }
        if *file == 0 {
            return Some(Command::profile_error(EmptyInclude, file));
        }
        match Profile::load(CStr::from_ptr(file)) {
            Ok(profile) if profile.args.is_empty() => (),
            Ok(profile) if self.frames.len() < MAX_FILE_DEPTH => {
                self.frames.push(Frame {
                    next: profile.args.as_ptr(),
                    len: profile.args.len(),
                });
                self.profiles.push(profile);
            }
            Ok(_) => return Some(Command::profile_error(ProfileDepth, file)),
            Err(1) => return Some(Command::profile_error(ProfileOpen, file)),
            Err(_) => return Some(Command::profile_error(ProfileRead, file)),
        }
        None
    }

    /// # Safety
    /// The argument array and its writable C strings must outlive this parser.
    pub unsafe fn new(argv: &[Arg]) -> Self {
        let mut root = Frame {
            next: argv.as_ptr(),
            len: argv.len(),
        };
        let default = default_path();
        let initial = if root
            .words()
            .first()
            .is_some_and(|p| CStr::from_ptr(*p).to_bytes() == b"-p")
        {
            root.pop();
            None
        } else {
            default.as_ref().map(|s| s.as_ptr().cast_mut())
        };
        Self {
            frames: vec![root],
            profiles: Vec::new(),
            symbols: None,
            default,
            initial,
        }
    }

    /// # Safety
    /// Keep the parser and its argument storage alive while using each command.
    pub unsafe fn next_command(&mut self) -> Option<Command> {
        loop {
            if let Some(symbols) = &mut self.symbols {
                if let Some(command) = symbols.next() {
                    return Some(command);
                }
                self.symbols = None;
            }
            let frame = self.frames.last_mut()?;
            let Some(spelling) = self.initial.take().or_else(|| frame.pop()) else {
                self.frames.pop();
                continue;
            };
            let name = CStr::from_ptr(spelling).to_bytes();
            let file = match name {
                b"--ries-arguments-end" => {
                    self.frames.pop();
                    continue;
                }
                b"-" => continue,
                b"-p" => match self.default_arg() {
                    Some(path) => path.add(2),
                    None => return Some(Command::profile_error(MissingDefault, spelling)),
                },
                b"--include" => frame.pop().unwrap_or(ptr::null_mut()),
                [b'-', b'p', ..] => spelling.add(2),
                _ => {
                    let mut command = frame.decode(spelling, name);
                    if matches!(command.option, SymbolNames | SymbolWeights) && command.count != 0 {
                        self.symbols = Some(SymbolOptions {
                            kind: command.option,
                            words: Frame {
                                next: command.words,
                                len: command.count,
                            },
                            separator: b' ',
                        });
                        continue;
                    }
                    if matches!(command.option, Version) {
                        command.value = self.default_arg().unwrap_or(ptr::null_mut());
                    }
                    return Some(command);
                }
            };
            if let Some(error) = self.include(file) {
                return Some(error);
            }
        }
    }
}

pub fn enable_debug(flags: &mut [u8; 128], text: &[u8]) {
    // Lowercase a–l select the right side, uppercase A–L the left side.
    for &c in text {
        match c {
            b'a'..=b'l' => flags[c.to_ascii_uppercase() as usize] |= 1,
            b'A'..=b'L' => flags[c as usize] |= 2,
            b'm'..=b'z' | b'M' | b'N' | b'Q' | b'S' | b'0' => flags[c as usize] = 1,
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_flags_accumulate_per_side_and_ignore_unknown_bytes() {
        let mut flags = [0; 128];
        enable_debug(&mut flags, b"acAkq!Zm");
        enable_debug(&mut flags, b"kLQ0");
        assert_eq!(
            (
                flags[b'A' as usize],
                flags[b'C' as usize],
                flags[b'K' as usize],
                flags[b'L' as usize]
            ),
            (3, 1, 1, 2)
        );
        for c in b"qQ0m" {
            assert_eq!(flags[*c as usize], 1);
        }
        assert_eq!(flags[b'Z' as usize], 0);
    }
}
