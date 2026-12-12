//! Command-ordered symbol restrictions and the postfix search alphabet.
use crate::cli::{Command, OptionId::*};
use crate::settings::*;
use ries_verify::{Alphabet, Symbols};
use std::ffi::{c_int, CStr, CString};

type Text = &'static CStr;
// Code, stack effect, weight, infix, Forth, description, terse and normal definitions.
// Registration order determines which equation wins a tie.
type Builtin = (u8, u8, i16, Text, Text, Text, Text, Text);

#[rustfmt::skip]
const VALUES_AND_UNARY: &[Builtin] = &[
    (b' ', b'0', 10, c"NOP", c"", c"no operation", c"", c""),
    (b'1', b'a', 10, c"1", c"", c"integer", c"", c""),
    (b'f', b'a', 18, c"phi", c"phi", c"", c"f = phi, the golden ratio, (1+sqrt(5))/2", c"phi = the golden ratio, (1+sqrt(5))/2"),
    (b'2', b'a', 13, c"2", c"", c"integer", c"", c""),
    (b'e', b'a', 16, c"e", c"e", c"", c"e = base of natural logarithms, 2.71828...", c"e = base of natural logarithms, 2.71828..."),
    (b'3', b'a', 15, c"3", c"", c"integer", c"", c""),
    (b'p', b'a', 14, c"pi", c"pi", c"", c"p = pi, 3.14159...", c"pi = 3.14159..."),
    (b'4', b'a', 16, c"4", c"", c"integer", c"", c""),
    (b'5', b'a', 17, c"5", c"", c"integer", c"", c""),
    (b'6', b'a', 18, c"6", c"", c"integer", c"", c""),
    (b'7', b'a', 18, c"7", c"", c"integer", c"", c""),
    (b'8', b'a', 19, c"8", c"", c"integer", c"", c""),
    (b'9', b'a', 19, c"9", c"", c"integer", c"", c""),
    (b'x', b'a', 15, c"x", c"", c"the variable of the equation", c"", c""),
    (b'n', b'b',  7, c"-", c"neg", c"negate", c"n = negative", c""),
    (b'r', b'b',  7, c"1/", c"recip", c"reciprocal", c"", c""),
    (b's', b'b',  9, c"^2", c"dup*", c"square", c"", c""),
    (b'q', b'b',  9, c"sqrt", c"sqrt", c"", c"q = square root", c"sqrt(x) = square root"),
    (b'l', b'b', 13, c"ln", c"ln", c"", c"l = ln, natural logarithm or log base e", c"ln(x) = natural logarithm or log base e"),
    (b'E', b'b', 13, c"e^", c"exp", c"natural exponent function", c"", c""),
];

#[rustfmt::skip]
const PI_TRIG: &[Builtin] = &[
    (b'S', b'b', 13, c"sinpi", c"sinpi", c"sinpi", c"S(x) = sinpi(x) = sin(pi * x)", c"sinpi(X) = sin(pi * x)"),
    (b'C', b'b', 13, c"cospi", c"cospi", c"cospi", c"C(x) = cospi(x) = cos(pi * x)", c"cospi(X) = cos(pi * x)"),
    (b'T', b'b', 16, c"tanpi", c"tanpi", c"tanpi", c"T(x) = tanpi(x) = tan(pi * x)", c"tanpi(X) = tan(pi * x)"),
];

#[rustfmt::skip]
const TRIG: &[Builtin] = &[
    (b'S', b'b', 13, c"sin", c"sin", c"sine", c"S(x) = sine", c""),
    (b'C', b'b', 13, c"cos", c"cos", c"cosine", c"C(x) = cosine", c""),
    (b'T', b'b', 16, c"tan", c"tan", c"tangent", c"T(x) = tangent", c""),
];

#[rustfmt::skip]
const REMAINING: &[Builtin] = &[
    (b'W', b'b', 15, c"W", c"W", c"W", c"W(x) = LambertW(x) = inverse(x=w*e^w)", c"W(x) = LambertW(x) = inverse(x=w*e^w)"),
    (b'+', b'c',  4, c"+", c"+", c"add", c"", c""),
    (b'-', b'c',  5, c"-", c"-", c"subtract", c"", c""),
    (b'*', b'c',  4, c"*", c"*", c"multiply", c"", c""),
    (b'/', b'c',  5, c"/", c"/", c"divide", c"", c""),
    (b'^', b'c',  6, c"^", c"**", c"A ^ B = A to the power of B", c"", c""),
    (b'v', b'c',  7, c"\"/", c"root", c"", c"A v B = Ath root of B", c"A\"/B = Ath root of B"),
    (b'L', b'c',  9, c"log_", c"logN", c"", c"A L B = logarithm to base A of B = ln(B) / ln(A)", c"log_A(B) = logarithm to base A of B = ln(B) / ln(A)"),
    (b'A', b'c',  9, c"atan2", c"atan2", c"", c"s A c = arctan2(s,c)", c"atan2(s,c) = Angle of ray from origin through point (c,s)"),
    (2, b'c',  0, c"!/", c"", c"", c"", c""),
    (1, b'c',  0, c"!-", c"", c"", c"", c""),
    (3, b'c',  0, c"><", c"", c"", c"", c""),
    (4, b'c',  0, c"!^", c"", c"", c"", c""),
    (b'(', 0, 10, c"(", c"", c"", c"", c""),
    (b',', 0, 10, c",", c"", c"", c"", c""),
    (b')', 0, 10, c")", c"", c"", c"", c""),
    (b'=', 0, 10, c"=", c"", c"", c"", c""),
];

