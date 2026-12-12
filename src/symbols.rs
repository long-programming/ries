//! Command-ordered symbol restrictions and the postfix search alphabet.
use crate::cli::{Command, OptionId::*};
use crate::settings::*;
use ries_verify::{Alphabet, Symbols};
use std::ffi::{c_char, c_int, CStr};
use std::ptr;
use std::sync::OnceLock;

#[no_mangle]
pub(crate) static mut display_symbols: Symbols = Symbols {
    effects: [0; 256],
    infix: [ptr::null(); 256],
    forth: [ptr::null(); 256],
};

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

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Symbol {
    effect: u8,
    pub(crate) weight: i16,
    allowed: i16,
    pub(crate) definition: *const c_char,
    description: *const c_char,
    infix: *const c_char,
    forth: *const c_char,
    override_weight: i16,
}

const EMPTY: Symbol = Symbol {
    effect: 0,
    weight: 0,
    allowed: 0,
    definition: ptr::null(),
    description: ptr::null(),
    infix: c"".as_ptr(),
    forth: ptr::null(),
    override_weight: -1,
};

struct Registry {
    groups: [Vec<(u8, i16)>; 3],
    masks: [u32; 256],
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

extern "C" {
    pub(crate) static ries_max_elen: i16;
}

// Profile and argv storage outlive the single-threaded search. Native display
// and evaluation code borrow this table and mark the definitions they use.
#[no_mangle]
pub(crate) static mut sym_attrs: [Symbol; 256] = [EMPTY; 256];

unsafe fn allow(symbols: &[u8], count: i16) {
    for &symbol in symbols {
        sym_attrs[symbol as usize].allowed = count;
    }
}

unsafe fn allow_all(count: i16) {
    let table = &raw mut sym_attrs;
    for entry in &mut *table {
        entry.allowed = count;
    }
}

pub unsafe fn initialize() {
    allow_all(ries_max_elen);
    allow(b"W", 0);
}

const TRANSCENDENTAL: i16 = 1;
const ELEMENTARY: i16 = 2;
const ALGEBRAIC: i16 = 3;
const CONSTRUCTIBLE: i16 = 4;
pub const RATIONAL: i16 = 5;
const INTEGER: i16 = 6;
const MAX_WEIGHT: i16 = 100;
pub const MAX_NAME: usize = 24;

pub unsafe fn check_integer_mode(too_large: bool) {
    if g_restrict_subexpr == INTEGER && (g_targ_tags != INTEGER || too_large) {
        if g_enable_output != 0 {
            let why = if g_targ_tags != INTEGER {
                c"isn't an integer"
            } else {
                c"is too large"
            };
            libc::printf(
                c"ries: Replacing -i with -r because target %s.\n".as_ptr(),
                why.as_ptr(),
            );
        }
        set_restrict_rat();
    }
}

unsafe fn set_restrict_rat() {
    g_restrict_subexpr = RATIONAL;
    allow(b"pefqASCTlvLEWs^", 0);
    allow(b"+-*/nr", ries_max_elen);
    allow(b"x", 1);
}

pub unsafe fn apply(command: &Command) -> bool {
    let full = ries_max_elen;
    let bytes = || CStr::from_ptr(command.value).to_bytes();
    match command.option {
        RenameSymbol if bytes().len() <= MAX_NAME => {
            let len = bytes().len();
            // argv and profile strings are writable and live through the search.
            for byte in std::slice::from_raw_parts_mut(command.value.cast::<u8>(), len) {
                if *byte == command.separator {
                    *byte = b' ';
                }
            }
            let sym = &mut sym_attrs[command.modifier as usize];
            sym.infix = command.value;
            sym.forth = command.value;
        }
        ReweightSymbol if command.number > 0.0 => {
            let weight = command.number.min(f64::from(MAX_WEIGHT));
            sym_attrs[command.modifier as usize].override_weight = (weight + 0.5).floor() as i16;
        }
        NumericAnagram if !command.value.is_null() => {
            g_anagram = 1;
            const DIGITS: &[u8] = b"123456789efprs";
            allow(DIGITS, 0);
            for &symbol in bytes() {
                if DIGITS.contains(&symbol) {
                    let count = &mut sym_attrs[symbol as usize].allowed;
                    *count = count.saturating_add(1);
                }
            }
        }
        OnlySymbols if bytes().is_empty() => g_show_ss = 1,
        OnlySymbols | EnableSymbols | DisableSymbols | OnceSymbols => {
            NOS_options = 1;
            let limit = match command.option {
                OnlySymbols => {
                    S_option = 1;
                    let x = sym_attrs[b'x' as usize].allowed;
                    allow_all(0);
                    allow(b"x", x);
                    full
                }
                DisableSymbols => 0,
                OnceSymbols => 1,
                _ => full,
            };
            allow(bytes(), limit);
        }
        IntegerSubexpressions
        | RationalSubexpressions
        | ConstructibleSubexpressions
        | AlgebraicSubexpressions
        | LiouvillianSubexpressions => {
            g_exact_exit |= command.modifier;
            match command.option {
                IntegerSubexpressions => {
                    g_restrict_subexpr = INTEGER;
                    allow(b"pefqASCTlvLEW", 0);
                }
                RationalSubexpressions => set_restrict_rat(),
                ConstructibleSubexpressions => {
                    g_restrict_subexpr = CONSTRUCTIBLE;
                    allow(b"peASCTl^vLEW", 0);
                    allow(b"+-*/nrsqf", full);
                    allow(b"x", 1);
                }
                _ => {
                    allow(b"pelLEWA", 0);
                    allow(b"+-*/nrsqfx^vSCT", full);
                    if matches!(command.option, AlgebraicSubexpressions) {
                        g_restrict_subexpr = ALGEBRAIC;
                        g_restrict_exponents = RATIONAL;
                        g_restrict_trig_args = RATIONAL;
                        crate::options::pi_units();
                    } else {
                        allow(b"eplEL", full);
                        g_restrict_subexpr = TRANSCENDENTAL;
                        g_restrict_exponents = ELEMENTARY;
                        g_restrict_trig_args = ELEMENTARY;
                    }
                }
            }
        }
        _ => return false,
    }
    true
}

fn optional(text: Text) -> *const c_char {
    if text.is_empty() {
        ptr::null()
    } else {
        text.as_ptr()
    }
}

pub unsafe fn register(pi_units: bool, radians: bool, lambert: bool) {
    if !lambert && sym_attrs[b'W' as usize].allowed != 0 {
        libc::printf(
            c"%s: The Lambert W function 'W' requires the stand-alone maths library.\n".as_ptr(),
            g_argv0,
        );
        crate::options::usage(1);
    }
    if sym_attrs[b'x' as usize].allowed != 1 {
        allow(b"x", ries_max_elen);
    }
    let mut groups = std::array::from_fn::<_, 3, _>(|_| Vec::new());
    let trig = if pi_units { PI_TRIG } else { TRIG };
    for &(code, effect, weight, infix, forth, desc, terse, normal) in
        VALUES_AND_UNARY.iter().chain(trig).chain(REMAINING)
    {
        let entry = &mut sym_attrs[code as usize];
        entry.effect = effect;
        entry.definition = optional(if out_expr_format == 2 { normal } else { terse });
        entry.description = desc.as_ptr();
        if *entry.infix == 0 {
            entry.infix = infix.as_ptr();
            if !forth.is_empty() {
                entry.forth = forth.as_ptr();
            }
        }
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
    sym_attrs[b'.' as usize].infix = c" ".as_ptr();
    for (i, op) in (&*std::ptr::addr_of!(sym_attrs)).iter().enumerate() {
        display_symbols.effects[i] = op.effect;
        display_symbols.infix[i] = op.infix;
        display_symbols.forth[i] = op.forth;
    }
    if groups[0].len() < 2 {
        libc::printf(
            c"%s: You must allow at least one constant symbol.\n".as_ptr(),
            g_argv0,
        );
        if S_option != 0 {
            libc::printf(c"  (Note that the -S option disables all other symbols)\n".as_ptr());
        }
        crate::options::usage(1);
    }
    if groups[1].is_empty() && groups[2].is_empty() {
        libc::printf(
            c"%s: You must allow at least one operator symbol.\n".as_ptr(),
            g_argv0,
        );
        crate::options::usage(1);
    }
    let limits = std::array::from_fn(|i| sym_attrs[i].allowed);
    let debug = debug_flags[b'x' as usize] != 0;
    let masks = ries_verify::pruning_rules(&limits, ries_max_elen, radians, debug);
    REGISTRY.get_or_init(|| Registry { groups, masks });
}

pub unsafe fn show() {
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
        for (op, symbol) in (&*std::ptr::addr_of!(sym_attrs))
            .iter()
            .enumerate()
            .skip(10)
        {
            if symbol.allowed == 0 || symbol.effect != effect {
                continue;
            }
            printf(
                c"  %c    %c   %2d   %-4s".as_ptr(),
                op as c_int,
                c_int::from(effect),
                c_int::from(symbol.weight),
                symbol.infix,
            );
            let desc = if symbol.definition.is_null() {
                symbol.description
            } else {
                symbol.definition
            };
            if !desc.is_null() {
                printf(c" %s".as_ptr(), desc);
            }
            libc::putchar(10);
        }
        libc::putchar(10);
    }
    printf(c"%s: Exiting now (to do an equation search, omit '-S' or include\n  symbol names, for example: 'ries 3.14159 -S123456789+/')\n".as_ptr(),g_argv0);
}

// Integer mode can fall back to rational after registration. Preserve the
// registered order and rules but apply the final per-symbol allowances.
pub unsafe fn alphabet() -> Alphabet {
    let reg = REGISTRY
        .get()
        .expect("symbols are registered before search");
    let limits = std::array::from_fn(|i| sym_attrs[i].allowed);
    Alphabet::new(&reg.groups, limits, ries_max_elen, &reg.masks)
}

pub unsafe fn repeated_x() -> bool {
    sym_attrs[b'x' as usize].allowed > 1
}
