//! Format the last complete postfix term, including the top of a partial evaluation stack.
use std::ffi::{c_char, CStr};
use std::ptr;

const REV_SUB: u8 = 1;
const REV_DIV: u8 = 2;
const REV_POW: u8 = 4;
pub(super) type Trace = extern "C" fn(*const u8, usize);

#[repr(C)]
pub struct Symbols {
    pub effects: [u8; 256],
    pub infix: [*const c_char; 256],
    pub forth: [*const c_char; 256],
}

fn preprocess(
    mut input: &[u8],
    effects: &[u8; 256],
    trace: Option<Trace>,
    limit: usize,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 2);
    let mut log = Vec::new();
    if trace.is_some() {
        log.extend_from_slice(b"infix.preproc input [");
        log.extend_from_slice(input);
        log.extend_from_slice(b"]\n");
    }
    while !input.is_empty() {
        let (used, message): (usize, &[u8]) = match input {
            [b'-', b'n', ..] => {
                out.push(REV_SUB);
                (2, b"[-n]->[_]")
            }
            [b'/', b'r', ..] => {
                out.push(REV_DIV);
                (2, b"[/r]->[\\]")
            }
            [b'n', atom, b'+', ..] if effects[*atom as usize] == b'a' => {
                out.extend([*atom, REV_SUB]);
                (3, b"[nA+]->[A_]")
            }
            [b' ', ..] => (1, b""),
            [b's', ..] => {
                out.extend(b"2^");
                (1, b"[s]->[2^]")
            }
            [b'r', ..] => {
                out.extend([b'1', REV_DIV]);
                (1, b"[r]->[1\\]")
            }
            [b'E', ..] => {
                out.extend([b'e', REV_POW]);
                (1, b"[E]->[e`]")
            }
            [op, ..] => {
                out.push(*op);
                (1, b"")
            }
            [] => unreachable!(),
        };
        if trace.is_some() && !message.is_empty() {
            log.extend(b"  ");
            log.extend_from_slice(message);
            log.push(b'\n');
        }
        input = &input[used..];
    }
    if let Some(emit) = trace {
        log.extend(b"  result: [");
        log.extend(out.iter().take(limit).map(|&op| match op {
            REV_SUB => b'_',
            REV_DIV => b'\\',
            REV_POW => b'`',
            other => other,
        }));
        log.extend(b"]\n");
        emit(log.as_ptr(), log.len());
    }
    out
}

struct Term {
    op: u8,
    text: Vec<u8>,
}

impl Term {
    fn append(&self, out: &mut Vec<u8>, parens: bool) {
        if parens {
            out.push(b'(');
        }
        out.extend_from_slice(&self.text);
        if parens {
            out.push(b')');
        }
    }
}

struct Infix<'a> {
    effects: &'a [u8; 256],
    explicit_multiply: bool,
    atan_flags: u8, // bit 0: one argument, bit 1: two arguments (for the legend)
}

