//! Depth-first traversal of the eligible symbols of a postfix form.
use crate::operations::ries_step;
use crate::rules::prefix_attrs;
use crate::scalar::{Machine, Portable, Real};
use crate::select::{select, Op, Selection, SymbolFilter};
use crate::stack::{Operand, Raw, Stack};
use std::ffi::{c_char, c_int, c_long};
use std::slice;

#[repr(C)]
pub struct Checks<'a> {
    min: Raw,
    max: Raw,
    overflow: f64,
    vanished: f64,
    restriction: i16,
    canon: i16,
    find: i16,
    side: i16,
    limits: &'a [i16; 256],
    debug: &'a [u8; 128],
    exec_calls: *mut c_long,
    cv_calls: *mut c_long,
    prune: extern "C" fn(i32, *const u8, &Operand),
    visit: extern "C" fn(*mut u8, i16, i16, &Operand, i32),
}

impl Checks<'_> {
    fn tracing(&self, flag: u8) -> bool {
        self.debug[flag as usize] & self.side as u8 != 0
    }
}

#[repr(C)]
pub struct Plan {
    shape: *const u8,
    arg1: *const i16,
    min_remaining: *const i16,
    max_remaining: *const i16,
    len: i16,
    low: i16,
    high: i16,
    lhs: i16,
    trace: u8,
}

struct Walker<'a> {
    plan: &'a Plan,
    shape: &'a [u8],
    arg1: &'a [i16],
    min_remaining: &'a [i16],
    max_remaining: &'a [i16],
    groups: &'a [SymbolFilter; 3],
    expr: &'a mut [u8],
    used: [i16; 256],
    exhausted: [u32; 3],
    rejected: f64,
    checks: &'a Checks<'a>,
    machine: &'a Machine,
    stack: &'a mut Stack,
}

unsafe extern "C" {
    fn printf(fmt: *const c_char, ...) -> c_int;
}

