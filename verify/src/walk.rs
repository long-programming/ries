//! Depth-first traversal of the eligible symbols of a postfix form.
use crate::operations::ries_step;
use crate::rules::prefix_attrs;
use crate::scalar::Machine;
use crate::select::{select, Op, Selection, SymbolFilter};
use crate::stack::Stack;
use std::ffi::{c_char, c_int, c_void};
use std::slice;

type Visit = extern "C" fn(*mut c_void, *mut u8, i16, i16, *const i16, i16) -> i16;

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
    context: *mut c_void,
    visit: Visit,
    machine: &'a Machine,
    stack: *mut Stack,
}

unsafe extern "C" {
    fn printf(fmt: *const c_char, ...) -> c_int;
}

impl Walker<'_> {
    fn children(&mut self, pos: usize, weight: i16) -> f64 {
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
            // The callback may append canonicalization operations to this
            // same stack. A failed operation can also have consumed inputs.
            let start = unsafe { (*self.stack).action_len };
            let error =
                unsafe { ries_step(self.machine, self.stack, op.sym, self.plan.lhs.into()) };
            match (self.visit)(
                self.context,
                self.expr.as_mut_ptr(),
                (pos + 1) as i16,
                next_weight,
                self.used.as_ptr(),
                error,
            ) {
                -1 => {}
                -2 => made += 1.0,
                _ => made += self.children(pos + 1, next_weight),
            }
            unsafe { (*self.stack).restore(start) };
            self.exhausted[kind] = exhausted;
            self.used[sym] -= 1;
        }
        self.rejected += (group.all ^ selection.eligible).count_ones() as f64;
        made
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
/// stack and its arrays are exclusively borrowed for the traversal. The
/// callback may access them through context during its call only. It returns
/// -1 on rejection, -2 on completion or 0 for a live prefix.
#[no_mangle]
pub unsafe extern "C" fn ries_expand(
    plan: &Plan,
    groups: &[SymbolFilter; 3],
    scratch: *mut u8,
    capacity: usize,
    pruned: *mut f64,
    context: *mut c_void,
    visit: Visit,
    machine: &Machine,
    stack: *mut Stack,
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
        context,
        visit,
        machine,
        stack,
    };
    let count = walker.children(0, 0);
    *pruned += walker.rejected;
    count
}
