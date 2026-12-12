//! Verify the equation that will be displayed. Only accepted equations affect
//! duplicate history. A less costly representation of a tie consumes no match.
use crate::{
    display, format,
    interpreter::{Evaluation, Trace},
    messages,
    report::{self, Output},
    scalar::Real,
    solve, Decision, Limits, Verifier,
};
use libc::{printf, puts};
use std::{cell::Cell, ffi::CStr};

// The early-exit and allocation-limit paths can inspect a partial search
// while the matching loop still owns the verifier.
pub struct Outcome {
    pub reserved: Cell<usize>,
    pub comparisons: Cell<u64>,
    pub count: Cell<i64>,
    pub exact: Cell<bool>,
    pub verifications: Cell<u64>,
    pub needed: [Cell<bool>; 256],
    pub atan: Cell<u8>,
    pub units: Cell<f64>,
    pub radians: Cell<bool>,
}
impl Outcome {
    pub const fn empty() -> Self {
        Self {
            reserved: Cell::new(0),
            comparisons: Cell::new(0),
            count: Cell::new(0),
            exact: Cell::new(false),
            verifications: Cell::new(0),
            needed: [const { Cell::new(false) }; 256],
            atan: Cell::new(0),
            units: Cell::new(0.),
            radians: Cell::new(false),
        }
    }
}

pub struct Promotion<'a> {
    pub verifier: *mut Verifier,
    pub state: &'a Outcome,
    pub memory_limit: usize,
    pub monitor: Option<unsafe fn(usize, usize)>,
    pub symbols: &'a display::Symbols,
    pub debug: &'a [u8; 128],
    pub weights: [i16; 256],
    pub equals: &'a [u8],
    pub minimum: f64,
    pub maximum: f64,
    pub best: f64,
    pub max_matches: f64,
    pub restriction: i32,
    pub exact_exit: bool,
    pub zero_distance: bool,
    pub max_len: usize,
    pub digits: usize,
    pub width: usize,
    pub format: i32,
    pub multiply: bool,
    pub refine: bool,
    pub solve: bool,
    pub output: bool,
    pub relative: bool,
    pub wide: bool,
    pub favor_rhs: bool,
    pub emit: Output,
    pub finish: unsafe extern "C" fn(i32) -> !,
}

