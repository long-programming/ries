//! Apply options that emit diagnostics or need the native search precision.
#![forbid(unsafe_code)]
use crate::cli::{enable_debug, Command, OptionId::*};
use ries_verify::{diag, short};
use ries_verify::{
    emit, Registry, Restriction, SearchError, Settings, Symbol, BLOCK_BYTES, MAX_ELEN,
    MAX_FIND_EXPR, MAX_NAME, MAX_WEIGHT,
};
use ries_verify::{Bound, InputError};
use std::ffi::CString;
use std::io::{self, Write};

pub struct Options {
    pub program: CString,
    pub catalog: crate::catalog::Selection,
    pub settings: Settings,
}

impl Options {
    pub fn finish(&mut self) -> Registry {
        self.settings.configure_machine();
        if self.settings.debug[b'z' as usize] != 0 {
            let (block, stack) = (BLOCK_BYTES, size_of::<ries_verify::Stack>());
            let max = MAX_ELEN as usize;
            let sym = size_of::<Symbol>();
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
            diag(format!(
                "init_num: nominal {} digits, usable {}\ninit_num: ulps are {}, {} ; kmbm={}\n",
                self.settings.nominal_digits,
                self.settings.usable_digits,
                short(self.settings.precision_ulp),
                short(self.settings.precision_ulp * 0.5),
                short(self.settings.min_best_match)
            ));
            self.settings
                .machine
                .print_constants(self.settings.nominal_digits as usize, emit);
        }
        match self.settings.registry() {
            Ok(registry) => registry,
            Err(SearchError::ZeroTarget) => {
                let mut err = io::stderr().lock();
                let _ = err.write_all(self.program.to_bytes());
                let _ = err.write_all(b": Target number cannot be zero.\n");
                std::process::exit(-1);
            }
            Err(e) => {
                diag(self.program.as_bytes());
                diag(format!(": {e}\n"));
                if e == SearchError::MissingConstant && self.settings.only_symbols {
                    diag("  (Note that the -S option disables all other symbols)\n");
                }
                self.usage(1);
            }
        }
    }

    pub fn missing_target(&self) -> ! {
        diag(self.program.as_bytes());
        diag(": Please specify a target number.\n\n");
        self.usage(1);
    }

