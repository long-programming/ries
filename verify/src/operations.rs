//! Postfix operations, first derivatives and numeric class propagation.
#![forbid(unsafe_code)]
use crate::scalar::{Machine, Real};
use crate::stack::{Operand, Raw, Stack};

const NONE: i16 = 0;
const TRAN: i16 = 1;
const TCEL: i16 = 2;
const ALG: i16 = 3;
const CONS: i16 = 4;
const RAT: i16 = 5;
const INT: i16 = 6;
const DIV_ZERO: i16 = -1;
const ROOT_NEG: i16 = -2;
const LOG_NEG: i16 = -3;
const OVERFLOW: i16 = -4;
const TRIG_RANGE: i16 = -5;
const TRIG_FLAT: i16 = -6;
const LOSS: i16 = -7;
const POW_NEG: i16 = -8;
const BAD_BASE: i16 = -9;
const UNKNOWN: i16 = -10;
const EXP_TYPE: i16 = -20;
const TRIG_TYPE: i16 = -21;
const BAD_DX: i16 = -22;
const ZERO_DX: i16 = -23;
const W_DOMAIN: i16 = -24;

// Preserve the original evaluation order and round every intermediate
// in the selected native precision.
pub(crate) fn init_constants<N: Real>(
    m: &mut Machine,
    target: Option<&Raw>,
    class: i16,
    loss: f64,
) -> i16 {
    let num = |v| N::new(v, m);
    let one = num(1.0);
    let two = num(2.0);
    let phi = (num(5.0).sqrt(m) + one) / two;
    // Taylor's expansion of e and Newton's series for pi/2, in reverse.
    // The original truncation errors exceed one ulp at binary128 precision.
    let (e_terms, pi_terms) = if m.mantissa_bits() > 64 {
        (40, 130)
    } else {
        (31, 103)
    };
    let mut e = one / num(f64::from(e_terms));
    for i in (1..e_terms).rev() {
        e = one + e / num(f64::from(i));
    }
    let mut pi = num(1.57);
    for i in (1..pi_terms).rev() {
        let i = num(f64::from(i));
        pi = one + (i / (one + two * i)) * pi;
    }
    pi = two * pi;
    let scale = N::load(m.constants[3], m);
    let cycles = N::load(m.constants[4], m);
    let default = scale <= num(0.);
    let restriction = class.min(RAT);
    let tag = match target {
        None => NONE,
        Some(value) => {
            let v = N::load(*value, m);
            if v.integral(m) {
                INT
            } else if (v * num(4.0)).integral(m) {
                RAT
            } else {
                restriction
            }
        }
    };
    m.tags = [CONS, TCEL, TCEL].map(|t| t.max(restriction));
    m.constants[..5]
        .copy_from_slice(&[phi, e, pi, if default { pi } else { scale }, pi * cycles].map(N::pack));
    m.default_scale |= u8::from(default);
    for digit in 1..=9 {
        m.constants[6 + digit] = N::new(digit as f64, m).pack();
    }
    for (i, value) in [loss, 1.0 / loss, 690.0].into_iter().enumerate() {
        m.constants[16 + i] = N::new(value, m).pack();
    }
    tag
}

#[derive(Copy, Clone)]
struct Term<N> {
    v: N,
    d: f64,
    tag: i16,
}
impl<N: Real> Term<N> {
    fn unpack(x: Operand, m: &Machine) -> Self {
        Self {
            v: N::load(x.value, m),
            d: x.dx,
            tag: x.tag,
        }
    }
    fn pack(self) -> Operand {
        Operand {
            value: self.v.pack(),
            dx: self.d,
            tag: self.tag,
        }
    }
    fn restricted(self, min: i16) -> bool {
        min != 0 && (self.d != 0.0 || self.tag < min)
    }
}
fn finite(d: f64) -> Result<f64, i16> {
    if d.is_finite() {
        Ok(d)
    } else {
        Err(BAD_DX)
    }
}
fn nonzero(d: f64, variable: bool) -> Result<f64, i16> {
    if variable && d == 0.0 {
        Err(ZERO_DX)
    } else {
        Ok(d)
    }
}

