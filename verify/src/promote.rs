//! Verify the equation that will be displayed. Only accepted equations affect
//! duplicate history. A less costly representation of a tie consumes no match.
#![forbid(unsafe_code)]
use crate::{
    display, format,
    interpreter::Evaluation,
    messages,
    report::{self, Output},
    scalar::Real,
    solve, Decision, Limits,
};

use std::{cell::Cell, ffi::CStr};

/// End a search without counting the incomplete pass in its summary.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Match(crate::StopReason),
    Memory,
    Slow,
    WorkerUnavailable,
    Allocation,
}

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
    pub state: &'a Outcome,
    pub collect: Option<&'a mut Vec<crate::Match>>,
    pub memory_limit: usize,
    pub monitor: Option<&'a mut dyn FnMut(usize, usize) -> bool>,
    pub symbols: &'a display::Symbols<'a>,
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
}

impl Promotion<'_> {
    pub(super) fn uses_catalog(&self) -> bool {
        crate::CATALOG
            .iter()
            .map(|c| c.code)
            .chain(crate::SLOTS.iter().copied())
            .any(|code| self.symbols.effects[code as usize] == b'a')
    }

    /// The value index and equation history draw from a single budget.
    pub fn remaining(&self) -> usize {
        self.memory_limit - self.state.reserved.get()
    }
    pub fn reserve(&mut self, bytes: usize) -> Result<(), Stop> {
        if bytes > self.remaining() {
            return Err(Stop::Memory);
        }
        let total = self.state.reserved.get() + bytes;
        self.state.reserved.set(total);
        if self
            .monitor
            .as_mut()
            .is_some_and(|monitor| monitor(bytes, total))
        {
            return Err(Stop::Slow);
        }
        Ok(())
    }

    pub(super) fn trace(&self, flag: u8) -> bool {
        self.debug[flag as usize] != 0
    }

    fn render(&self, input: &[u8], format: i32, side: usize) -> display::Rendered {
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
    pub(super) fn show(&self, input: &[u8]) {
        let text = self.render(input, 2, 0).text;
        (self.emit)(&text);
    }

    fn solve<N: Real>(&self, eval: &mut Evaluation, left: &mut [u8], right: &mut [u8]) -> bool {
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
                (self.emit)(b"  then negating the right side so the signs agree\n");
            }
            negate
        };
        let trace = |lhs: &[u8], rhs: &[u8], left: usize, before: &CStr, after: &CStr| {
            (self.emit)(b"transforming: ");
            self.show(lhs);
            (self.emit)(b" = ");
            self.show(rhs);
            (self.emit)(b"\n  by ");
            (self.emit)(before.to_bytes());
            if !after.is_empty() {
                self.show(&lhs[left..lhs.len() - 1]);
            }
            (self.emit)(after.to_bytes());
            (self.emit)(b"\n");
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

    fn explain<N: Real>(
        &self,
        eval: &mut Evaluation,
        original: [&CStr; 2],
        delta: f64,
        newton: bool,
    ) {
        let show = self.trace(b's');
        if self.solve && (self.trace(b'S') || show) {
            (self.emit)(b"\n");
        }
        if show {
            (self.emit)(b"based on:\n");
        }
        if show || b"Nmr".iter().any(|&op| self.trace(op)) {
            let prev = eval.trace;
            if show {
                eval.trace = true;
            }
            for expr in original {
                let _ = eval.evaluate::<N>(expr, None);
            }
            eval.trace = prev;
        }
        if show {
            (self.emit)(b"then equating ");
            self.show(original[0].to_bytes());
            (self.emit)(b" to ");
            self.show(original[1].to_bytes());
            (self.emit)(b",\n  ");
            if newton {
                (self.emit)(b"and solving for x by the Newton-Raphson method, ");
            }
            let m = eval.machine;
            let digits = format::render(
                m,
                N::load(m.variable(), m) + N::new(delta, m),
                100,
                0,
                self.digits,
            );
            let sign = if delta < 0. { '-' } else { '+' };
            (self.emit)(
                format!(
                    "I got\n  x = {digits} = T {sign} {}\n",
                    report::short(delta.abs())
                )
                .as_bytes(),
            );
        }
    }
    fn duplicate(&self, stage: i32, lhs: &[u8], rhs: &[u8]) {
        if self.trace(b'o') {
            let reason = if stage == 4 {
                "duplicte delta value"
            } else {
                "already reported"
            };
            (self.emit)(format!("reject{stage} [").as_bytes());
            (self.emit)(lhs);
            (self.emit)(b"]=[");
            (self.emit)(rhs);
            (self.emit)(format!("], {reason}\n").as_bytes());
        } else if matches!(stage, 2 | 3) && self.trace(b's') {
            (self.emit)(b"result rejected by unique_eqn() test.\n");
        }
    }
}

