//! Evaluate checked postfix sequences. A search generates the same operations
//! incrementally, with a reversible stack for backtracking.
use crate::{
    operations::step,
    scalar::{native_precision, Machine, Real},
    stack::{Operand, Raw, Stack},
};
use std::ffi::CStr;

use crate::{display, format, messages, report::Output, Symbols};
use std::cell::Cell;

pub struct Evaluation<'a> {
    pub machine: &'a Machine,
    pub stack: Stack<'a>,
    pub symbols: &'a Symbols,
    pub max_length: usize,
    pub trace: bool,
    pub debug: &'a [u8; 128],
    pub multiply: bool,
    pub nominal: i32,
    pub digits: i32,
    pub atan: &'a Cell<u8>,
    pub emit: Output,
}

impl Evaluation<'_> {
    #[cold]
    fn show_step<N: Real>(&self, prefix: &[u8]) {
        if self.stack.top().is_none() {
            return;
        }
        let rendered = unsafe {
            display::render(
                prefix,
                self.symbols,
                2,
                self.multiply,
                usize::MAX,
                (self.debug[b'p' as usize] != 0).then_some(self.emit),
                self.max_length,
            )
        };
        self.atan.set(self.atan.get() | rendered.atan_flags);
        let (v, _) = self.stack.peek();
        let text = format::render(
            self.machine,
            N::load(v.value, self.machine),
            100,
            0,
            self.nominal as usize,
        );
        messages::eval_step(
            &rendered.text,
            &text,
            v.dx,
            v.tag.into(),
            self.digits,
            self.debug[b'N' as usize] != 0,
            self.emit,
        );
    }

    /// # Safety
    /// Symbol names must remain valid C strings throughout evaluation.
    pub unsafe fn argument(&mut self, expr: &CStr, cost: i16) {
        let m = self.machine;
        let digits = self.digits;
        let render = |raw| {
            native_precision!(
                m,
                N,
                format::render(m, N::load(raw, m), 100, 0, digits as usize)
            )
        };
        let bytes = expr.to_bytes();
        let x = if bytes.contains(&b'x') {
            render(m.variable())
        } else {
            String::new()
        };
        messages::eval_heading(bytes, &x, self.digits, self.emit);
        let result = native_precision!(m, N, self.evaluate::<N>(expr, None));
        messages::eval_result(bytes, result, cost, self.digits, self.emit, render);
    }

    pub(crate) fn evaluate<N: Real>(
        &mut self,
        expr: &CStr,
        x: Option<&Raw>,
    ) -> Result<(Operand, u16), i16> {
        // Scratch space is private to this evaluation, even on a failed step.
        self.stack.action_len = 0;
        let expr = expr.to_bytes();
        checked(expr, &self.symbols.effects, self.max_length, |op, i, dx| {
            step::<N>(self.machine, &mut self.stack, op, dx, x)?;
            if self.trace {
                self.show_step::<N>(&expr[..=i]);
            }
            Ok(())
        })?;
        Ok(self.stack.peek())
    }
}

fn checked(
    expr: &[u8],
    effects: &[u8; 256],
    max_length: usize,
    mut run: impl FnMut(u8, usize, bool) -> Result<(), i16>,
) -> Result<(), i16> {
    let derivatives = expr.contains(&b'x');
    let (mut depth, mut saved, mut actions) = (0usize, 0usize, 0usize);
    for (position, &op) in expr.iter().enumerate() {
        if position >= max_length {
            return Err(-13); // expression too long
        }
        let (pops, pushes) = match effects[usize::from(op)] {
            b'0' => (0, 0),
            b'a' => (0, 1),
            b'b' => (1, 1),
            b'c' => (2, 1),
            _ => return Err(-15), // unknown stack effect
        };
        if depth < pops {
            return Err(-17); // stack underflow
        }
        depth = depth - pops + pushes;
        if depth > max_length.div_ceil(2) {
            return Err(-16); // stack overflow
        }
        saved += pops;
        actions += pops + pushes;
        if saved >= max_length || actions > max_length * 2 {
            return Err(-14); // undo storage exhausted
        }
        run(op, position, derivatives)?;
    }
    if depth == 0 {
        Err(-17)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_each_prefix_before_executing_it() {
        let mut effects = [0; 256];
        for (op, role) in [(b'x', b'a'), (b'1', b'a'), (b'+', b'c'), (b' ', b'0')] {
            effects[op as usize] = role;
        }
        for (input, status, dx, steps) in [
            ("", -17, 0, 0),
            (" ", -17, 0, 1),
            ("1+", -17, 0, 1),
            ("1?", -15, 0, 1),
            ("111", -16, 0, 2),
            ("1x+", 0, 1, 3),
            ("1x+1", -13, 1, 3),
        ] {
            let mut calls: Vec<i32> = vec![];
            let status_actual = checked(input.as_bytes(), &effects, 3, |_, i, contains_x| {
                assert_eq!(i, calls.len());
                calls.push(i32::from(contains_x));
                Ok(())
            })
            .err()
            .unwrap_or(0);
            assert_eq!((status_actual, calls), (status, vec![dx; steps]), "{input}");
        }
    }
}
