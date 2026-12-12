//! Join opposite sides of the ordered index. Only survivors of the first
//! Newton estimate need copies of the native postfix expressions.
use crate::index::{Expr, ExprIndex, NEAR};
use crate::interpreter::Evaluation;
use crate::messages::err_string;
use crate::roots::{self, Print};
use crate::scalar::{native_precision, Real};
use crate::stack::Raw;
use crate::Promotion;
use libc::{c_long, printf, puts};
use std::ffi::CStr;

#[repr(C)]
pub struct Matching<'a> {
    pub(super) eval: Evaluation<'a>,
    pub(super) reports: &'a mut Promotion<'a>,
    comparisons: *mut u64,
    inserted: *mut c_long,
    derivative: usize,
    symbols: usize,
    pub(super) margin: f64,
    vanished: f64,
    simplify: i32,
    pub(super) reserve: extern "C" fn(usize),
    print: Print,
    pub(super) trace_eval: crate::interpreter::Trace,
    pub(super) full: extern "C" fn() -> !,
    pub(super) budget: usize,
}

impl Matching<'_> {
    // Every native record starts with the selected value followed by a double,
    // so at least 16 bytes are accessible even in the binary64 build. Raw can
    // hold the uninitialized padding of an extended value.
    #[inline]
    unsafe fn value<N: Real>(&self, expr: Expr) -> N {
        N::load(expr.cast::<Raw>().read_unaligned(), self.eval.machine)
    }

    #[inline]
    unsafe fn dx(&self, expr: Expr) -> f64 {
        expr.byte_add(self.derivative).cast::<f64>().read()
    }

    unsafe fn seen(&self, left: *const u8, right: *const u8) -> bool {
        !self.reports.refine
            && (*self.reports.verifier).history.contains(
                CStr::from_ptr(left.cast()).to_bytes(),
                CStr::from_ptr(right.cast()).to_bytes(),
            )
    }

    unsafe fn exact<N: Real>(
        &mut self,
        left: *const u8,
        right: *const u8,
        dx: f64,
        existing_left: bool,
    ) {
        if dx.abs() < self.vanished {
            if self.reports.trace(b'q') {
                let prefix = if existing_left { c"it->" } else { c"" };
                printf(
                    c"chk_ex_match %sdx = %g is too small\n".as_ptr(),
                    prefix.as_ptr(),
                    dx,
                );
            }
        } else if !self.seen(left, right) {
            self.report::<N>(left, right, 0., false);
        }
    }

    #[cold]
    unsafe fn refine<N: Real>(
        &mut self,
        lhs: *const u8,
        rhs: *const u8,
        estimate: f64,
        best: f64,
    ) -> bool {
        let m = self.eval.machine;
        let limit = N::new(best, m) + N::new(self.margin, m);
        if N::new(estimate, m) > limit {
            if self.reports.trace(b'o') {
                printf(
                    c"            first score %g not good enough\n".as_ptr(),
                    estimate,
                );
            }
            return false;
        }
        if self.seen(lhs, rhs) {
            if self.reports.trace(b'o') {
                puts(c"            already reported".as_ptr());
            }
            return false;
        }
        if self.reports.trace(b'q') {
            printf(
                c"            [%s] ~= [%s] (score %g), calling newton\n".as_ptr(),
                lhs,
                rhs,
                estimate,
            );
        }
        let [mut l, mut r] =
            [lhs, rhs].map(|p| CStr::from_ptr(p.cast()).to_bytes_with_nul().to_vec());
        let print = self.reports.trace(b'n').then_some(self.print);
        let trace = self.reports.trace(b'Q');
        let result = match roots::refine::<N>(
            &mut self.eval,
            &mut l,
            &mut r,
            self.simplify != 0,
            trace,
            print,
        ) {
            Ok(result) => result,
            Err(err) => {
                if self.reports.trace(b'q') {
                    printf(
                        c"            newton returned %d (%s)\n".as_ptr(),
                        i32::from(err),
                        err_string(err),
                    );
                }
                return false;
            }
        };
        let root = N::load(result.value, m);
        let target = N::load(m.variable(), m);
        let delta = (root - target).double();
        if self.reports.trace(b'q') {
            printf(c"root: ".as_ptr());
            (self.print)(&result.value, 0);
            puts(c"".as_ptr());
            let dx = result.dx;
            if dx.abs() < self.vanished {
                printf(c"            derivative = %g is too small\n".as_ptr(), dx);
            }
            printf(
                c"newton: target %g root %g delta %g\n".as_ptr(),
                target.double(),
                root.double(),
                delta,
            );
        }
        N::new(delta.abs(), m) <= limit && self.report::<N>(l.as_ptr(), r.as_ptr(), delta, true)
    }

    unsafe fn insert<N: Real>(
        &mut self,
        index: *mut ExprIndex,
        candidate: Expr,
        len: usize,
        available: usize,
    ) -> i32 {
        let m = self.eval.machine;
        let value: N = self.value(candidate);
        let hint = value.double();
        if hint.is_nan() {
            return 0;
        }
        let previous = (*index).reserved();
        let (status, result) = (*index).probe(hint, candidate, self.symbols + len, available);
        if result.reserved > previous {
            (self.reserve)(result.reserved - previous);
        }
        if status < 0 {
            return status;
        }
        self.budget = available - (result.reserved - previous);
        if status == 1 {
            *self.inserted += 1;
        }
        let dx = self.dx(candidate);
        for (i, other) in result.near.into_iter().enumerate() {
            if other.is_null() {
                continue;
            }
            let other_dx = self.dx(other);
            if (dx == 0.) == (other_dx == 0.) {
                continue;
            }
            *self.comparisons += 1;
            // A constant's derivative is zero, so the slope of the difference
            // is exactly the derivative on the variable side.
            let (left, right, slope) = if dx == 0. {
                (other, candidate, other_dx)
            } else {
                (candidate, other, dx)
            };
            let lhs = left.byte_add(self.symbols).cast::<u8>();
            let rhs = right.byte_add(self.symbols).cast::<u8>();
            if status == 0 {
                self.exact::<N>(lhs, rhs, slope, dx == 0.);
                break;
            }
            let score = self
                .value::<N>(left)
                .correction(self.value(right), slope, m)
                .abs();
            // A preceding neighbor may have tightened the verified incumbent.
            let best = self.reports.best;
            // Reject distant binary64 estimates cheaply. At the rounding
            // boundary refine() compares in the full native precision.
            if !self.reports.trace(b'o') && score > (best + self.margin).next_up() {
                continue;
            }
            if self.reports.trace(b'o') {
                printf(c"check_match [%s] ?= [%s]\n".as_ptr(), lhs, rhs);
                printf(
                    c"check_match score %g, best_match %g, g_mms %g\n".as_ptr(),
                    score,
                    best,
                    self.reports.minimum,
                );
            }
            if self.refine::<N>(lhs, rhs, score, best) && self.reports.trace(b'q') {
                let side = if i < NEAR { c"left" } else { c"right" };
                printf(
                    c"Matched neighbor %d on the %s\n".as_ptr(),
                    (i % NEAR + 1) as i32,
                    side.as_ptr(),
                );
            }
        }
        status
    }
}

/// # Safety
/// The candidate and retained records have the given field offsets and a
/// terminated expression. The verifier, index and counters are live for the
/// search. Reporting may update the incumbent and verifier between neighbors.
#[no_mangle]
pub unsafe extern "C" fn ries_match_insert(
    index: *mut ExprIndex,
    matching: &mut Matching<'_>,
    candidate: Expr,
    len: usize,
    available: usize,
) -> i32 {
    native_precision!(
        matching.eval.machine,
        N,
        matching.insert::<N>(index, candidate, len, available)
    )
}
