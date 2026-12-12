//! Cancel postfix operations added by canonicalization, then refine the root
//! in the search precision. Derivatives remain double in both modes.
#![forbid(unsafe_code)]
use crate::{
    interpreter::Evaluation,
    report::{emit, short},
    scalar::Real,
    stack::{Operand, Raw},
};
use std::ffi::CStr;

impl crate::Machine {
    pub fn print_value(&self, value: Raw, nominal: i32, fixed: bool) {
        let text = crate::scalar::native_precision!(
            self,
            N,
            crate::format::render(self, N::load(value, self), 100, 0, nominal as usize)
        );
        let width = if fixed {
            nominal.max(0) as usize + 6
        } else {
            0
        };
        emit(format!("{text:width$}").as_bytes());
    }
}

type Rewrite = (
    &'static [u8],
    &'static [u8],
    &'static [u8],
    &'static [u8],
    &'static [u8],
);

// Each full pass runs in this order. Every rewrite shortens the equation
// without growing either side, so we can reuse the input buffers.
#[rustfmt::skip]
const RULES: &[Rewrite] = &[
    (b"2/", b"2/", b"", b"", b"  remove shared trailing [2/]"),
    (b"2*", b"2*", b"", b"", b"  remove shared trailing [2*]"),
    (b"r", b"r", b"", b"", b"  remove shared trailing [r]"),
    (b"n", b"n", b"", b"", b"  remove shared trailing [n]"),
    (b"nr", b"n", b"r", b"", b"  replace [<a>nr]=[<b>n] with [<a>r]=[<b>]"),
    (b"n", b"nr", b"", b"r", b"  replace [<a>n]=[<b>nr] with [<a>]=[<b>r]"),
    (b"rr", b"", b"", b"", b"  replace [<a>rr]=[<b>] with [<a>]=[<b>]"),
    (b"", b"rr", b"", b"", b"  replace [<a>]=[<b>rr] with [<a>]=[<b>]"),
    (b"r2/", b"r", b"2*", b"", b"  replace [<a>r2/]=[<b>r] with [<a>2*]=[<b>]"),
    (b"r", b"r2/", b"", b"2*", b"  replace [<a>r]=[<b>r2/] with [<a>]=[<b>2*]"),
];

fn simplify(lhs: &mut [u8], rhs: &mut [u8], trace: bool) {
    let (mut l, mut r) = (lhs.len() - 1, rhs.len() - 1);
    loop {
        let old = (l, r);
        for &(a, b, x, y, msg) in RULES {
            if lhs[..l].ends_with(a) && rhs[..r].ends_with(b) {
                if trace {
                    emit(msg);
                    emit(b"\n");
                }
                let (i, j) = (l - a.len(), r - b.len());
                (l, r) = (i + x.len(), j + y.len());
                lhs[i..l].copy_from_slice(x);
                rhs[j..r].copy_from_slice(y);
            }
        }
        if (l, r) == old {
            break;
        }
    }
    lhs[l] = 0;
    rhs[r] = 0;
}

fn slope(left: f64, right: f64) -> Result<f64, i16> {
    let dx = left - right;
    if dx == 0.0 {
        Err(-11)
    } else {
        Ok(dx)
    }
}