    pub fn apply(&mut self, command: &Command) -> bool {
        match command.option {
            AnyExponents => self.settings.restrict_exponents = 0,
            AnySubexpressions => self.settings.restrict_subexpr = 0,
            AnyTrigArgs => self.settings.restrict_trig_args = 0,
            CanonSimplify => self.settings.no_cv_simplify = false,
            ExplicitMultiply => self.settings.explicit_multiply = true,
            MatchAllDigits => {
                self.settings.match_all_digits = true;
                self.settings.max_match_distance = -0.01;
            }
            MaxMatches => self.settings.max_matches = command.number,
            NoCanonSimplify => self.settings.no_cv_simplify = true,
            NoRefinement => self.settings.refinement = false,
            NoSlowMessages => self.settings.allow_slow_message = false,
            NoSolveForX => self.settings.solve_for_x = false,
            OneSided => self.settings.one_sided = true,
            RationalExponents => self.settings.restrict_exponents = 5,
            RationalTrigArgs => self.settings.restrict_trig_args = 5,
            TrySolveForX => self.settings.solve_for_x = true,
            WideOutput => {
                self.settings.wide_output = true;
                self.settings.relative_x = true;
            }
            Level => self.settings.level = command.number,
            Format if command.modifier >= 0 => self.settings.out_expr_format = command.modifier,
            CanonReduction if command.value.is_some() => self.settings.canon_ops = command.modifier,
            _ => return false,
        }
        true
    }
    pub fn apply_symbol(&mut self, command: &Command) -> bool {
        let full = MAX_ELEN;
        let bytes = || command.value.as_deref().unwrap().to_bytes();
        match command.option {
            RenameSymbol if bytes().len() <= MAX_NAME => {
                let mut name = bytes().to_vec();
                for byte in &mut name {
                    if *byte == command.separator {
                        *byte = b' ';
                    }
                }
                self.settings.symbols[command.modifier as usize].alias =
                    Some(CString::new(name).unwrap());
            }
            ReweightSymbol if command.number > 0.0 => {
                let weight = command.number.min(f64::from(MAX_WEIGHT));
                self.settings.symbols[command.modifier as usize].override_weight =
                    (weight + 0.5).floor() as i16;
            }
            NumericAnagram if command.value.is_some() => {
                self.settings.anagram = true;
                const DIGITS: &[u8] = b"123456789efprs";
                self.settings.allow(DIGITS, 0);
                for &symbol in bytes() {
                    if DIGITS.contains(&symbol) {
                        let count = &mut self.settings.symbols[symbol as usize].allowed;
                        *count = count.saturating_add(1);
                    }
                }
            }
            OnlySymbols if bytes().is_empty() => self.settings.show_symbols = true,
            OnlySymbols => self.settings.only(bytes()),
            EnableSymbols | DisableSymbols | OnceSymbols => {
                self.settings.restricted_symbols = true;
                let limit = match command.option {
                    DisableSymbols => 0,
                    OnceSymbols => 1,
                    _ => full,
                };
                self.settings.allow(bytes(), limit);
            }
            IntegerSubexpressions
            | RationalSubexpressions
            | ConstructibleSubexpressions
            | AlgebraicSubexpressions
            | LiouvillianSubexpressions => {
                self.settings.exact_exit |= command.modifier != 0;
                self.settings.restrict(match command.option {
                    IntegerSubexpressions => Restriction::Integer,
                    RationalSubexpressions => Restriction::Rational,
                    ConstructibleSubexpressions => Restriction::Constructible,
                    AlgebraicSubexpressions => Restriction::Algebraic,
                    _ => Restriction::Liouvillian,
                });
            }
            _ => return false,
        }
        true
    }

    pub fn print_end(&self, code: i32) -> ! {
        self.settings.empty_summary();
        std::process::exit(code)
    }

    pub fn usage(&self, status: i32) -> ! {
        ries_verify::print_help(emit);
        self.print_end(status);
    }