impl Promotion<'_> {
    /// The value index and equation history draw from a single budget.
    pub fn remaining(&self) -> usize {
        self.memory_limit - self.state.reserved.get()
    }
    /// # Safety
    /// The search and its monitor and exit callbacks must still be live.
    pub unsafe fn reserve(&self, bytes: usize) {
        if bytes > self.remaining() {
            self.full();
        }
        let total = self.state.reserved.get() + bytes;
        self.state.reserved.set(total);
        if let Some(monitor) = self.monitor {
            monitor(bytes, total)
        }
    }
    /// # Safety
    /// The search and its exit callback must still be live.
    pub unsafe fn full(&self) -> ! {
        let message = format!(
            "(Stopping now because the next search allocation would exceed the {}-byte limit, with {} bytes reserved.)\n",
            self.memory_limit, self.state.reserved.get()
        );
        (self.emit)(message.as_ptr(), message.len());
        (self.finish)(0)
    }

    pub(super) fn trace(&self, flag: u8) -> bool {
        self.debug[flag as usize] != 0
    }

    unsafe fn render(&self, input: &[u8], format: i32, side: usize) -> display::Rendered {
        let result = display::render(
            input,
            self.symbols,
            format,
            self.multiply,
            (side + 1) * self.max_len * 24,
            self.trace(b'p').then_some(self.emit),
            self.max_len,
        );
        self.state
            .atan
            .set(self.state.atan.get() | result.atan_flags);
        result
    }
    pub(super) unsafe fn show(&self, input: &[u8]) {
        let text = self.render(input, 2, 0).text;
        (self.emit)(text.as_ptr(), text.len());
    }

    unsafe fn solve<N: Real>(
        &self,
        eval: &mut Evaluation,
        left: &mut [u8],
        right: &mut [u8],
    ) -> bool {
        let effects: Vec<_> = left[..left.len() - 1]
            .iter()
            .map(|&s| self.symbols.effects[s as usize])
            .collect();
        let mut lengths = vec![0; effects.len()];
        let m = eval.machine;
        let negative = |lhs: &[u8], rhs: &[u8], announce: bool| {
            let [a, b] = [lhs, rhs].map(|side| {
                let expr = CStr::from_bytes_until_nul(side).unwrap();
                eval.evaluate::<N>(expr, None)
                    .map_or_else(|_| N::new(0., m), |(v, _)| N::load(v.value, m))
            });
            let negate = a * b < N::new(0., m);
            if negate && announce && self.trace(b'S') {
                puts(c"  then negating the right side so the signs agree".as_ptr());
            }
            negate
        };
        let trace = |lhs: &[u8], rhs: &[u8], left: usize, before: &CStr, after: &CStr| {
            printf(c"transforming: ".as_ptr());
            self.show(lhs);
            printf(c" = ".as_ptr());
            self.show(rhs);
            printf(c"\n  by %s".as_ptr(), before.as_ptr());
            if !after.is_empty() {
                self.show(&lhs[left..lhs.len() - 1]);
            }
            puts(after.as_ptr());
        };
        solve::solve(
            left,
            &effects,
            &mut lengths,
            right,
            negative,
            if self.trace(b'S') { Some(&trace) } else { None },
        ) == 1
    }

    unsafe fn explain<N: Real>(
        &self,
        eval: &mut Evaluation,
        original: [&CStr; 2],
        delta: f64,
        newton: bool,
        trace: Trace,
    ) {
        let show = self.trace(b's');
        if self.solve && (self.trace(b'S') || show) {
            puts(c"".as_ptr());
        }
        if show {
            puts(c"based on:".as_ptr());
        }
        if show || b"Nmr".iter().any(|&op| self.trace(op)) {
            let prev = eval.trace;
            if show {
                eval.trace = Some(trace);
            }
            for expr in original {
                let _ = eval.evaluate::<N>(expr, None);
            }
            eval.trace = prev;
        }
        if show {
            printf(c"then equating ".as_ptr());
            self.show(original[0].to_bytes());
            printf(c" to ".as_ptr());
            self.show(original[1].to_bytes());
            printf(c",\n  ".as_ptr());
            if newton {
                printf(c"and solving for x by the Newton-Raphson method, ".as_ptr());
            }
            let m = eval.machine;
            let digits = format::render(
                m,
                N::load(m.variable(), m) + N::new(delta, m),
                100,
                0,
                self.digits,
            );
            printf(
                c"I got\n  x = %.*s = T %c %.6g\n".as_ptr(),
                digits.len() as i32,
                digits.as_ptr(),
                i32::from(if delta < 0. { b'-' } else { b'+' }),
                delta.abs(),
            );
        }
    }
    fn duplicate(&self, stage: i32, lhs: *const u8, rhs: *const u8) {
        unsafe {
            if self.trace(b'o') {
                let reason = if stage == 4 {
                    c"duplicte delta value"
                } else {
                    c"already reported"
                };
                libc::printf(
                    c"reject%d [%s]=[%s], %s\n".as_ptr(),
                    stage,
                    lhs,
                    rhs,
                    reason.as_ptr(),
                );
            } else if matches!(stage, 2 | 3) && self.trace(b's') {
                libc::puts(c"result rejected by unique_eqn() test.".as_ptr());
            }
        }
    }
}