impl crate::matching::Matching<'_> {
    pub(super) fn report<N: Real>(
        &mut self,
        lhs: &CStr,
        rhs: &CStr,
        seed: f64,
        newton: bool,
    ) -> Result<bool, Stop> {
        #[cfg(all(feature = "profile-verifier", target_os = "linux"))]
        let _timer = self.reports.collect.is_none().then(crate::profile::start);
        let original = [lhs, rhs];
        let p = &mut self.reports;
        let eval = &mut self.eval;
        let state = p.state;
        state.verifications.set(state.verifications.get() + 1);
        let v = &mut self.verifier;
        let mut solved;
        let equation = if p.solve {
            solved = original.map(|s| s.to_bytes_with_nul().to_vec());
            let [left, right] = &mut solved;
            right.resize(4 * (p.max_len + 1), 0);
            if !p.solve::<N>(eval, left, right) {
                return Ok(false);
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
            return Ok(false);
        };
        let Some((decision, offset)) = v.consider(l, r, seed, &limits) else {
            return Ok(false);
        };
        let delta = offset.to_f64();
        let original_key = original.map(CStr::to_bytes);
        let solved_key = equation.map(CStr::to_bytes);
        let keep_all = !p.refine;
        if keep_all {
            if delta == 0.0 && state.exact.get() {
                return Ok(false);
            }
            if v.history.seen_delta(delta) {
                p.duplicate(4, lhs.to_bytes(), rhs.to_bytes());
                return Ok(false);
            }
            if v.history.contains(original_key[0], original_key[1]) {
                p.duplicate(1, lhs.to_bytes(), rhs.to_bytes());
                return Ok(false);
            }
        }
        p.explain::<N>(eval, original, delta, newton);
        if keep_all && p.solve && v.history.contains(solved_key[0], solved_key[1]) {
            p.duplicate(2, lhs.to_bytes(), rhs.to_bytes());
            return Ok(false);
        }

        // Historical Forth columns have distinct left and right limits.
        let rendered = [0, 1].map(|side| p.render(solved_key[side], p.format, side));
        let infix = matches!(p.format, 1 | 2);
        if keep_all
            && infix
            && v.history
                .contains(&rendered[0].compact, &rendered[1].compact)
        {
            p.duplicate(3, &rendered[0].compact, &rendered[1].compact);
            return Ok(false);
        }
        if decision == Decision::Record && p.trace(b's') {
            (p.emit)(b"therefore:\n");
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
                return Err(Stop::Memory);
            };
            if growth != 0 {
                p.reserve(growth)?;
            }
        }

        let text = rendered.map(|side| side.text);
        let simpler = decision == Decision::Simpler && text != v.last;
        if let Some(matches) = &mut p.collect {
            if decision == Decision::Record || simpler {
                matches.push(crate::Match {
                    lhs: l.to_owned(),
                    rhs: r.to_owned(),
                    equation: format!(
                        "{} = {}",
                        String::from_utf8_lossy(&text[0]),
                        String::from_utf8_lossy(&text[1])
                    ),
                    complexity: cost,
                    root: offset.clone() + &v.target,
                    offset,
                    kind: if simpler {
                        crate::MatchKind::Simpler
                    } else {
                        crate::MatchKind::Record
                    },
                });
            }
        }
        if simpler && p.output {
            (p.emit)(b"     Simpler match at the same distance: ");
            (p.emit)(&text[0]);
            (p.emit)(b" = ");
            (p.emit)(&text[1]);
            (p.emit)(format!(" (complexity {cost})\n").as_bytes());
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
            return Ok(false);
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
        if let Some(reason) = messages::stop(p, delta == 0., close) {
            return Err(Stop::Match(reason));
        }
        Ok(true)
    }
}