impl Infix<'_> {
    fn effect(&self, op: u8) -> u8 {
        self.effects[op as usize]
    }

    fn term(&mut self, input: &mut Vec<u8>) -> Option<Term> {
        let op = input.pop()?;
        let mut text = Vec::new();
        match self.effect(op) {
            b'a' => text.push(op),
            b'b' => {
                let arg = self.term(input)?;
                text.push(op);
                arg.append(&mut text, op != b'n' || self.effect(arg.op) == b'c');
            }
            b'c' => {
                let right = self.term(input)?;
                let left = self.term(input)?;
                return Some(self.binary(op, left, right));
            }
            _ => {}
        }
        Some(Term { op, text })
    }

    fn binary(&mut self, mut op: u8, mut left: Term, mut right: Term) -> Term {
        let swap = match op {
            b'+' => self.effect(left.op) == b'a' && left.op != b'x',
            b'*' => {
                (self.effect(left.op) != b'a'
                    && self.effect(right.op) == b'a'
                    && (right.op != b'x' || left.text.contains(&b'x')))
                    || (left.op == b'x' && !right.text.contains(&b'x'))
                    || (self.effect(left.op) == b'a' && right.op.is_ascii_digit())
            }
            b'v' | b'L' | REV_SUB | REV_DIV | REV_POW => true,
            _ => false,
        };
        if swap {
            std::mem::swap(&mut left, &mut right);
        }
        op = match op {
            REV_SUB => b'-',
            REV_DIV => b'/',
            REV_POW => b'^',
            _ => op,
        };
        let (a, b) = (left.op, right.op);
        let paren_a = match self.effect(a) {
            b'c' => {
                !(b"+*/^vA".contains(&a) && b"+-".contains(&op)
                    || b"*^vA".contains(&a) && b"*/A".contains(&op))
            }
            b'a' => false,
            _ => op == b'L',
        };
        let paren_b = if self.effect(b) == b'c' {
            !(op == b'+' && b"+-*/^vA".contains(&b)
                || b"-*".contains(&op) && b"*/^vA".contains(&b)
                || b"/A".contains(&op) && b"^vA".contains(&b))
        } else {
            op == b'L'
        };

        let mut text = Vec::with_capacity(left.text.len() + right.text.len() + 7);
        if b"LA".contains(&op) {
            text.push(op);
        }
        if op == b'A' {
            text.push(b'(');
        }
        left.append(&mut text, paren_a);
        let show_right = op != b'A' || b != b'1';
        match op {
            b'*' if !self.explicit_multiply => {
                let starts_low =
                    right.text.first().copied().unwrap_or(0) as c_char <= b'9' as c_char;
                if a <= b'9' && paren_b {
                    // A leading digit directly before a parenthesized factor.
                } else if (a <= b'9' && starts_low) || b == b'n' {
                    text.push(b'*');
                } else if self.effect(a) != b'a' || self.effect(b) != b'a' || !starts_low {
                    text.push(b'.'); // expands to a space
                } else {
                    text.push(b'*');
                }
            }
            b'A' => {
                self.atan_flags |= if show_right { 2 } else { 1 };
                if show_right {
                    text.push(b',');
                }
            }
            b'L' => {}
            _ => text.push(op),
        }
        if show_right {
            right.append(&mut text, paren_b);
        }
        if op == b'A' {
            text.push(b')');
        }
        Term { op, text }
    }
}

// The caller supplies initialized C strings in the symbol table and a writable
// output buffer of the specified capacity for native diagnostics.
#[no_mangle]
pub unsafe extern "C" fn ries_print_infix(
    input: *const c_char,
    symbols: &Symbols,
    explicit_multiply: i32,
    out: *mut u8,
    capacity: usize,
    trace: Option<Trace>,
    limit: usize,
) -> u8 {
    let expr = CStr::from_ptr(input).to_bytes();
    let result = render(
        expr,
        symbols,
        2,
        explicit_multiply != 0,
        capacity,
        trace,
        limit,
    );
    if capacity > 0 {
        let n = result.text.len().min(capacity - 1);
        ptr::copy_nonoverlapping(result.text.as_ptr(), out, n);
        *out.add(n) = 0;
    }
    result.atan_flags
}

#[derive(Default)]
pub(super) struct Rendered {
    pub text: Vec<u8>,
    pub compact: Vec<u8>,
    pub atan_flags: u8,
}

// The symbol table holds NUL-terminated native names for the duration of rendering.
pub(super) unsafe fn render(
    input: &[u8],
    symbols: &Symbols,
    format: i32,
    explicit_multiply: bool,
    capacity: usize,
    trace: Option<Trace>,
    trace_limit: usize,
) -> Rendered {
    let mut result = Rendered::default();
    let mut infix = Infix {
        effects: &symbols.effects,
        explicit_multiply,
        atan_flags: 0,
    };
    match format {
        0 => result.text.extend_from_slice(input),
        1 | 2 => {
            let mut postfix = preprocess(input, &symbols.effects, trace, trace_limit);
            let text = infix.term(&mut postfix).map(|t| t.text).unwrap_or_default();

            if format == 1 {
                result.text.clone_from(&text);
            } else {
                for &op in &text {
                    result
                        .text
                        .extend_from_slice(CStr::from_ptr(symbols.infix[op as usize]).to_bytes());
                }
            }
            result.compact = text;
        }
        3 => {
            let mut words = Vec::new();
            for &op in input {
                let name = symbols.forth[op as usize];
                if name.is_null() {
                    words.push(op);
                } else {
                    words.extend_from_slice(CStr::from_ptr(name).to_bytes());
                }
                words.push(b' ');
            }
            words.truncate(capacity.saturating_sub(1));
            while words.last() == Some(&b' ') {
                words.pop();
            }
            result.text = words;
        }
        _ => {}
    }
    result.atan_flags = infix.atan_flags;
    result
}