impl Walker<'_> {
    fn children<N: Real>(&mut self, pos: usize, weight: i16) -> f64 {
        let kind = (self.shape[pos] - b'a') as usize;
        let min = self.min_remaining[pos + 1];
        let max = self.max_remaining[pos + 1];
        let flags = self.plan.trace;
        let first_lhs = pos == 0 && self.plan.lhs != 0;
        let attrs = prefix_attrs(
            self.shape,
            &self.expr[..pos],
            self.arg1[pos],
            self.plan.lhs == 0,
            flags & 1 != 0,
        );
        let group = &self.groups[kind];
        let exhausted = self.exhausted[kind];
        let selection = select(
            group,
            i32::from(self.plan.low) - i32::from(max) - i32::from(weight),
            i32::from(self.plan.high) - i32::from(min) - i32::from(weight),
            attrs,
            exhausted,
            first_lhs,
        );
        let trace_slots = flags & 30 != 0;
        let mut slots = if trace_slots {
            group.all
        } else {
            selection.eligible
        };
        if flags & 2 != 0 {
            unsafe {
                printf(
                    c"%d symbols to try.\n".as_ptr(),
                    group.all.count_ones() as i32,
                );
            }
        }
        let mut made = 0.0;
        while slots != 0 {
            let i = slots.trailing_zeros();
            let bit = 1 << i;
            slots &= slots - 1;
            let op = group.ops[i as usize];
            let next_weight = weight.wrapping_add(op.weight);
            if trace_slots {
                self.trace_op(pos, next_weight, op, bit, &selection, attrs, min, max);
                if selection.eligible & bit == 0 {
                    continue;
                }
            }
            self.expr[pos] = op.sym;
            let sym = op.sym as usize;
            self.used[sym] += 1;
            if self.used[sym] == op.limit {
                self.exhausted[kind] |= bit;
            }
            let start = self.stack.action_len;
            let error =
                unsafe { ries_step(self.machine, self.stack, op.sym, self.plan.lhs.into()) };
            if !self.checks.exec_calls.is_null() {
                unsafe { *self.checks.exec_calls += 1 };
            }
            if error != 0 {
                if self.checks.tracing(b'A') {
                    self.expr[pos + 1] = 0;
                    unsafe {
                        printf(
                            c"prune partial exec error [%s) got %d\n".as_ptr(),
                            self.expr.as_ptr(),
                            error as i32,
                        );
                    }
                }
            } else {
                made += self.evaluate::<N>(pos + 1, next_weight);
            }
            // Restore even when a failed operation consumed one or more operands.
            self.stack.restore(start);
            self.exhausted[kind] = exhausted;
            self.used[sym] -= 1;
        }
        self.rejected += (group.all ^ selection.eligible).count_ones() as f64;
        made
    }

    #[inline]
    fn evaluate<N: Real>(&mut self, len: usize, weight: i16) -> f64 {
        let (top, depth) = self.stack.peek();
        let checks = self.checks;
        let x = N::load(top.value, self.machine);
        let num = |v| N::new(v, self.machine);
        let lhs = self.plan.lhs != 0;
        // A constant on top of a deeper stack may still be combined with x.
        let reason = if x == num(0.0) {
            Some((b'B', 0))
        } else if top.tag < checks.restriction {
            Some((b'C', if checks.restriction == 6 { 1 } else { 2 }))
        } else if x.abs() >= num(checks.overflow) {
            Some((b'D', 3))
        } else if lhs
            && (top.dx != 0.0 || depth == 1)
            && num(top.dx.abs()) / (num(1.0) + x.abs()) < num(checks.vanished)
        {
            Some((b'B', if top.dx != 0.0 { 4 } else { 5 }))
        } else {
            None
        };
        if let Some((flag, reason)) = reason {
            return self.reject(len, &top, flag, reason);
        }
        if len < self.shape.len() {
            return self.children::<N>(len, weight);
        }
        self.expr[len] = 0;
        if checks.find != 0 {
            (checks.visit)(self.expr.as_mut_ptr(), len as i16, weight, &top, 1);
        }
        if lhs && top.dx.abs() < checks.vanished {
            return self.reject(len, &top, b'B', 6);
        }
        if x < N::load(checks.min, self.machine) {
            return self.reject(len, &top, b'B', 7);
        }
        if x > N::load(checks.max, self.machine) {
            return self.reject(len, &top, b'B', 8);
        }
        if !checks.cv_calls.is_null() {
            unsafe { *checks.cv_calls += 1 };
        }
        let (end, value) = if checks.canon == 0 {
            (len, top)
        } else {
            match self.reduce::<N>(len, top) {
                Ok(result) => result,
                Err(error) => {
                    if checks.tracing(b'G') {
                        self.expr[len] = 0;
                        unsafe {
                            printf(
                                c"prune canonval exec error [%s) got %d\n".as_ptr(),
                                self.expr.as_ptr(),
                                error as i32,
                            );
                        }
                    }
                    return 0.0;
                }
            }
        };
        (checks.visit)(self.expr.as_mut_ptr(), end as i16, weight, &value, 0);
        1.0
    }

    #[inline]
    fn reject(&mut self, len: usize, top: &Operand, flag: u8, reason: i32) -> f64 {
        if self.checks.tracing(flag) {
            self.expr[len] = 0;
            (self.checks.prune)(reason, self.expr.as_ptr(), top);
        }
        self.rejected += 1.0;
        0.0
    }

    // Apply each configured operation at most once, in historical order.
    // Recheck the magnitude after every change, in native precision.
    fn reduce<N: Real>(&mut self, len: usize, mut top: Operand) -> Result<(usize, Operand), i16> {
        let trace = self.checks.tracing(b'F');
        let mut x = N::load(top.value, self.machine);
        let mut end = len;
        if trace {
            unsafe {
                printf(
                    c"canonval: ip %d, el %d [%s] val=%g, dv=%g\n".as_ptr(),
                    len as i32,
                    len as i32,
                    self.expr.as_ptr(),
                    x.double(),
                    top.dx,
                );
            }
        }
        for (mask, ops, label) in [
            (1, b"n".as_slice(), c"   neg"),
            (2, b"r", c" recip"),
            (4, b"2/", c"    2/"),
            (8, b"2*", c"    2*"),
        ] {
            if self.checks.canon & mask == 0
                || end + ops.len() >= self.expr.len()
                || ops
                    .iter()
                    .any(|&op| self.used[op as usize] >= self.checks.limits[op as usize])
            {
                continue;
            }
            let apply = match mask {
                1 => x < N::new(0., self.machine),
                4 => x.abs() >= N::new(2., self.machine),
                _ => x.abs() < N::new(1., self.machine),
            };
            if !apply {
                continue;
            }
            for &op in ops {
                let err = unsafe { ries_step(self.machine, self.stack, op, self.plan.lhs.into()) };
                if err != 0 {
                    return Err(err);
                }
                self.expr[end] = op;
                end += 1;
            }
            self.expr[end] = 0;
            top = self.stack.peek().0;
            x = N::load(top.value, self.machine);
            if trace {
                unsafe {
                    printf(
                        c"%s -> ip %d, el %d [%s] val=%g, dv=%g, tg %x\n".as_ptr(),
                        label.as_ptr(),
                        end as i32,
                        len as i32,
                        self.expr.as_ptr(),
                        x.double(),
                        top.dx,
                        top.tag as u32,
                    );
                }
            }
        }
        Ok((end, top))
    }

    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn trace_op(
        &self,
        pos: usize,
        weight: i16,
        op: Op,
        bit: u32,
        choice: &Selection,
        attrs: u32,
        min: i16,
        max: i16,
    ) {
        let flags = self.plan.trace;
        let symbol = i32::from(op.sym);
        let weight = i32::from(weight);
        let next = (pos + 1) as i32;
        unsafe {
            if flags & 2 != 0 {
                printf(
                    c"trying [%.*s) . '%c' {%d}:\n".as_ptr(),
                    pos as i32,
                    self.expr.as_ptr(),
                    symbol,
                    weight,
                );
            }
            if choice.eligible & bit != 0 {
                return;
            }
            if choice.heavy & bit != 0 {
                if flags & 4 != 0 {
                    printf(
                        c"prune complexity {%d} + rminw[%d] {%d} > e_maxw {%d}\n".as_ptr(),
                        weight,
                        next,
                        i32::from(min),
                        i32::from(self.plan.high),
                    );
                }
            } else if choice.light & bit != 0 {
                if flags & 4 != 0 {
                    printf(
                        c"prune complexity {%d} + rmaxw[%d] {%d} < e_minw {%d}\n".as_ptr(),
                        weight,
                        next,
                        i32::from(max),
                        i32::from(self.plan.low),
                    );
                }
            } else if choice.forbidden & bit != 0 {
                if flags & 8 != 0 {
                    let n = pos.min(3);
                    printf(
                        c"prune on symbol rules: %.*s:%c atts %x & mask %x == %x reject\n".as_ptr(),
                        n as i32,
                        self.expr[pos - n..].as_ptr(),
                        symbol,
                        attrs,
                        op.rules,
                        attrs & op.rules,
                    );
                }
            } else if self.plan.lhs != 0 && pos == 0 && op.sym != b'x' {
                if flags & 8 != 0 {
                    printf(c"prune LHS must start with 'x'\n".as_ptr());
                }
            } else if flags & 16 != 0 {
                printf(c"prune symcount[%c]\n".as_ptr(), symbol);
            }
        }
    }
}

