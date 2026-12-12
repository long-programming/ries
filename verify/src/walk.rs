//! Depth-first traversal of the eligible symbols of a postfix form.
use crate::forms::{self, Config};
use crate::operations::step;
use crate::rules::prefix_attrs;
use crate::scalar::{native_precision, Machine, Real};
use crate::select::{select, Alphabet, Op, Selection};
use crate::stack::{Operand, Raw, Stack};
use crate::Stop;
use crate::{format::render, index::ExprIndex, matching::Matching, messages::tagname};
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_long, CStr};

#[derive(Default)]
pub struct Counters {
    pub exec: Cell<c_long>,
    pub cv: Cell<c_long>,
}

pub struct Checks<'a> {
    pub min: Raw,
    pub max: Raw,
    pub overflow: f64,
    pub vanished: f64,
    pub restriction: i16,
    pub canon: i16,
    pub side: i16,
    pub debug: &'a [u8; 128],
    pub counters: Option<&'a Counters>,
    pub names: &'a [&'a CStr],
    pub nominal: i32,
}

impl Checks<'_> {
    fn tracing(&self, flag: u8) -> bool {
        self.debug[flag as usize] & self.side as u8 != 0
    }
}

pub struct Engine<'a> {
    pub checks: Checks<'a>,
    pub stack: Stack<'a>,
    pub index: ExprIndex,
    pub matching: Matching<'a>,
}

#[derive(Default)]
pub struct Pass {
    pub forms: f64,
    pub generated: f64,
    pub pruned: f64,
    pub inserted: c_long,
}

struct Walker<'a, 'm> {
    target: i16,
    lhs: bool,
    trace: u8,
    inserted: c_long,
    shape: &'a [u8],
    arg1: &'a [i16],
    min_remaining: &'a [i16],
    max_remaining: &'a [i16],
    alphabet: &'a Alphabet,
    expr: &'a mut [u8],
    used: [i16; 256],
    exhausted: [u32; 3],
    rejected: f64,
    checks: &'a Checks<'a>,
    machine: &'a Machine,
    stack: &'a mut Stack<'m>,
    index: &'a mut ExprIndex,
    matching: &'a mut Matching<'m>,
}

unsafe extern "C" {
    fn printf(fmt: *const c_char, ...) -> c_int;
}

impl Walker<'_, '_> {
    fn children<N: Real>(&mut self, pos: usize, weight: i16) -> Result<f64, Stop> {
        let kind = (self.shape[pos] - b'a') as usize;
        let min = self.min_remaining[pos + 1];
        let max = self.max_remaining[pos + 1];
        let flags = self.trace;
        let first_lhs = pos == 0 && self.lhs;
        let attrs = prefix_attrs(
            self.shape,
            &self.expr[..pos],
            self.arg1[pos],
            !self.lhs,
            flags & 1 != 0,
        );
        let group = &self.alphabet.filters[kind];
        let exhausted = self.exhausted[kind];
        let selection = select(
            group,
            i32::from(self.target) - i32::from(max) - i32::from(weight),
            i32::from(self.target) - i32::from(min) - i32::from(weight),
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
            let error = step::<N>(self.machine, self.stack, op.sym, self.lhs, None);
            if let Some(calls) = self.checks.counters {
                calls.exec.set(calls.exec.get() + 1);
            }
            if let Err(error) = error {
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
                made += self.evaluate::<N>(pos + 1, next_weight)?;
            }
            // Restore even when a failed operation consumed one or more operands.
            self.stack.restore(start);
            self.exhausted[kind] = exhausted;
            self.used[sym] -= 1;
        }
        self.rejected += (group.all ^ selection.eligible).count_ones() as f64;
        Ok(made)
    }

