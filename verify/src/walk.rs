//! Depth-first traversal of the eligible symbols of a postfix form.
#![forbid(unsafe_code)]
mod parallel;
use crate::forms::{self, Config};
use crate::operations::step;
use crate::report::diag;
use crate::report::{number, short};
use crate::rules::prefix_attrs;
use crate::scalar::{native_precision, Machine, Real};
use crate::select::{select, Alphabet, Op, Selection};
use crate::stack::{Operand, Raw, Stack};
use crate::Stop;
use crate::{format::render, index::ExprIndex, matching::Matching, messages::tag};
use std::cell::Cell;
use std::ffi::{c_long, CStr};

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
    pub counters: Option<&'a Counters>,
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

// Generation reads immutable search inputs. Only the caller owns the index,
// candidate verification and the choice of the next side to expand.
struct Task<'a> {
    cfg: Config,
    lhs: bool,
    alphabet: &'a Alphabet,
    checks: &'a Checks<'a>,
    machine: &'a Machine,
}

enum Sink<'a, 'm> {
    Direct(&'a mut ExprIndex, &'a mut Matching<'m>),
    Worker(&'a mut parallel::Worker<'a>),
    Screen(&'a mut dyn FnMut(f64, &[u8])),
}

struct Walker<'a, 'm, 's> {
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
    counters: Option<&'a Counters>,
    sink: &'a mut Sink<'s, 'm>,
}

impl<'m> Walker<'_, 'm, '_> {
    #[cold]
    fn reports(&self) -> &crate::Promotion<'m> {
        match self.sink {
            Sink::Direct(_, ref matching) => &matching.reports,
            Sink::Worker(_) | Sink::Screen(_) => unreachable!("traces run serially"),
        }
    }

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
            diag(format!("{} symbols to try.\n", group.all.count_ones()));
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
            if let Some(calls) = self.counters {
                calls.exec.set(calls.exec.get() + 1);
            }
            if let Err(error) = error {
                if self.checks.tracing(b'A') {
                    diag(format!(
                        "prune partial exec error [{}) got {error}\n",
                        String::from_utf8_lossy(&self.expr[..=pos])
                    ));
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
        if let Some(calls) = self.counters {
            calls.cv.set(calls.cv.get() + 1);
        }
        let (end, value) = if checks.canon == 0 {
            (len, top)
        } else {
            match self.reduce::<N>(len, top) {
                Ok(result) => result,
                Err(error) => {
                    if checks.tracing(b'G') {
                        diag(format!(
                            "prune canonval exec error [{}) got {error}\n",
                            String::from_utf8_lossy(&self.expr[..len])
                        ));
                    }
                    return Ok(0.0);
                }
            }
        };
        let expr = &self.expr[..=end];
        let inserted = match self.sink {
            Sink::Direct(index, matching) => {
                matching.insert::<N>(index, crate::index::Route::ROOT, &value, expr)?
            }
            Sink::Screen(visit) => {
                visit(x.double(), &expr[..end]);
                return Ok(1.);
            }
            Sink::Worker(worker) => {
                worker.push(
                    value,
                    expr,
                    N::load(value.value, self.machine).double() as f32,
                )?;
                return Ok(1.);
            }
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
            self.reports().digits
        };
        let text = render(
            self.machine,
            N::load(top.value, self.machine),
            100,
            0,
            digits,
        );
        (self.reports().emit)(text.as_bytes());
    }

    #[cold]
    fn find<N: Real>(&self, len: usize, weight: i16, top: &Operand) {
        for &name in self.checks.names {
            if name.to_bytes() != &self.expr[..len] {
                continue;
            }
            diag(format!(" [{}] = ", name.to_string_lossy()));
            self.print_value::<N>(top, false);
            if top.dx != 0. {
                diag(format!(", d/dx = {}", short(top.dx)));
            }
            diag(format!(
                " {}, complexity = {{{weight}}}\n",
                tag(top.tag.into())
            ));
        }
    }

    #[cold]
    fn derivative(&self, dx: f64) {
        diag(format!(
            ", d/dx = {}",
            number(dx, self.reports().digits as i32 - 8)
        ));
    }

    #[cold]
    fn trace_insert<N: Real>(&self, len: usize, weight: i16, top: &Operand, inserted: bool) {
        if !inserted {
            diag(format!(
                "reject [{}] = ",
                String::from_utf8_lossy(&self.expr[..len])
            ));
            self.print_value::<N>(top, false);
            diag(" (duplicate value)\n");
            return;
        }
        diag("ge_2 inserted ");
        self.reports().show(&self.expr[..len]);
        diag(" = ");
        self.print_value::<N>(top, false);
        if top.dx != 0. {
            self.derivative(top.dx);
        }
        diag(format!(" {} {{{weight}}}\n", tag(top.tag.into())));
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
            self.trace_prune::<N>(top, len, reason);
        }
        self.rejected += 1.;
        Ok(0.)
    }