pub(crate) fn refine<N: Real>(
    eval: &mut Evaluation,
    lhs: &mut [u8],
    rhs: &mut [u8],
    reduce: bool,
    trace: bool,
    print: Option<i32>,
) -> Result<Operand, i16> {
    if !lhs.ends_with(&[0]) || !rhs.ends_with(&[0]) {
        return Err(-13);
    }
    if trace {
        emit(b"cv.simplify: [");
        emit(&lhs[..lhs.len() - 1]);
        emit(b"]=[");
        emit(&rhs[..rhs.len() - 1]);
        emit(b"]\n");
    }
    if reduce {
        simplify(lhs, rhs, trace);
    }
    let lhs = CStr::from_bytes_until_nul(lhs).map_err(|_| -13_i16)?;
    let rhs = CStr::from_bytes_until_nul(rhs).map_err(|_| -13_i16)?;
    let m = eval.machine;
    let print =
        print.map(|digits| move |v: &Raw, fixed: i32| m.print_value(*v, digits, fixed != 0));
    let target = N::load(m.variable(), m);
    let mut evaluate = |expr: &CStr, x: N| {
        eval.evaluate::<N>(expr, Some(&x.pack()))
            .map(|(out, _)| out)
    };
    let mut right = evaluate(rhs, target)?;
    let variable = rhs.to_bytes().contains(&b'x');
    if let Some(show) = print {
        emit(b"newton RHS [");
        emit(rhs.to_bytes());
        emit(b"] = ");
        show(&right.value, 0);
        emit(format!("  tag {:x}\n       iterating LHS [", right.tag).as_bytes());
        emit(lhs.to_bytes());
        emit(if variable {
            b"] and RHS...\n"
        } else {
            b"]...\n"
        });
    }
    let mut curr = target;
    let mut prev = curr - N::new(1., m);
    let mut dx = 0.;
    for i in 0..12 {
        let two_ago = prev;
        prev = curr;
        let mut step = |side: &str, expr: &CStr| {
            evaluate(expr, curr).inspect_err(|_| {
                if print.is_some() {
                    emit(format!("       step {i}, error from {side} eval.\n").as_bytes());
                }
            })
        };
        let left = step("LHS", lhs)?;
        if let Some(show) = print {
            if variable || left.dx != 0. {
                emit(format!("       step {i} l=").as_bytes());
                show(&left.value, 1);
                emit(b"  dl=");
                show(&N::new(left.dx, m).pack(), 0);
                emit(format!("  tag {:x}\n", left.tag).as_bytes());
            }
        }
        if variable {
            right = step("RHS", rhs)?;
            if let Some(show) = print {
                emit(b"          RHS r=");
                show(&right.value, 1);
                emit(b"  dr=");
                show(&N::new(right.dx, m).pack(), 0);
                emit(format!("  tag {:x}\n", right.tag).as_bytes());
            }
        }
        dx = slope(left.dx, right.dx).inspect_err(|_| {
            if print.is_some() {
                let which = if variable { "residual" } else { "LHS" };
                emit(format!("       step {i}, zero {which} derivative.\n").as_bytes());
            }
        })?;
        curr = curr + (N::load(right.value, m) - N::load(left.value, m)) / N::new(dx, m);
        if curr == prev {
            break;
        }
        if curr == two_ago {
            // Preserve the historical double-based tolerance in both modes.
            let margin = ((curr - prev).abs() * N::new(9007199254740992., m) / curr.abs()).double();
            if print.is_some() {
                emit(
                    format!(
                        "newton cycle-2 loop, i == {i},  margin == {}\n",
                        short(margin)
                    )
                    .as_bytes(),
                );
            }
            if margin <= 2. || (i >= 6 && margin <= 4.) {
                curr = prev;
                break;
            }
        }
    }
    let delta = curr - prev;
    let converged = curr == prev || delta.abs() < (target * N::new(1e-15, m)).abs();
    if let Some(show) = print {
        if curr == prev {
            emit(b"       converged precisely on ");
            show(&curr.pack(), 0);
        } else if converged {
            emit(b"       converged on ");
            show(&curr.pack(), 0);
            emit(b" by margin of ");
            show(&delta.abs().pack(), 0);
        } else {
            emit(b"       did not converge (last delta = ");
            show(&delta.pack(), 0);
            emit(b").");
        }
        emit(b"\n");
    }
    if !converged {
        return Err(-12);
    }
    Ok(Operand {
        value: curr.pack(),
        dx,
        tag: right.tag,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_postfix_pairs_in_both_directions() {
        for (a, b, x, y) in [
            ("x1+2/", "p2/", "x1+", "p"),
            ("xnr", "pn", "xr", "p"),
            ("xrr", "p", "x", "p"),
            ("xr2/", "pr", "x2*", "p"),
            ("x2/2*rn", "p2/2*rn", "x", "p"),
            ("xn2*", "p2*n", "xn2*", "p2*n"),
        ] {
            for (lhs, rhs, l, r) in [(a, b, x, y), (b, a, y, x)] {
                let mut lhs = format!("{lhs}\0").into_bytes();
                let mut rhs = format!("{rhs}\0").into_bytes();
                simplify(&mut lhs, &mut rhs, false);
                assert_eq!(
                    CStr::from_bytes_until_nul(&lhs).unwrap().to_bytes(),
                    l.as_bytes()
                );
                assert_eq!(
                    CStr::from_bytes_until_nul(&rhs).unwrap().to_bytes(),
                    r.as_bytes()
                );
            }
        }
    }
    #[test]
    fn guard_derivative_of_the_difference() {
        assert_eq!(slope(1., 1.), Err(-11));
        assert_eq!(slope(0., 0.), Err(-11));
        assert_eq!(slope(0., 2.), Ok(-2.));
    }
}
