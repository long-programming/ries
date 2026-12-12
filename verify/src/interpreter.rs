//! Evaluate checked postfix sequences. A search generates the same operations
//! incrementally, with a reversible stack for backtracking.
use crate::{
    operations::step,
    scalar::{native_precision, Machine, Real},
    stack::{Operand, Raw, Stack},
};
use std::ffi::CStr;

pub(super) type Trace = unsafe extern "C" fn(*const u8, usize, &Operand, i16);

#[repr(C)]
pub struct Evaluation<'a> {
    pub machine: &'a Machine,
    stack: &'a mut Stack,
    effects: &'a [u8; 256],
    max_length: usize,
    pub trace: Option<Trace>,
}

impl Evaluation<'_> {
    pub fn evaluate<N: Real>(
        &mut self,
        expr: &CStr,
        x: Option<&Raw>,
    ) -> Result<(Operand, u16), i16> {
        // Scratch space is private to this evaluation, even on a failed step.
        self.stack.action_len = 0;
        let expr = expr.to_bytes();
        checked(expr, self.effects, self.max_length, |op, i, dx| {
            step::<N>(self.machine, self.stack, op, dx, x)?;
            if let Some(trace) = self.trace {
                if let Some((value, depth)) = self.stack.top() {
                    unsafe {
                        trace(expr.as_ptr(), i + 1, &value, (depth - 1) as i16);
                    }
                }
            }
            Ok(())
        })?;
        Ok(self.stack.peek())
    }
}

/// # Safety
/// The expression is NUL terminated, the evaluation stack is exclusive,
/// and index, when non-null, points to writable storage.
#[no_mangle]
pub unsafe extern "C" fn ries_eval(
    ctx: &mut Evaluation,
    expr: *const u8,
    out: &mut Operand,
    index: *mut i16,
) -> i16 {
    let expr = CStr::from_ptr(expr.cast());
    match native_precision!(ctx.machine, N, ctx.evaluate::<N>(expr, None)) {
        Ok((v, depth)) => {
            *out = v;
            if !index.is_null() {
                *index = (depth - 1) as i16;
            }
            0
        }
        Err(err) => err,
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