    // Preserve argv bytes, including filenames outside UTF-8, on both streams.
    pub fn apply_option(&mut self, cmd: &Command) {
        let spelling = cmd.spelling.as_bytes();
        let value = cmd.value.as_deref();
        let n = cmd.number;
        macro_rules! invalid {
            ($($part:expr),+) => {{
                diag(self.program.as_bytes());
                diag(": ");
                $(diag($part);)+
                self.usage(-1)
            }};
        }
        match cmd.option {
            ListConstants => {
                crate::catalog::list();
                std::process::exit(0);
            }
            Constants => {
                let names = value.and_then(|v| v.to_str().ok()).unwrap_or_default();
                if let Err(e) = self.catalog.add(names) { invalid!(e); }
            }
            Relations | RelationsTsv => { self.catalog.relations = true; self.catalog.tsv |= matches!(cmd.option, RelationsTsv); }
            Threads => {
                let count = value.and_then(|s| s.to_str().ok()?.parse::<usize>().ok());
                let Some(n) = count.filter(|n| (1..=ries_verify::MAX_THREADS).contains(n)) else {
                    invalid!(format!("--threads requires an integer from 1 to {}.\n", ries_verify::MAX_THREADS));
                };
                self.settings.threads = n;
            }
            Target => {
                if self.settings.read_target(&cmd.spelling).is_err() {
                    invalid!("Invalid decimal target or unknown option '", spelling, "'\n\n");
                }
            }
            Version => {
                let precision = if cfg!(feature = "double") { "double" } else { "long double" };
                ries_verify::print_version(precision, self.settings.nominal_digits, self.settings.usable_digits,
                    i32::from(MAX_ELEN), value, emit);
                std::process::exit(0);
            }
            ShowWork => self.settings.debug[b's' as usize] = 1,
            Debug => {
                enable_debug(&mut self.settings.debug, value.unwrap().to_bytes());
            }
            FindExpression | EvalExpression => {
                if cmd.words.is_empty() {
                    invalid!(spelling, " should be followed by compact postfix expression(s).\n\n");
                }
                if cmd.words.len() > MAX_FIND_EXPR - self.settings.expressions.len() {
                    invalid!(spelling, format!(" takes at most {MAX_FIND_EXPR} arguments.\n"));
                }
                self.settings.expressions.extend_from_slice(&cmd.words);
                self.settings.enable_output = false;
                self.settings.eval_expr |= matches!(cmd.option, EvalExpression);
            }
            MaxEquateValue | MinEquateValue | MaxTrigCycles | TrigArgumentScale => {
                let (bound, success, error) = match cmd.option {
                    MaxEquateValue => (Bound::Maximum,
                        "Equations will have both sides at most %s\n",
                        "--max-equate-value argument must be greater than --min-equate-value argument.\n"),
                    MinEquateValue => (Bound::Minimum,
                        "Equations will have both sides at least %s\n",
                        "--min-equate-value argument must be less than --max-equate-value argument.\n"),
                    MaxTrigCycles => (Bound::Cycles,
                        "Arguments of trig functions will be restricted to %s cycles on either side of zero.\n",
                        "--max-trig-cycles must be between 0.0 and 100.0\n\n"),
                    _ => (Bound::Scale,
                        "Argument of trig functions will be scaled by %s\n",
                        "--trig-argument-scale must be between 0.0 and 100.0\n\n"),
                };
                let Some(value) = value else {
                    invalid!(spelling, " should be followed by a numeric argument.\n\n");
                };
                match self.settings.inputs.set(&self.settings.machine, bound, value, self.settings.usable_digits) {
                    Err(InputError::Number) => invalid!(spelling, " should be followed by a numeric argument.\n\n"),
                    Err(InputError::Range) => invalid!(error),
                    Ok(text) => {
                        if matches!(cmd.option, TrigArgumentScale) {
                            self.settings.trig_scale = Some(value.to_owned());
                        }
                        diag(success.replace("%s", &text));
                    }
                };
            }
            DerivativeMargin => {
                if n < 0.0 {
                    invalid!(format!("--derivative-margin must be positive (I got {}).\n\n",short(n)));
                } else if n > 1e-4 {
                    invalid!("--derivative-margin value should be at most 1.0e-4.\n\n");
                }
                self.settings.derivative_margin = n;
                diag(format!("Allowing d/dx to be as small as value times {}.\n",short(n)));
            }
            MaxMatchDistance => {
                self.settings.max_match_distance = n;
                self.settings.match_all_digits = false;
                if n < 0.0 {
                    diag(format!("First match must be closer than {} times your target value.\n",short(-n)));
                } else if n == 0.0 {
                    diag("Only give an 'exact' match (if any) then exit.\n");
                } else {
                    diag(format!("First match must be closer than {}.\n",short(n)));
                }
            }
            MinMatchDistance => {
                self.settings.min_match_distance = n;
                if n == 0.0 {
                    diag("Will exit if an 'exact' match is found.\n");
                    self.settings.exact_exit = true;
                } else if n < -0.1 {
                    invalid!("--min-match-distance argument can be negative but not less than -0.1\n\n");
                } else if n < 0.0 {
                    diag(format!("Using a minimum match distance of {} times your target value.\n",short(n)));
                } else {
                    diag(format!("Using minimum match distance: {}\n",short(n)));
                }
            }
            MaxMemory => {
                self.settings.max_memory = if n.is_nan() { usize::MAX } else { n.abs() as usize };
                diag(format!("Will not use more than {} bytes of memory.\n",short(n.abs())));
            }
            MinMemory => {
                self.settings.min_memory = n.abs();
                diag(format!("Memory-hogging safeguard disabled for the first {} bytes.\n",short(self.settings.min_memory)));
            }
            MemoryAbortThreshold if n > 1.0 => {
                self.settings.slowdown_ratio = n;
                diag(format!("Memory slowness abort ratio: {}.\n",short(n)));
            }
            SignificanceLossMargin if (0.0..100.0).contains(&n) => {
                self.settings.significance_loss = 10f64.powf(-n);
                diag(format!("Using significance loss margin: {}\n",short(self.settings.significance_loss)));
            }
            RelativeRoots if self.settings.match_all_digits => {
                diag("Note: Ignoring '"); diag(spelling); diag("' because '--match-all-digits' is set.\n");
            }
            AbsoluteRoots if self.settings.wide_output => {
                diag("Note: '"); diag(spelling); diag("' option with '--wide' is redundant.\n");
            }
            RelativeRoots | AbsoluteRoots => self.settings.relative_x = matches!(cmd.option, RelativeRoots),
            ProfileOpen | ProfileRead => {
                let path = value.unwrap().to_bytes();
                let mut stderr = io::stderr().lock();
                let _ = stderr.write_all(self.program.as_bytes());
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
                diag(self.program.as_bytes());
                diag(": ");
                match cmd.option {
                    RenameSymbol => {
                        diag(format!("Symbol name can be at most {MAX_NAME} characters\n(I got '"));
                        diag(value.unwrap().to_bytes());
                        diag("')\n");
                    }
                    ReweightSymbol => diag("Symbol weight may not be 0.000000 or less.\n"),
                    InvalidSymbolName | InvalidSymbolWeight => {
                        if matches!(cmd.option, InvalidSymbolName) {
                            diag("--symbol-names argument syntax is :<sym>:name, for example\n  :-:deme   to set name of '-' to 'deme'\n");
                        } else {
                            diag("--symbol-weights argument syntax is NUMBER:<sym>, for example\n  12:^   to set weight of '^' to 12\n");
                        }
                        diag("  Instead I got '");
                        diag(spelling);
                        diag("'\n");
                    }
                    SymbolNames => diag("--symbol-names should be followed by one or more tuples\n  of the form <sym>:name, for example:\n  :-:deme   to set name of '-' to 'deme'\n"),
                    _ => diag("--symbol-weights should be followed by one or more tuples\n  of the form NUMBER:<sym>, for example 12:^   to set weight of '^' to 12\n"),
                };
                self.print_end(-1);
            }
            Format => invalid!("-F requires an output format from 0 to 3.\n\n"),
            CanonReduction => invalid!("--canon-reduction requires a set of reduction types, e.g. 'nr25'\n\n"),
            NumericAnagram => invalid!("--numeric-anagram should be followed by a string of digits.\n\n"),
            MemoryAbortThreshold => invalid!("--memory-abort-threshold should be at least 1.0, and values less than about 1.5 are unlikely to be of much use.\n\n"),
            SignificanceLossMargin => invalid!("--significance-loss-margin must be between 0.0 and 100.0\n\n"),
            InvalidNumber => invalid!(spelling, " should be followed by a numeric argument.\n\n"),
            InvalidMaxMatches => invalid!("--max-matches should be followed by a numeric argument.\nexamples:  -n7  or  --max-matches 7\n\n"),
            InsufficientMatches => invalid!("-n or --max-matches argument should be 1 or more.\nexamples:  -n7  or  --max-matches 7\n\n"),
            InvalidMemoryThreshold => invalid!("--memory-abort-threshold should be followed by a numeric\nargument larger than 1.0 (larger than 1.5 is recommended).\n\n"),
            InvalidLevel => invalid!("-l parameter requires a number, e.g. '-l3'\n\n"),
            MissingDefault => invalid!("got -p option, but could not find .ries_profile or ries_profile.txt\nin home directory.\n"),
            MissingInclude => invalid!("--include requires a filename, e.g. '--include trig.ries'\n\n"),
            EmptyInclude => invalid!("-p parameter requires a filename, e.g. '-ptrig.ries'\n\n"),
            ProfileDepth => invalid!(format!("-p parameters nested too deep (max {} levels).\n\n", cmd.modifier)),
            _ => unreachable!("settings and symbols handle other commands"),
        }
    }
}
