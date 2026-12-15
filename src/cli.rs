//! Decode raw argv bytes and profile operands in command order.
use crate::profile::{default_path, Profile};
use std::ffi::{c_int, CStr, CString};
use std::iter::Peekable;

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
    Constants,
    Relations,
    RelationsTsv,
    ListConstants,
    Threads,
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

type Frame = Peekable<Box<dyn Iterator<Item = CString>>>;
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
        b"--constants" => (Constants, Next),
        b"--relations" => (Relations, None),
        b"--relations-tsv" => (RelationsTsv, None),
        b"--list-constants" => (ListConstants, None),
        b"--threads" => (Threads, Next),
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

fn format(value: &CStr) -> c_int {
    if value.is_empty() {
        return 3;
    }
    value
        .to_str()
        .ok()
        .and_then(|s| {
            s.trim_matches(|c| matches!(c, ' ' | '\t'..='\r'))
                .parse()
                .ok()
        })
        .filter(|n| (0..=3).contains(n))
        .unwrap_or(-1)
}

pub struct Command {
    pub option: OptionId,
    pub spelling: CString,
    pub value: Option<CString>,
    pub words: Vec<CString>,
    pub modifier: c_int,
    pub separator: u8,
    pub number: f64,
}

fn word(s: &CString) -> bool {
    !s.as_bytes().is_empty() && !s.as_bytes().starts_with(b"-")
}

impl Command {
    fn new(option: OptionId, spelling: CString) -> Self {
        Self {
            option,
            spelling,
            value: None,
            words: Vec::new(),
            modifier: 0,
            separator: b' ',
            number: 0.0,
        }
    }