    #[inline]
    fn evaluate<N: Real>(&mut self, len: usize, weight: i16) -> Result<f64, Stop> {
        let (top, depth) = self.stack.peek();
        let checks = self.checks;
        let x = N::load(top.value, self.machine);
        let num = |v| N::new(v, self.machine);
        let lhs = self.lhs;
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
            return self.reject::<N>(len, &top, flag, reason);
        }
        if len < self.shape.len() {
            return self.children::<N>(len, weight);
        }
        self.expr[len] = 0;
        if !checks.names.is_empty() {
            self.find::<N>(len, weight, &top);
        }
        if lhs && top.dx.abs() < checks.vanished {
            return self.reject::<N>(len, &top, b'B', 6);
        }
        if x < N::load(checks.min, self.machine) {
            return self.reject::<N>(len, &top, b'B', 7);
        }
        if x > N::load(checks.max, self.machine) {
            return self.reject::<N>(len, &top, b'B', 8);
        }
        if let Some(calls) = checks.counters {
            calls.cv.set(calls.cv.get() + 1);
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
                    return Ok(0.0);
                }
            }
        };
        let inserted = unsafe {
            self.matching
                .insert::<N>(self.index, &value, &self.expr[..=end])?
        };
        self.inserted += c_long::from(inserted);
        if checks.tracing(if inserted { b'G' } else { b'E' }) {
            self.trace_insert::<N>(end, weight, &value, inserted);
        }
        Ok(1.)
    }

    #[cold]
    fn print_value<N: Real>(&self, top: &Operand, nominal: bool) {
        let digits = if nominal {
            self.checks.nominal as usize
        } else {
            self.matching.reports.digits
        };
        let text = render(
            self.machine,
            N::load(top.value, self.machine),
            100,
            0,
            digits,
        );
        (self.matching.reports.emit)(text.as_bytes());
    }

    #[cold]
    fn find<N: Real>(&self, len: usize, weight: i16, top: &Operand) {
        unsafe {
            for &name in self.checks.names {
                if name.to_bytes() != &self.expr[..len] {
                    continue;
                }
                printf(c" [%s] = ".as_ptr(), name.as_ptr());
                self.print_value::<N>(top, false);
                if top.dx != 0. {
                    printf(c", d/dx = %g".as_ptr(), top.dx);
                }
                printf(
                    c" %s, complexity = {%d}\n".as_ptr(),
                    tagname(top.tag.into()),
                    i32::from(weight),
                );
            }
        }
    }

    #[cold]
    fn trace_insert<N: Real>(&self, len: usize, weight: i16, top: &Operand, inserted: bool) {
        unsafe {
            if !inserted {
                printf(c"reject [%s] = ".as_ptr(), self.expr.as_ptr());
                self.print_value::<N>(top, false);
                libc::puts(c" (duplicate value)".as_ptr());
                return;
            }
            printf(c"ge_2 inserted ".as_ptr());
            self.matching.reports.show(&self.expr[..len]);
            printf(c" = ".as_ptr());
            self.print_value::<N>(top, false);
            if top.dx != 0. {
                printf(
                    c", d/dx = %.*g".as_ptr(),
                    self.matching.reports.digits as i32 - 8,
                    top.dx,
                );
            }
            printf(
                c" %s {%d}\n".as_ptr(),
                tagname(top.tag.into()),
                i32::from(weight),
            );
        }
    }

    #[inline]
    fn reject<N: Real>(
        &mut self,
        len: usize,
        top: &Operand,
        flag: u8,
        reason: usize,
    ) -> Result<f64, Stop> {
        if self.checks.tracing(flag) {
            self.expr[len] = 0;
            self.trace_prune::<N>(top, reason);
        }
        self.rejected += 1.;
        Ok(0.)
    }

    #[cold]
    fn trace_prune<N: Real>(&self, top: &Operand, reason: usize) {
        let labels = [
            c"partial zero",
            c"partial noninteger",
            c"partial g_restr_sub",
            c"partial overflow",
            c"partial dx~=0",
            c"full.1 dx~=0",
            c"full.2 dx~=0",
            c"equval",
            c"equval",
        ];
        unsafe {
            let end = if reason == 5 { b']' } else { b')' };
            printf(
                c"prune %s [%s%c = ".as_ptr(),
                labels[reason].as_ptr(),
                self.expr.as_ptr(),
                i32::from(end),
            );
            self.print_value::<N>(top, (1..=3).contains(&reason));
            if (4..=6).contains(&reason) {
                printf(
                    c", d/dx = %.*g".as_ptr(),
                    self.matching.reports.digits as i32 - 8,
                    top.dx,
                );
            }
            if matches!(reason, 1 | 2 | 4..=6) {
                printf(c" %s".as_ptr(), tagname(top.tag.into()));
            }
            if reason >= 7 {
                printf(
                    c" too %s".as_ptr(),
                    if reason == 7 { c"low" } else { c"high" }.as_ptr(),
                );
            }
            libc::putchar(10);
        }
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
                    .any(|&op| self.used[op as usize] >= self.alphabet.limits[op as usize])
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
                step::<N>(self.machine, self.stack, op, self.lhs, None)?;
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
        let flags = self.trace;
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
                        i32::from(self.target),
                    );
                }
            } else if choice.light & bit != 0 {
                if flags & 4 != 0 {
                    printf(
                        c"prune complexity {%d} + rmaxw[%d] {%d} < e_minw {%d}\n".as_ptr(),
                        weight,
                        next,
                        i32::from(max),
                        i32::from(self.target),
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
            } else if self.lhs && pos == 0 && op.sym != b'x' {
                if flags & 8 != 0 {
                    printf(c"prune LHS must start with 'x'\n".as_ptr());
                }
            } else if flags & 16 != 0 {
                printf(c"prune symcount[%c]\n".as_ptr(), symbol);
            }
        }
    }
}