#[cold]
fn trace<N: Real>(
    op: u8,
    dx: bool,
    binary: bool,
    inputs: Option<(Term<N>, Term<N>)>,
    out: Term<N>,
) {
    use crate::report::{diag, number, short};
    let code = char::from(op);
    let wide = |x| number(x, 10);
    if let Some((a, b)) = inputs {
        if dx && binary {
            diag(format!(
                "exec {:>8} ({:>8}){:x} '{code}' {:>8} ({:>8}){:x} -> {:>10} d/dx={:>10}\n",
                number(a.v.double(), 5),
                number(a.d, 5),
                a.tag,
                number(b.v.double(), 5),
                number(b.d, 5),
                b.tag,
                short(out.v.double()),
                short(out.d)
            ));
            return;
        }
        diag(format!("exec {:>14}", wide(a.v.double())));
        if dx {
            diag(format!(" ({:>14})", wide(a.d)));
        }
        diag(format!("{:x} '{code}'", a.tag));
        if binary {
            diag(format!(" {:>14}{:x}", wide(b.v.double()), b.tag));
        }
    } else {
        diag(format!(" '{code}'"));
    }
    diag(format!(" -> {:>14}", wide(out.v.double())));
    if dx {
        diag(format!(" d/dx={:>14}", wide(out.d)));
    }
    diag(format!(" tag {:x}\n", out.tag));
}

