//! Join opposite sides of the ordered index. Only survivors of the first
//! Newton estimate need copies of the native postfix expressions.
use crate::index::{Expr, ExprIndex, NEAR};
use crate::interpreter::Evaluation;
use crate::messages::err_string;
use crate::roots;
use crate::scalar::Real;
use crate::stack::{Operand, Raw};
use crate::{Promotion, Stop, Verifier};
use libc::{printf, puts};
use std::ffi::CStr;

pub struct Matching<'a> {
    pub(super) eval: Evaluation<'a>,
    pub(super) reports: Promotion<'a>,
    pub(super) verifier: Verifier,
    pub(super) margin: f64,
    vanished: f64,
    simplify: i32,
}

impl<'a> Matching<'a> {
    pub fn new(
        eval: Evaluation<'a>,
        reports: Promotion<'a>,
        verifier: Verifier,
        margin: f64,
        vanished: f64,
        simplify: bool,
    ) -> Self {
        Self {
            eval,
            reports,
            verifier,
            margin,
            vanished,
            simplify: simplify.into(),
        }
    }
    // Every native record starts with the selected value followed by a double,
    // so at least 16 bytes are accessible even in the binary64 build. Raw can
    // hold the uninitialized padding of an extended value.
    #[inline]
    unsafe fn value<N: Real>(&self, expr: Expr) -> N {
        N::load(expr.cast::<Raw>().read_unaligned(), self.eval.machine)
    }

    #[inline]
    unsafe fn dx(expr: Expr, value_bytes: usize) -> f64 {
        expr.byte_add(value_bytes).cast::<f64>().read_unaligned()
    }

    unsafe fn seen(&self, left: *const u8, right: *const u8) -> bool {
        !self.reports.refine
            && self.verifier.history.contains(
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
    ) -> Result<(), Stop> {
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
            self.report::<N>(left, right, 0., false)?;
        }
        Ok(())
    }

    #[cold]
    unsafe fn refine<N: Real>(
        &mut self,
        lhs: *const u8,
        rhs: *const u8,
        estimate: f64,
        best: f64,
    ) -> Result<bool, Stop> {
        let m = self.eval.machine;
        let limit = N::new(best, m) + N::new(self.margin, m);
        if N::new(estimate, m) > limit {
            if self.reports.trace(b'o') {
                printf(
                    c"            first score %g not good enough\n".as_ptr(),
                    estimate,
                );
            }
            return Ok(false);
        }
        if self.seen(lhs, rhs) {
            if self.reports.trace(b'o') {
                puts(c"            already reported".as_ptr());
            }
            return Ok(false);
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
        let print = self.reports.trace(b'n').then_some(self.eval.nominal);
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
                return Ok(false);
            }
        };
        let root = N::load(result.value, m);
        let target = N::load(m.variable(), m);
        let delta = (root - target).double();
        if self.reports.trace(b'q') {
            printf(c"root: ".as_ptr());
            self.eval
                .machine
                .print_value(result.value, self.eval.nominal, false);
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
        Ok(N::new(delta.abs(), m) <= limit
            && self.report::<N>(l.as_ptr(), r.as_ptr(), delta, true)?)
    }

    pub(super) unsafe fn insert<N: Real>(
        &mut self,
        index: &mut ExprIndex,
        top: &Operand,
        expr: &[u8],
    ) -> Result<bool, Stop> {
        let m = self.eval.machine;
        let value = N::load(top.value, m);
        let hint = value.double();
        if hint.is_nan() {
            return Ok(false);
        }
        let width = index.value_bytes;
        let symbols = width + size_of::<f64>();
        if expr.last() != Some(&0) {
            return Err(Stop::Allocation);
        }
        let previous = index.reserved();
        let (status, result) = index.probe(
            hint,
            // A record always has room for Raw. In binary64 the slope
            // overwrites the unused upper half of the 16-byte value.
            |dst| {
                dst.cast::<Raw>().write_unaligned(top.value);
                dst.byte_add(width).cast::<f64>().write_unaligned(top.dx);
                std::ptr::copy_nonoverlapping(
                    expr.as_ptr(),
                    dst.byte_add(symbols).cast(),
                    expr.len(),
                );
            },
            symbols + expr.len(),
            self.reports.remaining(),
            |a| {
                // Numeric hints can round distinct extended values together.
                self.value::<N>(a)
                    .partial_cmp(&value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            },
        );
        #[cfg(feature = "bench-index")]
        if status >= 0 {
            index.timings.queries.push(top.value);
        }
        let growth = result.reserved - previous;
        if growth != 0 {
            self.reports.reserve(growth)?;
        }
        if status == -2 {
            return Err(Stop::Memory);
        }
        if status < 0 {
            return Err(Stop::Allocation);
        }
        let dx = top.dx;
        // Issue the independent slope loads together. Process the matches
        // in order because each can improve the incumbent.
        let slopes = result
            .near
            .map(|p| (!p.is_null()).then(|| Self::dx(p, width)));
        for (i, slope) in slopes.into_iter().enumerate() {
            let Some(other_dx) = slope else { continue };
            let other = result.near[i];
            if (dx == 0.) == (other_dx == 0.) {
                continue;
            }
            let comparisons = &self.reports.state.comparisons;
            comparisons.set(comparisons.get() + 1);
            // A constant's derivative is zero, so the slope of the difference
            // is exactly the derivative on the variable side.
            let neighbor = other.byte_add(symbols).cast::<u8>().cast_const();
            let (lhs, rhs, slope) = if dx == 0. {
                (neighbor, expr.as_ptr(), other_dx)
            } else {
                (expr.as_ptr(), neighbor, dx)
            };
            if status == 0 {
                self.exact::<N>(lhs, rhs, slope, dx == 0.)?;
                break;
            }
            let v = self.value::<N>(other);
            let score = if dx == 0. {
                v.correction(value, slope, m)
            } else {
                value.correction(v, slope, m)
            }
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
            if self.refine::<N>(lhs, rhs, score, best)? && self.reports.trace(b'q') {
                let side = if i < NEAR { c"left" } else { c"right" };
                printf(
                    c"Matched neighbor %d on the %s\n".as_ptr(),
                    (i % NEAR + 1) as i32,
                    side.as_ptr(),
                );
            }
        }
        Ok(status != 0)
    }
}
