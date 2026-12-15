//! Join opposite sides of the ordered index. Only survivors of the first
//! Newton estimate need copies of the native postfix expressions.
#![forbid(unsafe_code)]
use crate::index::{ExprIndex, NEAR};
use crate::interpreter::Evaluation;
use crate::messages::error;
use crate::report::{emit, short};
use crate::roots;
use crate::scalar::Real;
use crate::stack::Operand;
use crate::{Promotion, Stop, Verifier};
use std::ffi::CStr;

pub struct Matching<'a> {
    pub(super) eval: Evaluation<'a>,
    pub(super) reports: Promotion<'a>,
    pub(super) verifier: Verifier,
    pub(super) margin: f64,
    vanished: f64,
    simplify: bool,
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
            simplify,
        }
    }

    fn seen(&self, left: &CStr, right: &CStr) -> bool {
        !self.reports.refine
            && self
                .verifier
                .history
                .contains(left.to_bytes(), right.to_bytes())
    }

    fn exact<N: Real>(
        &mut self,
        left: &CStr,
        right: &CStr,
        dx: f64,
        existing_left: bool,
    ) -> Result<(), Stop> {
        if dx.abs() < self.vanished {
            if self.reports.trace(b'q') {
                let prefix = if existing_left { "it->" } else { "" };
                emit(format!("chk_ex_match {prefix}dx = {} is too small\n", short(dx)).as_bytes());
            }
        } else if !self.seen(left, right) {
            self.report::<N>(left, right, 0., false)?;
        }
        Ok(())
    }

    #[cold]
    fn refine<N: Real>(
        &mut self,
        lhs: &CStr,
        rhs: &CStr,
        estimate: f64,
        best: f64,
    ) -> Result<bool, Stop> {
        let m = self.eval.machine;
        let limit = N::new(best, m) + N::new(self.margin, m);
        if N::new(estimate, m) > limit {
            if self.reports.trace(b'o') {
                emit(
                    format!(
                        "            first score {} not good enough\n",
                        short(estimate)
                    )
                    .as_bytes(),
                );
            }
            return Ok(false);
        }
        if self.seen(lhs, rhs) {
            if self.reports.trace(b'o') {
                emit(b"            already reported\n");
            }
            return Ok(false);
        }
        if self.reports.trace(b'q') {
            emit(
                format!(
                    "            [{}] ~= [{}] (score {}), calling newton\n",
                    lhs.to_string_lossy(),
                    rhs.to_string_lossy(),
                    short(estimate)
                )
                .as_bytes(),
            );
        }
        let [mut l, mut r] = [lhs, rhs].map(|p| p.to_bytes_with_nul().to_vec());
        let print = self.reports.trace(b'n').then_some(self.eval.nominal);
        let trace = self.reports.trace(b'Q');
        let result =
            match roots::refine::<N>(&mut self.eval, &mut l, &mut r, self.simplify, trace, print) {
                Ok(result) => result,
                Err(err) => {
                    if self.reports.trace(b'q') {
                        emit(
                            format!(
                                "            newton returned {err} ({})\n",
                                error(err).to_string_lossy()
                            )
                            .as_bytes(),
                        );
                    }
                    return Ok(false);
                }
            };
        let root = N::load(result.value, m);
        let target = N::load(m.variable(), m);
        let delta = (root - target).double();
        if self.reports.trace(b'q') {
            emit(b"root: ");
            m.print_value(result.value, self.eval.nominal, false);
            emit(b"\n");
            if result.dx.abs() < self.vanished {
                emit(
                    format!(
                        "            derivative = {} is too small\n",
                        short(result.dx)
                    )
                    .as_bytes(),
                );
            }
            emit(
                format!(
                    "newton: target {} root {} delta {}\n",
                    short(target.double()),
                    short(root.double()),
                    short(delta)
                )
                .as_bytes(),
            );
        }
        if N::new(delta.abs(), m) <= limit {
            let [lhs, rhs] = [&l, &r].map(|s| CStr::from_bytes_until_nul(s).unwrap());
            self.report::<N>(lhs, rhs, delta, true)
        } else {
            Ok(false)
        }
    }

    pub(super) fn insert<N: Real>(
        &mut self,
        index: &mut ExprIndex,
        route: crate::index::Route,
        top: &Operand,
        expr: &[u8],
    ) -> Result<bool, Stop> {
        let m = self.eval.machine;
        let value = N::load(top.value, m);
        let hint = value.double();
        if hint.is_nan() {
            return Ok(false);
        }
        let (status, growth, near) =
            index.store((hint, route), top, expr, self.reports.remaining(), |raw| {
                // Numeric hints can round distinct extended values together.
                N::load(raw, m)
                    .partial_cmp(&value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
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
        if status == 0 {
            // Duplicates have just one neighbor and never require a Newton estimate.
            let other = near[0].expect("an equal key is present");
            let other_dx = other.slope();
            if (dx == 0.) != (other_dx == 0.) {
                let comparisons = &self.reports.state.comparisons;
                comparisons.set(comparisons.get() + 1);
                let current = CStr::from_bytes_until_nul(expr).unwrap();
                if dx == 0. {
                    self.exact::<N>(other.symbols(), current, other_dx, true)?;
                } else {
                    self.exact::<N>(current, other.symbols(), dx, false)?;
                }
            }
            return Ok(false);
        }
        // Issue the independent slope loads together. Process the matches
        // in order because each can improve the incumbent.
        let slopes = near.map(|p| p.map(|r| r.slope()));
        for (i, (record, slope)) in near.iter().zip(slopes).enumerate() {
            let (Some(other), Some(other_dx)) = (record, slope) else {
                continue;
            };
            if (dx == 0.) == (other_dx == 0.) {
                continue;
            }
            let comparisons = &self.reports.state.comparisons;
            comparisons.set(comparisons.get() + 1);
            // A constant's derivative is zero, so the slope of the difference
            // is exactly the derivative on the variable side.
            let slope = if dx == 0. { other_dx } else { dx };
            // Read symbol bytes only for matches that survive the slope filter.
            let equation = || {
                let current = CStr::from_bytes_until_nul(expr).unwrap();
                let neighbor = other.symbols();
                if dx == 0. {
                    (neighbor, current)
                } else {
                    (current, neighbor)
                }
            };
            let v = N::load(other.value(), m);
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
            let (lhs, rhs) = equation();
            if self.reports.trace(b'o') {
                emit(
                    format!(
                        "check_match [{}] ?= [{}]\ncheck_match score {}, best_match {}, g_mms {}\n",
                        lhs.to_string_lossy(),
                        rhs.to_string_lossy(),
                        short(score),
                        short(best),
                        short(self.reports.minimum)
                    )
                    .as_bytes(),
                );
            }
            if self.refine::<N>(lhs, rhs, score, best)? && self.reports.trace(b'q') {
                let side = if i < NEAR { "left" } else { "right" };
                emit(format!("Matched neighbor {} on the {side}\n", i % NEAR + 1).as_bytes());
            }
        }
        Ok(true)
    }
}