    fn decode(spelling: CString, frame: &mut Frame) -> Self {
        let (option, arity) = classify(spelling.as_bytes());
        let mut cmd = Self::new(option, spelling);
        let name = cmd.spelling.as_bytes();
        cmd.value = match arity {
            Operands::Next | Operands::Number => frame.next(),
            Operands::Word => frame.next_if(word),
            Operands::Attached | Operands::AttachedNumber => {
                Some(CString::new(&name[2..]).unwrap())
            }
            Operands::Words | Operands::None => None,
        };
        if matches!(arity, Operands::Words) && matches!(option, FindExpression | EvalExpression) {
            while let Some(arg) = frame.next_if(word) {
                cmd.words.push(arg);
                if cmd.words.len() > ries_verify::MAX_FIND_EXPR {
                    break;
                }
            }
        }
        if matches!(arity, Operands::Number | Operands::AttachedNumber) {
            // Match upstream's numeric prefix and hexadecimal option syntax.
            let valid = cmd.value.as_ref().is_some_and(|s| unsafe {
                libc::sscanf(s.as_ptr(), c"%lf".as_ptr(), &mut cmd.number as *mut f64) == 1
            });
            if !valid {
                cmd.option = match option {
                    MaxMatches if name == b"-n" => InsufficientMatches,
                    MaxMatches => InvalidMaxMatches,
                    Level => InvalidLevel,
                    MemoryAbortThreshold => InvalidMemoryThreshold,
                    _ => InvalidNumber,
                };
                return cmd;
            }
        }
        if matches!(option, MaxMatches) && (cmd.number < 1.0 || cmd.number.is_nan()) {
            cmd.option = InsufficientMatches;
        }
        cmd.modifier = match option {
            Format => format(cmd.value.as_deref().unwrap()),
            CanonReduction => {
                cmd.value
                    .as_deref()
                    .unwrap_or(c"")
                    .to_bytes()
                    .iter()
                    .fold(0, |mask, c| {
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
        cmd
    }
}

// Multi-word symbol options take effect in order, up to the first error.
struct SymbolOptions {
    kind: OptionId,
    separator: u8,
}

impl SymbolOptions {
    fn next(&mut self, frame: &mut Frame) -> Option<Command> {
        while let Some(word) = frame.next_if(word) {
            let bytes = word.as_bytes();
            if matches!(self.kind, SymbolNames) {
                match bytes {
                    [b':', symbol, b':', marker] if symbol == marker && self.separator == b' ' => {
                        self.separator = *marker;
                    }
                    [b':', symbol, b':', name @ ..] => {
                        return Some(Command {
                            value: Some(CString::new(name).unwrap()),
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
                    number: unsafe { libc::strtod(word.as_ptr(), std::ptr::null_mut()) },
                    ..Command::new(ReweightSymbol, word)
                });
            }
        }
        None
    }
}

pub struct Cli {
    frames: Vec<Frame>,
    symbols: Option<SymbolOptions>,
    default: Option<CString>,
    initial: Option<CString>,
}

impl Cli {
    pub fn new(argv: impl Iterator<Item = CString> + 'static) -> Self {
        let mut root: Frame = (Box::new(argv) as Box<dyn Iterator<Item = _>>).peekable();
        let default = default_path();
        let initial = if root.next_if(|s| s.as_bytes() == b"-p").is_some() {
            None
        } else {
            default.clone()
        };
        Self {
            frames: vec![root],
            symbols: None,
            default,
            initial,
        }
    }

    fn include(&mut self, file: CString) -> Option<Command> {
        let error = if file.as_bytes().is_empty() {
            EmptyInclude
        } else {
            match Profile::load(&file) {
                Ok(profile) => {
                    let mut frame: Frame =
                        (Box::new(profile) as Box<dyn Iterator<Item = _>>).peekable();
                    frame.peek()?;
                    if self.frames.len() < MAX_FILE_DEPTH {
                        self.frames.push(frame);
                        return None;
                    }
                    ProfileDepth
                }
                Err(1) => ProfileOpen,
                Err(_) => ProfileRead,
            }
        };
        Some(Command {
            value: Some(file),
            modifier: MAX_FILE_DEPTH as c_int,
            ..Command::new(error, CString::default())
        })
    }
}

impl Iterator for Cli {
    type Item = Command;
    fn next(&mut self) -> Option<Command> {
        loop {
            let frame = self.frames.last_mut()?;
            if let Some(symbols) = &mut self.symbols {
                if let Some(command) = symbols.next(frame) {
                    return Some(command);
                }
                self.symbols = None;
            }
            let Some(spelling) = self.initial.take().or_else(|| frame.next()) else {
                self.frames.pop();
                continue;
            };
            let file = match spelling.as_bytes() {
                b"--ries-arguments-end" => {
                    self.frames.pop();
                    continue;
                }
                b"-" => continue,
                b"-p" => match &self.default {
                    Some(path) => CString::new(&path.as_bytes()[2..]).unwrap(),
                    None => return Some(Command::new(MissingDefault, spelling)),
                },
                b"--include" => match frame.next() {
                    Some(path) => path,
                    None => return Some(Command::new(MissingInclude, spelling)),
                },
                [b'-', b'p', path @ ..] => CString::new(path).unwrap(),
                _ => {
                    let mut command = Command::decode(spelling, frame);
                    if matches!(command.option, SymbolNames | SymbolWeights)
                        && frame.peek().is_some_and(word)
                    {
                        self.symbols = Some(SymbolOptions {
                            kind: command.option,
                            separator: b' ',
                        });
                        continue;
                    }
                    if matches!(command.option, Version) {
                        command.value = self.default.clone();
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
    fn commands_can_outlive_their_source_and_keep_raw_bytes() {
        let mut commands = {
            let args = [
                c"-p",
                c"--symbol-names",
                c":x:\xff",
                c"--eval-expression",
                c"x2+",
                c"x3+",
            ];
            Cli::new(args.into_iter().map(CStr::to_owned)).collect::<Vec<_>>()
        };
        assert_eq!(commands.len(), 2);
        let eval = commands.pop().unwrap();
        assert_eq!(eval.words, [c"x2+".to_owned(), c"x3+".to_owned()]);
        assert_eq!(commands[0].value.as_deref(), Some(c"\xff"));
    }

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