// Use the same output stream as native diagnostic callbacks.
fn form_trace(message: String) {
    unsafe {
        printf(c"%.*s".as_ptr(), message.len() as i32, message.as_ptr());
    }
}

impl Engine<'_> {
    /// A stop ends the current search without counting the partial pass.
    pub fn generate(&mut self, alphabet: &Alphabet, target: i16, lhs: bool) -> Result<Pass, Stop> {
        let machine = self.matching.eval.machine;
        assert_eq!(machine.value_bytes(), self.index.value_bytes);
        self.checks.side = if lhs { 2 } else { 1 };
        let pass = native_precision!(machine, N, self.generate_in::<N>(alphabet, target, lhs));
        if pass.is_err() {
            self.stack.action_len = 0;
        }
        pass
    }

    fn generate_in<N: Real>(
        &mut self,
        alphabet: &Alphabet,
        target: i16,
        lhs: bool,
    ) -> Result<Pass, Stop> {
        let limit = alphabet.limit;
        let checks = &self.checks;
        let debug = |flag: u8| checks.debug[flag as usize] != 0;
        let trace = (b'H'..=b'L').fold(0, |bits, flag| {
            bits | (u8::from(checks.tracing(flag)) << (flag - b'H'))
        });
        let cfg = Config {
            // A left-hand form must start with x. Using the full constant
            // range charges impossible forms against the dead-end budget.
            first_weight: if lhs {
                [self.matching.reports.weights[b'x' as usize]; 2]
            } else {
                alphabet.weight[0]
            },
            target,
            limit,
            min_symbol: alphabet.weight.iter().map(|w| w[0]).min().unwrap(),
            weight: alphabet.weight,
            unary: alphabet.filters[1].all != 0,
            binary: alphabet.filters[2].all != 0,
            trace: debug(b'w'),
        };
        let mut pass = Pass::default();
        // Each recursive walk restores its stack before the next form.
        let capacity = limit.max(0) as usize + 1;
        let mut scratch = vec![0; capacity];
        let mut min_remaining = vec![0i16; capacity];
        let mut max_remaining = vec![0i16; capacity];
        pass.forms = forms::generate(&cfg, |shape, arg1, min, max| {
            let len = shape.len();
            let name = || std::str::from_utf8(shape).expect("forms contain only a, b and c");
            if debug(b't') {
                let form = name();
                form_trace(format!("ge_1 on form {{{form}}}\n{target:3} >= {min:3} <= {{{form}}} <= {max:3} >= {target:3}\n"));
            }
            if debug(b'u') {
                form_trace(format!("setting up rminw and rmaxw arrays for form [{}] (length {len}):\n  position {len} (no sym): rminw[{len}] = 0, rmaxw[{len}] = 0.\n", name()));
            }
            min_remaining[len] = 0;
            max_remaining[len] = 0;
            for i in (0..len).rev() {
                let [a, b] = cfg.weight[(shape[i] - b'a') as usize];
                min_remaining[i] = min_remaining[i + 1].wrapping_add(a);
                max_remaining[i] = max_remaining[i + 1].wrapping_add(b);
                if debug(b'u') {
                    form_trace(format!(
                        "  position {i}, seft {}:  rminw[{i}] = {}, rmaxw[{i}] = {}.\n",
                        char::from(shape[i]),
                        min_remaining[i],
                        max_remaining[i]
                    ));
                }
            }
            let mut walker = Walker {
                target,
                lhs,
                trace,
                shape,
                arg1,
                min_remaining: &min_remaining,
                max_remaining: &max_remaining,
                alphabet,
                expr: &mut scratch,
                used: [0; 256],
                exhausted: alphabet.filters.each_ref().map(|g| g.disabled),
                rejected: 0.,
                inserted: 0,
                checks,
                machine: self.matching.eval.machine,
                stack: &mut self.stack,
                index: &mut self.index,
                matching: &mut self.matching,
            };
            let generated = walker.children::<N>(0, 0)?;
            pass.generated += generated;
            pass.pruned += walker.rejected;
            pass.inserted += walker.inserted;
            if debug(b'v') {
                let inserted = match walker.inserted {
                    0 => String::new(),
                    n => format!(" and inserted {n}"),
                };
                form_trace(format!(
                    "form {} generated {} expressions{inserted}.\n",
                    name(),
                    generated as c_long
                ));
            }
            Ok(())
        })?;
        Ok(pass)
    }
}