    #[cold]
    fn trace_prune<N: Real>(&self, top: &Operand, len: usize, reason: usize) {
        let labels = [
            "partial zero",
            "partial noninteger",
            "partial g_restr_sub",
            "partial overflow",
            "partial dx~=0",
            "full.1 dx~=0",
            "full.2 dx~=0",
            "equval",
            "equval",
        ];
        let end = if reason == 5 { ']' } else { ')' };
        diag(format!(
            "prune {} [{}{end} = ",
            labels[reason],
            String::from_utf8_lossy(&self.expr[..len])
        ));
        self.print_value::<N>(top, (1..=3).contains(&reason));
        if (4..=6).contains(&reason) {
            self.derivative(top.dx);
        }
        if matches!(reason, 1 | 2 | 4..=6) {
            diag(format!(" {}", tag(top.tag.into())));
        }
        if reason >= 7 {
            diag(if reason == 7 { " too low" } else { " too high" });
        }
        diag("\n");
    }

    // Apply each configured operation at most once, in historical order.
    // Recheck the magnitude after every change, in native precision.
    fn reduce<N: Real>(&mut self, len: usize, mut top: Operand) -> Result<(usize, Operand), i16> {
        let trace = self.checks.tracing(b'F');
        let mut x = N::load(top.value, self.machine);
        let mut end = len;
        if trace {
            diag(format!(
                "canonval: ip {len}, el {len} [{}] val={}, dv={}\n",
                String::from_utf8_lossy(&self.expr[..len]),
                short(x.double()),
                short(top.dx)
            ));
        }
        for (mask, ops, label) in [
            (1, b"n".as_slice(), "   neg"),
            (2, b"r", " recip"),
            (4, b"2/", "    2/"),
            (8, b"2*", "    2*"),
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
                diag(format!(
                    "{label} -> ip {end}, el {len} [{}] val={}, dv={}, tg {:x}\n",
                    String::from_utf8_lossy(&self.expr[..end]),
                    short(x.double()),
                    short(top.dx),
                    top.tag as u32
                ));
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
        let symbol = char::from(op.sym);
        let next = pos + 1;
        let target = self.target;
        if flags & 2 != 0 {
            diag(format!(
                "trying [{}) . '{symbol}' {{{weight}}}:\n",
                String::from_utf8_lossy(&self.expr[..pos])
            ));
        }
        if choice.eligible & bit != 0 {
            return;
        }
        if choice.heavy & bit != 0 {
            if flags & 4 != 0 {
                diag(format!("prune complexity {{{weight}}} + rminw[{next}] {{{min}}} > e_maxw {{{target}}}\n"));
            }
        } else if choice.light & bit != 0 {
            if flags & 4 != 0 {
                diag(format!("prune complexity {{{weight}}} + rmaxw[{next}] {{{max}}} < e_minw {{{target}}}\n"));
            }
        } else if choice.forbidden & bit != 0 {
            if flags & 8 != 0 {
                let tail = String::from_utf8_lossy(&self.expr[pos.saturating_sub(3)..pos]);
                diag(format!("prune on symbol rules: {tail}:{symbol} atts {attrs:x} & mask {:x} == {:x} reject\n",op.rules, attrs & op.rules));
            }
        } else if self.lhs && pos == 0 && op.sym != b'x' {
            if flags & 8 != 0 {
                diag("prune LHS must start with 'x'\n");
            }
        } else if flags & 16 != 0 {
            diag(format!("prune symcount[{symbol}]\n"));
        }
    }
}

impl Config {
    fn pass(alphabet: &Alphabet, target: i16, x_weight: Option<i16>, trace: bool) -> Self {
        Self {
            // A left-hand form must start with x. Using the full constant
            // range charges impossible forms against the dead-end budget.
            first_weight: if let Some(x) = x_weight {
                [x; 2]
            } else {
                alphabet.weight[0]
            },
            target,
            limit: alphabet.limit,
            min_symbol: alphabet.weight.iter().map(|w| w[0]).min().unwrap(),
            weight: alphabet.weight,
            unary: alphabet.filters[1].all != 0,
            binary: alphabet.filters[2].all != 0,
            trace,
        }
    }
}

// One-sided catalog searches have no variable subtree. Stream every complete
// constant expression to the shared target index without building a second tree.
pub(crate) fn screen(
    settings: &crate::Settings,
    alphabet: &Alphabet,
    mut visit: impl FnMut(f64, &[u8]),
) -> Result<(), Stop> {
    let machine = &settings.machine;
    let checks = settings.checks(&[]);
    let mut stack = Stack::new(alphabet.limit as usize, None);
    if machine.mantissa_bits() != 53 {
        stack.cache_powers();
    }
    let budget = settings.budget();
    let (mut generated, mut pruned) = (1., 0.); // one x on the left
    for target in 2..=alphabet.max_complexity() {
        let task = Task {
            cfg: Config::pass(alphabet, target, None, false),
            lhs: false,
            alphabet,
            checks: &checks,
            machine,
        };
        let pass = native_precision!(
            machine,
            N,
            task.walk::<N>(&mut stack, None, Sink::Screen(&mut visit))?
        );
        generated += pass.generated;
        pruned += pass.pruned;
        if generated >= budget || pruned >= budget * 15. {
            break;
        }
    }
    Ok(())
}

impl Engine<'_> {
    pub(crate) fn generate(
        &mut self,
        alphabet: &Alphabet,
        target: i16,
        lhs: bool,
        threads: usize,
    ) -> Result<Pass, Stop> {
        let machine = self.matching.eval.machine;
        assert_eq!(machine.value_bytes(), self.index.value_bytes);
        self.checks.side = if lhs { 2 } else { 1 };
        let cfg = Config::pass(
            alphabet,
            target,
            lhs.then_some(self.matching.reports.weights[b'x' as usize]),
            self.checks.debug[b'w' as usize] != 0,
        );
        let task = Task {
            cfg,
            lhs,
            alphabet,
            checks: &self.checks,
            machine,
        };
        let pass = native_precision!(machine, N, {
            if threads > 1 {
                task.parallel::<N>(threads - 1, &mut self.index, &mut self.matching)
            } else {
                task.walk::<N>(
                    &mut self.stack,
                    self.counters,
                    Sink::Direct(&mut self.index, &mut self.matching),
                )
            }
        });
        if pass.is_err() {
            self.stack.action_len = 0;
        }
        pass
    }
}