/// # Safety
/// The plan and filters remain live through this traversal. scratch is a
/// separate initialized buffer with room for canonicalization and a final NUL.
/// stack and its arrays are exclusive to the traversal. The callbacks may
/// inspect the expression and operand only during their call.
#[no_mangle]
pub unsafe extern "C" fn ries_expand(
    plan: &Plan,
    groups: &[SymbolFilter; 3],
    scratch: *mut u8,
    capacity: usize,
    pruned: *mut f64,
    checks: &Checks,
    machine: &Machine,
    stack: &mut Stack,
) -> f64 {
    let len = plan.len as usize;
    let mut walker = Walker {
        plan,
        shape: slice::from_raw_parts(plan.shape, len),
        arg1: slice::from_raw_parts(plan.arg1, len),
        min_remaining: slice::from_raw_parts(plan.min_remaining, len + 1),
        max_remaining: slice::from_raw_parts(plan.max_remaining, len + 1),
        groups,
        expr: slice::from_raw_parts_mut(scratch, capacity),
        used: [0; 256],
        exhausted: groups.each_ref().map(|g| g.disabled),
        rejected: 0.0,
        checks,
        machine,
        stack,
    };
    let count = match machine.format {
        1 => walker.children::<f64>(0, 0),
        #[cfg(all(
            target_arch = "x86_64",
            target_os = "linux",
            target_env = "gnu",
            target_pointer_width = "64"
        ))]
        2 => walker.children::<crate::extended::Extended>(0, 0),
        _ => walker.children::<Portable>(0, 0),
    };
    *pruned += walker.rejected;
    count
}
