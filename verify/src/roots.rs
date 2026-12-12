//! Cancel postfix operations added by canonicalization, then refine the root
//! in the search precision. Derivatives remain double in both modes.
use crate::{
    scalar::{Machine, Portable, Real},
    stack::{Operand, Raw},
};
use libc::{printf, puts};
use std::ffi::CStr;

type Eval = unsafe extern "C" fn(*const u8, &Raw, &mut Operand) -> i16;
type Print = unsafe extern "C" fn(&Raw, i32);
type Rewrite = (
    &'static [u8],
    &'static [u8],
    &'static [u8],
    &'static [u8],
    &'static CStr,
);

// Each full pass runs in this order. Every rewrite shortens the equation
// without growing either side, so we can reuse the input buffers.
#[rustfmt::skip]
const RULES: &[Rewrite] = &[
    (b"2/", b"2/", b"", b"", c"  remove shared trailing [2/]"),
    (b"2*", b"2*", b"", b"", c"  remove shared trailing [2*]"),
    (b"r", b"r", b"", b"", c"  remove shared trailing [r]"),
    (b"n", b"n", b"", b"", c"  remove shared trailing [n]"),
    (b"nr", b"n", b"r", b"", c"  replace [<a>nr]=[<b>n] with [<a>r]=[<b>]"),
    (b"n", b"nr", b"", b"r", c"  replace [<a>n]=[<b>nr] with [<a>]=[<b>r]"),
    (b"rr", b"", b"", b"", c"  replace [<a>rr]=[<b>] with [<a>]=[<b>]"),
    (b"", b"rr", b"", b"", c"  replace [<a>]=[<b>rr] with [<a>]=[<b>]"),
    (b"r2/", b"r", b"2*", b"", c"  replace [<a>r2/]=[<b>r] with [<a>2*]=[<b>]"),
    (b"r", b"r2/", b"", b"2*", c"  replace [<a>r]=[<b>r2/] with [<a>]=[<b>2*]"),
];

fn simplify(lhs: &mut [u8], rhs: &mut [u8], trace: bool) {
    let (mut l, mut r) = (lhs.len() - 1, rhs.len() - 1);
    loop {
        let old = (l, r);
        for &(a, b, x, y, msg) in RULES {
            if lhs[..l].ends_with(a) && rhs[..r].ends_with(b) {
                if trace {
                    unsafe {
                        puts(msg.as_ptr());
                    }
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

fn newton<N: Real>(
    m: &Machine,
    lhs: &CStr,
    rhs: &CStr,
    eval: Eval,
    print: Option<Print>,
) -> Result<Operand, i16> {
    let target = N::load(m.variable(), m);
    let evaluate = |expr: &CStr, x: N| {
        let value = x.pack();
        let mut out = Operand {
            value,
            dx: 0.,
            tag: 0,
        };
        let err = unsafe { eval(expr.as_ptr().cast(), &value, &mut out) };
        if err != 0 {
            Err(err)
        } else {
            Ok(out)
        }
    };
    let mut right = evaluate(rhs, target)?;
    let variable = rhs.to_bytes().contains(&b'x');
    if let Some(show) = print {
        unsafe {
            printf(c"newton RHS [%s] = ".as_ptr(), rhs.as_ptr());
            show(&right.value, 0);
            printf(
                c"  tag %x\n       iterating LHS [%s]".as_ptr(),
                i32::from(right.tag),
                lhs.as_ptr(),
            );
            puts(if variable { c" and RHS..." } else { c"..." }.as_ptr());
        }
    }
    let mut curr = target;
    let mut prev = curr - N::new(1., m);
    let mut dx = 0.;
    for i in 0..12 {
        let two_ago = prev;
        prev = curr;
        let step = |side: &CStr, expr: &CStr| {
            evaluate(expr, curr).inspect_err(|_| {
                if print.is_some() {
                    unsafe {
                        printf(
                            c"       step %d, error from %s eval.\n".as_ptr(),
                            i,
                            side.as_ptr(),
                        );
                    }
                }
            })
        };
        let left = step(c"LHS", lhs)?;
        if let Some(show) = print {
            if variable || left.dx != 0. {
                unsafe {
                    printf(c"       step %d l=".as_ptr(), i);
                    show(&left.value, 1);
                    printf(c"  dl=".as_ptr());
                    show(&N::new(left.dx, m).pack(), 0);
                    printf(c"  tag %x\n".as_ptr(), i32::from(left.tag));
                }
            }
        }
        if variable {
            right = step(c"RHS", rhs)?;
            if let Some(show) = print {
                unsafe {
                    printf(c"          RHS r=".as_ptr());
                    show(&right.value, 1);
                    printf(c"  dr=".as_ptr());
                    show(&N::new(right.dx, m).pack(), 0);
                    printf(c"  tag %x\n".as_ptr(), i32::from(right.tag));
                }
            }
        }
        dx = slope(left.dx, right.dx).inspect_err(|_| {
            if print.is_some() {
                let which = if variable { c"residual" } else { c"LHS" };
                unsafe {
                    printf(
                        c"       step %d, zero %s derivative.\n".as_ptr(),
                        i,
                        which.as_ptr(),
                    );
                }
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
                unsafe {
                    printf(
                        c"newton cycle-2 loop, i == %d,  margin == %g\n".as_ptr(),
                        i,
                        margin,
                    );
                }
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
        unsafe {
            if curr == prev {
                printf(c"       converged precisely on ".as_ptr());
                show(&curr.pack(), 0);
                puts(c"".as_ptr());
            } else if converged {
                printf(c"       converged on ".as_ptr());
                show(&curr.pack(), 0);
                printf(c" by margin of ".as_ptr());
                show(&delta.abs().pack(), 0);
                puts(c"".as_ptr());
            } else {
                printf(c"       did not converge (last delta = ".as_ptr());
                show(&delta.pack(), 0);
                puts(c").".as_ptr());
            }
        }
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

/// # Safety
/// The caller supplies distinct writable, NUL-terminated expressions and
/// callbacks for the same stack evaluator and precision as the search.
/// The result starts zeroed. On failure the caller gets the original target.
#[no_mangle]
pub unsafe extern "C" fn ries_refine(
    m: &Machine,
    lhs: *mut u8,
    rhs: *mut u8,
    result: &mut Operand,
    reduce: i32,
    trace: i32,
    eval: Option<Eval>,
    print: Option<Print>,
) -> i16 {
    if trace != 0 {
        printf(c"cv.simplify: [%s]=[%s]\n".as_ptr(), lhs, rhs);
    }
    if reduce != 0 {
        let buffer = |p: *mut u8| {
            let n = CStr::from_ptr(p.cast()).to_bytes_with_nul().len();
            std::slice::from_raw_parts_mut(p, n)
        };
        simplify(buffer(lhs), buffer(rhs), trace != 0);
    }
    result.value = m.variable();
    let Some(eval) = eval else {
        return 0;
    };
    let (lhs, rhs) = (CStr::from_ptr(lhs.cast()), CStr::from_ptr(rhs.cast()));
    let root = match m.format {
        1 => newton::<f64>(m, lhs, rhs, eval, print),
        #[cfg(all(
            target_arch = "x86_64",
            target_os = "linux",
            target_env = "gnu",
            target_pointer_width = "64"
        ))]
        2 => newton::<crate::extended::Extended>(m, lhs, rhs, eval, print),
        _ => newton::<Portable>(m, lhs, rhs, eval, print),
    };
    match root {
        Ok(out) => {
            *result = out;
            0
        }
        Err(err) => err,
    }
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