impl Task<'_> {
    fn walk<'m, N: Real>(
        &self,
        stack: &mut Stack<'m>,
        counters: Option<&Counters>,
        mut sink: Sink<'_, 'm>,
    ) -> Result<Pass, Stop> {
        let Self {
            ref cfg,
            lhs,
            alphabet,
            checks,
            machine,
        } = *self;
        let target = cfg.target;
        let limit = cfg.limit;
        let debug = |flag: u8| checks.debug[flag as usize] != 0;
        let trace = (b'H'..=b'L').fold(0, |bits, flag| {
            bits | (u8::from(checks.tracing(flag)) << (flag - b'H'))
        });
        let mut pass = Pass::default();
        // Each recursive walk restores its stack before the next form.
        let capacity = limit.max(0) as usize + 1;
        let mut scratch = vec![0; capacity];
        let mut min_remaining = vec![0i16; capacity];
        let mut max_remaining = vec![0i16; capacity];
        pass.forms = forms::generate(cfg, |shape, arg1, min, max| {
            if let Sink::Worker(worker) = &mut sink {
                if !worker.assigned() {
                    return Ok(());
                }
            }
            let len = shape.len();
            let name = || std::str::from_utf8(shape).expect("forms contain only a, b and c");
            if debug(b't') {
                let form = name();
                diag(format!("ge_1 on form {{{form}}}\n{target:3} >= {min:3} <= {{{form}}} <= {max:3} >= {target:3}\n"));
            }
            if debug(b'u') {
                diag(format!("setting up rminw and rmaxw arrays for form [{}] (length {len}):\n  position {len} (no sym): rminw[{len}] = 0, rmaxw[{len}] = 0.\n", name()));
            }
            min_remaining[len] = 0;
            max_remaining[len] = 0;
            for i in (0..len).rev() {
                let [a, b] = cfg.weight[(shape[i] - b'a') as usize];
                min_remaining[i] = min_remaining[i + 1].wrapping_add(a);
                max_remaining[i] = max_remaining[i + 1].wrapping_add(b);
                if debug(b'u') {
                    diag(format!(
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
                machine,
                stack,
                counters,
                sink: &mut sink,
            };
            let generated = walker.children::<N>(0, 0)?;
            pass.generated += generated;
            pass.pruned += walker.rejected;
            pass.inserted += walker.inserted;
            if let Sink::Worker(worker) = walker.sink {
                worker.flush(Some(walker.rejected))?;
            }
            if debug(b'v') {
                let inserted = match walker.inserted {
                    0 => String::new(),
                    n => format!(" and inserted {n}"),
                };
                diag(format!(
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