fn operator<N: Real>(m: &Machine, s: &mut Stack, op: u8, dx: bool) -> Result<(), i16> {
    let num = |v| N::new(v, m);
    let cfg = |i| N::load(m.constants[i], m);
    let zero = num(0.0);
    let blank = Term {
        v: zero,
        d: 0.0,
        tag: NONE,
    };
    let binary = matches!(op, b'+' | b'-' | b'*' | b'/' | b'^' | b'v' | b'L' | b'A');
    let (mut left, mut right) = (blank, blank);
    let result = if op == b' ' {
        blank
    } else {
        if binary {
            right = Term::unpack(s.pop()?, m);
            let b = right.v;
            if matches!(op, b'^' | b'v' | b'L') && right.restricted(m.exp_restrict) {
                return Err(EXP_TYPE);
            }
            match op {
                b'/' if b == zero => return Err(DIV_ZERO),
                b'v' if b == zero => return Err(OVERFLOW),
                b'v' if b.abs() > cfg(17) => return Err(LOSS),
                b'L' if b <= zero || b == num(1.0) => return Err(BAD_BASE),
                b'L' if (num(1.0) - b).abs() < cfg(16) => return Err(LOSS),
                _ => {}
            }
        } else if !matches!(
            op,
            b'I' | b'n' | b'r' | b's' | b'q' | b'l' | b'E' | b'S' | b'C' | b'T' | b'W'
        ) {
            // Consult optional literals only after ruling out all built-ins.
            let &(_, value) = m.extras.iter().find(|(c, _)| c.code == op).ok_or(UNKNOWN)?;
            let literal = Operand {
                value,
                dx: 0.,
                tag: NONE,
            };
            s.push(literal)?;
            if m.trace != 0 {
                trace::<N>(op, dx, false, None, Term::unpack(literal, m));
            }
            return Ok(());
        }
        left = Term::unpack(s.pop()?, m);
        let (mut a, da, ta) = (left.v, left.d, left.tag);
        let (mut b, mut db, tb) = (right.v, right.d, right.tag);
        let mut d = 0.0;
        let mut tag = ta;
        let v = match op {
            b'I' => {
                d = da;
                a
            }
            b'n' => {
                if dx {
                    d = -da;
                }
                -a
            }
            b'r' => {
                if a == zero {
                    return Err(DIV_ZERO);
                }
                if dx {
                    let square = a * a;
                    let slope = if square.double().is_normal() {
                        num(-da) / square
                    } else {
                        num(-da) / a / a
                    };
                    d = nonzero(slope.double(), da != 0.)?;
                }
                tag = ta.min(RAT);
                num(1.0) / a
            }
            b's' => {
                if dx {
                    d = (num(2.0) * a * num(da)).double();
                }
                a * a
            }
            b'q' => {
                if a < zero {
                    return Err(ROOT_NEG);
                }
                let v = a.sqrt(m);
                if dx {
                    d = (num(da) / (num(2.0) * v)).double();
                }
                if ta != INT || v >= num(1e6) || !v.integral(m) {
                    tag = ta.min(CONS);
                }
                v
            }
            b'l' | b'E' => {
                if left.restricted(m.exp_restrict) {
                    return Err(EXP_TYPE);
                }
                tag = ta.min(TCEL);
                if op == b'l' {
                    if a <= zero {
                        return Err(LOG_NEG);
                    }
                    if (a - num(1.)).abs() <= cfg(16) {
                        return Err(LOSS);
                    }
                    if dx {
                        d = (num(da) / a).double();
                    }
                    a.math(b'l', a, m)
                } else {
                    if a > cfg(18) {
                        return Err(OVERFLOW);
                    }
                    if a.abs() < cfg(16) {
                        return Err(LOSS);
                    }
                    let v = a.math(b'E', a, m);
                    if v == zero {
                        return Err(LOSS);
                    }
                    if dx {
                        d = nonzero((v * num(da)).double(), da != 0.)?;
                    }
                    v
                }
            }
            b'S' | b'C' | b'T' => {
                if left.restricted(m.trig_restrict) {
                    return Err(TRIG_TYPE);
                }
                let scale = cfg(3);
                a = a * scale;
                left.v = a;
                if a.abs() > cfg(4) {
                    return Err(TRIG_RANGE);
                }
                let (v, other) = match op {
                    b'S' => a.sin_cos(m, &mut s.cache),
                    b'C' => {
                        let (sin, cos) = a.sin_cos(m, &mut s.cache);
                        (cos, sin)
                    }
                    _ => (a.math(op, a, m), zero),
                };
                let loss = cfg(16);
                if op == b'T' {
                    if v.abs() > cfg(17) || (a != zero && (v / a).abs() < loss) {
                        return Err(LOSS);
                    }
                    if dx {
                        d = (scale * (num(1.) + v * v) * num(da)).double();
                    }
                } else if op == b'S' {
                    if v.abs() > cfg(5) {
                        return Err(TRIG_FLAT);
                    }
                    let cos = other;
                    if cos.abs() < loss || v.abs() < a.abs() * loss {
                        return Err(LOSS);
                    }
                    if dx {
                        d = (cos * scale * num(da)).double();
                        if num(d).abs() < num(da).abs() * loss {
                            return Err(LOSS);
                        }
                    }
                } else {
                    if v.abs() < a.abs() * loss {
                        return Err(LOSS);
                    }
                    let sin = other;
                    if sin.abs() < loss {
                        return Err(LOSS);
                    }
                    if v.abs() > cfg(5) {
                        return Err(TRIG_FLAT);
                    }
                    if dx {
                        d = (zero - sin * scale * num(da)).double();
                    }
                }
                tag = if m.default_scale != 0 && ta >= RAT {
                    ALG
                } else {
                    NONE
                };
                v
            }
            b'W' => {
                if a < cfg(6) {
                    return Err(W_DOMAIN);
                }
                let v = a.lambert().ok_or(W_DOMAIN)?;
                if dx {
                    if v <= num(-1.) {
                        return Err(BAD_DX);
                    }
                    // W'(a) = exp(-W(a))/(1+W(a)), including W'(0)=1.
                    d = nonzero(
                        (num(da) * (-v).math(b'E', v, m) / (num(1.) + v)).double(),
                        da != 0.,
                    )?;
                }
                tag = ta.min(TRAN);
                v
            }
            b'+' | b'-' => {
                if op == b'-' {
                    b = -b;
                    db = -db;
                    right.v = b;
                    right.d = db;
                }
                let v = a + b;
                let low_a = a.abs() * cfg(16);
                let low_b = b.abs() * cfg(16);
                if (a.abs() < low_b || b.abs() < low_a || v.abs() < low_a || v.abs() < low_b)
                    && (v - b != a || v - a != b)
                {
                    return Err(LOSS);
                }
                if dx {
                    d = da + db;
                }
                tag = ta.min(tb);
                v
            }
            b'*' => {
                if dx {
                    d = (b * num(da) + a * num(db)).double();
                }
                tag = ta.min(tb);
                a * b
            }
            b'/' => {
                let v = a / b;
                if dx {
                    // Keep the usual rounding unless squaring the denominator
                    // loses range. In that case use (a' - (a/b)b') / b.
                    let square = b * b;
                    let (numerator, denominator) = if square.double().is_normal() {
                        (b * num(da) - a * num(db), square)
                    } else {
                        (num(da) - v * num(db), b)
                    };
                    d = nonzero((numerator / denominator).double(), numerator != zero)?;
                }
                tag = if ta.min(tb) >= RAT {
                    if v.integral(m) {
                        INT
                    } else {
                        RAT
                    }
                } else {
                    ta.min(tb)
                };
                v
            }
            b'^' => {
                if a <= zero {
                    return Err(POW_NEG);
                }
                if b.abs() < cfg(16) {
                    return Err(LOSS);
                }
                let v = a.power(b, m, &mut s.cache);
                if dx {
                    let mut slope = b * num(da) / a;
                    if db != 0. {
                        slope = slope + a.math(b'l', a, m) * num(db);
                    }
                    d = nonzero((v * slope).double(), da != 0. || db != 0.)?;
                }
                let magnitude = b.abs();
                tag = match tb {
                    INT if b >= zero => ta,
                    INT => ta.min(RAT),
                    RAT if magnitude == num(0.5)
                        || magnitude == num(0.25)
                        || magnitude == num(0.125) =>
                    {
                        ta.min(CONS)
                    }
                    RAT => ta.min(ALG),
                    CONS | ALG => ta.min(TCEL),
                    _ => ta.min(tb),
                };
                v
            }
            b'v' => {
                let negative = a < zero;
                if negative {
                    // A varying degree has no real neighborhood on this branch.
                    if b != num(3.) || db != 0. {
                        return Err(ROOT_NEG);
                    }
                    a = -a;
                    left.v = a;
                }
                let v = a.power(num(1.) / b, m, &mut s.cache);
                if dx {
                    let mut slope = num(da) / (a * b);
                    if db != 0. {
                        slope = slope - a.math(b'l', a, m) * num(db) / (b * b);
                    }
                    d = nonzero((v * slope).double(), da != 0. || db != 0.)?;
                }
                let abs = b.abs();
                tag = if tb >= RAT {
                    if abs == num(2.) || abs == num(4.) || abs == num(8.) {
                        ta.min(CONS)
                    } else {
                        ta.min(ALG)
                    }
                } else if tb == CONS || tb == ALG {
                    ta.min(TCEL)
                } else {
                    ta.min(tb)
                };
                if negative {
                    -v
                } else {
                    v
                }
            }
            b'L' => {
                if left.restricted(m.exp_restrict) {
                    return Err(EXP_TYPE);
                }
                if a <= zero {
                    return Err(LOG_NEG);
                }
                if (a - num(1.)).abs() <= cfg(16) {
                    return Err(LOSS);
                }
                let lb = b.math(b'l', b, m);
                let v = a.math(b'l', a, m) / lb;
                if dx {
                    d = nonzero(
                        (num(da) / (a * lb) - v * num(db) / (b * lb)).double(),
                        da != 0. || db != 0.,
                    )?;
                }
                tag = ta.min(tb).min(TCEL);
                v
            }
            b'A' => {
                tag = NONE;
                left.tag = NONE;
                right.tag = NONE;
                let v = a.math(b'A', b, m);
                if dx {
                    d = a.slope(b, da, db, m)?;
                }
                v
            }
            _ => return Err(UNKNOWN),
        };
        Term {
            v,
            d: finite(d)?,
            tag,
        }
    };
    if op != b' ' {
        s.push(result.pack())?;
    }
    if m.trace != 0 {
        trace(op, dx, binary, Some((left, right)), result);
    }
    Ok(())
}

/// A Newton iteration supplies its local x. Other callers use the search target.
#[inline]
pub(crate) fn step<N: Real>(
    m: &Machine,
    s: &mut Stack,
    op: u8,
    dx: bool,
    x: Option<&Raw>,
) -> Result<(), i16> {
    let literal = match op {
        b'1'..=b'9' => Some((m.constants[7 + usize::from(op - b'1')], 0., INT)),
        b'x' => Some((x.copied().unwrap_or_else(|| m.variable()), 1., m.x_tag)),
        b'f' | b'e' | b'p' => {
            let i = if op == b'f' {
                0
            } else if op == b'e' {
                1
            } else {
                2
            };
            Some((m.constants[i], 0., m.tags[i]))
        }
        _ => None,
    };
    if let Some((value, dx_value, tag)) = literal {
        let mut result = Operand {
            value,
            dx: dx_value,
            tag,
        };
        s.push(result)?;
        if m.trace != 0 {
            result.tag = NONE;
            trace::<N>(op, dx, false, None, Term::unpack(result, m));
        }
        return Ok(());
    }
    operator::<N>(m, s, op, dx)
}