pub(crate) struct Symbol {
    effect: u8,
    pub(crate) weight: i16,
    pub allowed: i16,
    pub(crate) definition: Option<Text>,
    description: Text,
    infix: Text,
    forth: Option<Text>,
    alias: Option<CString>,
    override_weight: i16,
}

pub(crate) const EMPTY: Symbol = Symbol {
    effect: 0,
    weight: 0,
    allowed: MAX_ELEN,
    definition: None,
    description: c"",
    infix: c"",
    forth: None,
    alias: None,
    override_weight: -1,
};

pub struct Registry {
    groups: [Vec<(u8, i16)>; 3],
    masks: [u32; 256],
}

const TRANSCENDENTAL: i16 = 1;
const ELEMENTARY: i16 = 2;
const ALGEBRAIC: i16 = 3;
const CONSTRUCTIBLE: i16 = 4;
pub const RATIONAL: i16 = 5;
const INTEGER: i16 = 6;
const MAX_WEIGHT: i16 = 100;
pub const MAX_NAME: usize = 24;

impl Symbol {
    fn name(&self) -> &CStr {
        self.alias.as_deref().unwrap_or(self.infix)
    }
}

impl Settings {
    pub fn display(&self) -> Symbols<'_> {
        Symbols {
            effects: self.symbols.each_ref().map(|s| s.effect),
            infix: self.symbols.each_ref().map(|s| s.name().to_bytes()),
            forth: self
                .symbols
                .each_ref()
                .map(|s| s.alias.as_deref().or(s.forth).map(CStr::to_bytes)),
        }
    }
    fn allow(&mut self, symbols: &[u8], count: i16) {
        for &symbol in symbols {
            self.symbols[symbol as usize].allowed = count;
        }
    }
    fn allow_all(&mut self, count: i16) {
        for entry in &mut self.symbols {
            entry.allowed = count;
        }
    }
    pub unsafe fn check_integer_mode(&mut self, too_large: bool) {
        if self.restrict_subexpr == INTEGER && (self.target_tag != INTEGER || too_large) {
            if self.enable_output {
                let why = if self.target_tag != INTEGER {
                    c"isn't an integer"
                } else {
                    c"is too large"
                };
                libc::printf(
                    c"ries: Replacing -i with -r because target %s.\n".as_ptr(),
                    why.as_ptr(),
                );
            }
            self.set_restrict_rat();
        }
    }

    fn set_restrict_rat(&mut self) {
        self.restrict_subexpr = RATIONAL;
        self.allow(b"pefqASCTlvLEWs^", 0);
        self.allow(b"+-*/nr", MAX_ELEN);
        self.allow(b"x", 1);
    }

    pub unsafe fn apply_symbol(&mut self, command: &Command) -> bool {
        let full = MAX_ELEN;
        let bytes = || CStr::from_ptr(command.value).to_bytes();
        match command.option {
            RenameSymbol if bytes().len() <= MAX_NAME => {
                let mut name = bytes().to_vec();
                for byte in &mut name {
                    if *byte == command.separator {
                        *byte = b' ';
                    }
                }
                self.symbols[command.modifier as usize].alias = Some(CString::new(name).unwrap());
            }
            ReweightSymbol if command.number > 0.0 => {
                let weight = command.number.min(f64::from(MAX_WEIGHT));
                self.symbols[command.modifier as usize].override_weight =
                    (weight + 0.5).floor() as i16;
            }
            NumericAnagram if !command.value.is_null() => {
                self.anagram = true;
                const DIGITS: &[u8] = b"123456789efprs";
                self.allow(DIGITS, 0);
                for &symbol in bytes() {
                    if DIGITS.contains(&symbol) {
                        let count = &mut self.symbols[symbol as usize].allowed;
                        *count = count.saturating_add(1);
                    }
                }
            }
            OnlySymbols if bytes().is_empty() => self.show_symbols = true,
            OnlySymbols | EnableSymbols | DisableSymbols | OnceSymbols => {
                self.restricted_symbols = true;
                let limit = match command.option {
                    OnlySymbols => {
                        self.only_symbols = true;
                        let x = self.symbols[b'x' as usize].allowed;
                        self.allow_all(0);
                        self.allow(b"x", x);
                        full
                    }
                    DisableSymbols => 0,
                    OnceSymbols => 1,
                    _ => full,
                };
                self.allow(bytes(), limit);
            }
            IntegerSubexpressions
            | RationalSubexpressions
            | ConstructibleSubexpressions
            | AlgebraicSubexpressions
            | LiouvillianSubexpressions => {
                self.exact_exit |= command.modifier != 0;
                match command.option {
                    IntegerSubexpressions => {
                        self.restrict_subexpr = INTEGER;
                        self.allow(b"pefqASCTlvLEW", 0);
                    }
                    RationalSubexpressions => self.set_restrict_rat(),
                    ConstructibleSubexpressions => {
                        self.restrict_subexpr = CONSTRUCTIBLE;
                        self.allow(b"peASCTl^vLEW", 0);
                        self.allow(b"+-*/nrsqf", full);
                        self.allow(b"x", 1);
                    }
                    _ => {
                        self.allow(b"pelLEWA", 0);
                        self.allow(b"+-*/nrsqfx^vSCT", full);
                        if matches!(command.option, AlgebraicSubexpressions) {
                            self.restrict_subexpr = ALGEBRAIC;
                            self.restrict_exponents = RATIONAL;
                            self.restrict_trig_args = RATIONAL;
                            self.inputs.pi_units();
                            self.trig_scale = None;
                        } else {
                            self.allow(b"eplEL", full);
                            self.restrict_subexpr = TRANSCENDENTAL;
                            self.restrict_exponents = ELEMENTARY;
                            self.restrict_trig_args = ELEMENTARY;
                        }
                    }
                }
            }
            _ => return false,
        }
        true
    }

    pub unsafe fn register(&mut self, pi_units: bool, radians: bool) -> Registry {
        if self.symbols[b'x' as usize].allowed != 1 {
            self.allow(b"x", MAX_ELEN);
        }
        let mut groups = std::array::from_fn::<_, 3, _>(|_| Vec::new());
        let trig = if pi_units { PI_TRIG } else { TRIG };
        for &(code, effect, weight, infix, forth, desc, terse, normal) in
            VALUES_AND_UNARY.iter().chain(trig).chain(REMAINING)
        {
            let entry = &mut self.symbols[code as usize];
            entry.effect = effect;
            let definition = if self.out_expr_format == 2 {
                normal
            } else {
                terse
            };
            entry.definition = (!definition.is_empty()).then_some(definition);
            entry.description = desc;
            entry.infix = infix;
            entry.forth = (!forth.is_empty()).then_some(forth);
            // Internal operators represent reversed arguments during rendering.
            if code < 10 {
                continue;
            }
            entry.weight = if entry.override_weight >= 0 {
                entry.override_weight
            } else {
                weight
            };
            if entry.allowed != 0 && matches!(effect, b'a'..=b'c') {
                groups[(effect - b'a') as usize].push((code, entry.weight));
            }
        }
        self.symbols[b'.' as usize].infix = c" ";
        self.symbols[b'.' as usize].alias = None;
        if groups[0].len() < 2 {
            libc::printf(
                c"%s: You must allow at least one constant symbol.\n".as_ptr(),
                self.program.as_ptr(),
            );
            if self.only_symbols {
                libc::printf(c"  (Note that the -S option disables all other symbols)\n".as_ptr());
            }
            self.usage(1);
        }
        if groups[1].is_empty() && groups[2].is_empty() {
            libc::printf(
                c"%s: You must allow at least one operator symbol.\n".as_ptr(),
                self.program.as_ptr(),
            );
            self.usage(1);
        }
        let limits = std::array::from_fn(|i| self.symbols[i].allowed);
        let debug = self.debug[b'x' as usize] != 0;
        let masks = ries_verify::pruning_rules(&limits, MAX_ELEN, radians, debug);
        Registry { groups, masks }
    }

    pub unsafe fn show(&self) {
        use libc::printf;
        for (effect, title) in [
            (b'a', c"Explicit values"),
            (b'b', c"Functions of one argument"),
            (b'c', c"Functions of two arguments"),
        ] {
            printf(
                c"%s:\n sym seft wght name description\n".as_ptr(),
                title.as_ptr(),
            );
            for (op, symbol) in self.symbols.iter().enumerate().skip(10) {
                if symbol.allowed == 0 || symbol.effect != effect {
                    continue;
                }
                printf(
                    c"  %c    %c   %2d   %-4s".as_ptr(),
                    op as c_int,
                    c_int::from(effect),
                    c_int::from(symbol.weight),
                    symbol.name().as_ptr(),
                );
                let desc = symbol.definition.unwrap_or(symbol.description);
                printf(c" %s".as_ptr(), desc.as_ptr());
                libc::putchar(10);
            }
            libc::putchar(10);
        }
        printf(c"%s: Exiting now (to do an equation search, omit '-S' or include\n  symbol names, for example: 'ries 3.14159 -S123456789+/')\n".as_ptr(),self.program.as_ptr());
    }

    // Integer mode can fall back to rational after registration. Preserve the
    // registered order and rules but apply the final per-symbol allowances.
    pub fn alphabet(&self, reg: &Registry) -> Alphabet {
        let limits = std::array::from_fn(|i| self.symbols[i].allowed);
        Alphabet::new(&reg.groups, limits, MAX_ELEN, &reg.masks)
    }

    pub fn repeated_x(&self) -> bool {
        self.symbols[b'x' as usize].allowed > 1
    }
}