impl crate::matching::Matching<'_> {
    pub(super) unsafe fn report<N: Real>(
        &mut self,
        lhs: *const u8,
        rhs: *const u8,
        seed: f64,
        newton: bool,
    ) -> bool {
        #[cfg(all(feature = "profile-verifier", target_os = "linux"))]
        let _timer = crate::profile::start();
        let original = [lhs, rhs].map(|p| CStr::from_ptr(p.cast()));
        let p = &mut *self.reports;
        let eval = &mut self.eval;
        let state = p.state;
        state.verifications.set(state.verifications.get() + 1);
        let v = &mut *p.verifier;
        let mut solved;
        let equation = if p.solve {
            solved = original.map(|s| s.to_bytes_with_nul().to_vec());
            let [left, right] = &mut solved;
            right.resize(4 * (p.max_len + 1), 0);
            if !p.solve::<N>(eval, left, right) {
                return false;
            }
            solved
                .each_ref()
                .map(|s| CStr::from_bytes_until_nul(s).unwrap())
        } else {
            original
        };
        let [lc, rc] = equation.map(|expr| {
            expr.to_bytes()
                .iter()
                .fold(0i16, |cost, &op| cost.wrapping_add(p.weights[op as usize]))
        });
        let cost = i32::from(lc) + i32::from(rc);
        let limits = Limits {
            minimum: p.minimum,
            maximum: p.maximum,
            complexity: cost,
            refine: p.refine.into(),
        };
        let [Ok(l), Ok(r)] = equation.map(CStr::to_str) else {
            return false;
        };
        let Some((decision, delta)) = v.consider(l, r, seed, &limits) else {
            return false;
        };
        let original_key = original.map(CStr::to_bytes);
        let solved_key = equation.map(CStr::to_bytes);
        let keep_all = !p.refine;
        if keep_all {
            if delta == 0.0 && state.exact.get() {
                return false;
            }
            if v.history.seen_delta(delta) {
                p.duplicate(4, lhs, rhs);
                return false;
            }
            if v.history.contains(original_key[0], original_key[1]) {
                p.duplicate(1, lhs, rhs);
                return false;
            }
        }
        p.explain::<N>(eval, original, delta, newton, self.trace_eval);
        if keep_all && p.solve && v.history.contains(solved_key[0], solved_key[1]) {
            p.duplicate(2, lhs, rhs);
            return false;
        }

        // Historical Forth columns have distinct left and right limits.
        let mut rendered = [0, 1].map(|side| p.render(solved_key[side], p.format, side));
        let infix = matches!(p.format, 1 | 2);
        if keep_all
            && infix
            && v.history
                .contains(&rendered[0].compact, &rendered[1].compact)
        {
            for side in &mut rendered {
                side.compact.push(0);
            }
            p.duplicate(
                3,
                rendered[0].compact.as_ptr(),
                rendered[1].compact.as_ptr(),
            );
            return false;
        }
        if decision == Decision::Record && p.trace(b's') {
            libc::puts(c"therefore:".as_ptr());
        }
        if keep_all {
            let compact = rendered.each_ref().map(|s| s.compact.as_slice());
            let Some(growth) = v.history.remember(
                delta,
                original_key,
                solved_key,
                infix.then_some(compact),
                p.remaining(),
            ) else {
                p.full();
            };
            if growth != 0 {
                p.reserve(growth);
            }
        }

        let text = rendered.map(|side| side.text);
        if decision == Decision::Simpler && p.output && text != v.last {
            libc::printf(
                c"     Simpler match at the same distance: %.*s = %.*s (complexity %d)\n".as_ptr(),
                text[0].len() as i32,
                text[0].as_ptr(),
                text[1].len() as i32,
                text[1].as_ptr(),
                cost,
            );
        }
        v.last = text;
        for &op in solved_key.into_iter().flatten() {
            state.needed[op as usize].set(true);
        }
        let m = eval.machine;
        let value = |v| N::new(v, m);
        if m.default_scale == 0 && b"SCT".iter().any(|&op| state.needed[op as usize].get()) {
            let scale = N::load(m.constants[3], m);
            state
                .units
                .set((value(2.) * N::load(m.constants[2], m) / scale).double());
            state.radians.set(scale == value(1.));
        }
        if decision != Decision::Record {
            return false;
        }
        let target = N::load(m.variable(), m);
        if p.output {
            let len = if !p.relative && !p.wide { 30 } else { 40 };
            let root = format::render(m, target + value(delta), len, 0, p.digits);
            let ratio = if p.wide && delta != 0. {
                (target / value(delta)).abs().double()
            } else {
                0.
            };
            let text = v.last.each_ref().map(Vec::as_slice);
            report::print_match(p, text, root.as_bytes(), delta, ratio, cost);
        }
        if delta == 0. {
            state.exact.set(true);
        }
        state.count.set(state.count.get() + 1);
        if p.refine {
            p.best = delta.abs();
        }
        let close = p.refine
            && delta != 0.
            && value(p.best) * value(0.999) < value(p.minimum + self.margin);
        if messages::stop(p, delta == 0., close) {
            (p.finish)(0);
        }
        true
    }
}
