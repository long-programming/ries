//! Balance the two sides by retained values, then stop at the configured work budget.
use crate::{settings::*, symbols::Registry};
use libc::{c_int, c_long, printf};
use ries_verify::{print_progress, search_advice, search_exhausted, Engine, Pass};
use ries_verify::{print_summary, Legend, Outcome, Promotion, SearchStats};
use ries_verify::{Checks, Evaluation, Machine, Matching, Raw, Stack};
use ries_verify::{Counters, ExprIndex, Stop, Symbols, Verifier};
use std::ffi::CStr;

#[derive(Clone, Copy, Default)]
struct Side {
    high: i16,
    done: i16,
    inserted: c_long,
    generated: f64,
    pruned: f64,
}

#[derive(Clone, Copy, Default)]
struct Search {
    rhs: Side,
    lhs: Side,
    total: f64,
}

impl Search {
    fn side(&mut self, lhs: bool) -> &mut Side {
        if lhs {
            &mut self.lhs
        } else {
            &mut self.rhs
        }
    }
}

fn next_pass(search: &mut Search) -> bool {
    let lhs = search.lhs.done == 0
        && (search.rhs.done != 0 || search.lhs.inserted <= search.rhs.inserted);
    let side = search.side(lhs);
    side.high = side.high.saturating_add(1);
    lhs
}

fn finish_pass(
    search: &mut Search,
    lhs: bool,
    pass: Pass,
    max_complexity: i16,
    one_sided: bool,
    budget: f64,
) -> i32 {
    let Pass {
        generated,
        inserted,
        pruned,
        ..
    } = pass;
    let side = search.side(lhs);
    side.inserted += inserted;
    side.generated += generated;
    side.pruned += pruned;
    side.done = i16::from(side.high >= max_complexity || (lhs && one_sided && side.inserted > 0));
    search.total += generated;
    if search.lhs.done != 0 && search.rhs.done != 0 {
        2 // Alphabet exhausted on both sides.
    } else {
        i32::from(search.total >= budget || search.lhs.pruned + search.rhs.pruned >= budget * 15.0)
    }
}

// Keep byte-oriented symbol names on the same buffered stream as printf.
pub(crate) fn emit(text: &[u8]) {
    for chunk in text.chunks(c_int::MAX as usize) {
        unsafe {
            printf(c"%.*s".as_ptr(), chunk.len() as c_int, chunk.as_ptr());
        }
    }
}

impl Settings {
    fn complexity(&self, expr: &CStr) -> i16 {
        expr.to_bytes().iter().fold(0i16, |cost, &op| {
            cost.wrapping_add(self.symbols[op as usize].weight)
        })
    }

    fn evaluation<'a>(
        &'a self,
        show: bool,
        outcome: &'a Outcome,
        symbols: &'a Symbols,
    ) -> Evaluation<'a> {
        // Parsing and any adjustment of the target have finished.
        let machine = &self.machine;
        let debug = &self.debug;
        let max_length = MAX_ELEN as usize;
        Evaluation {
            machine,
            stack: Stack::new(max_length, (debug[b'm' as usize] != 0).then_some(machine)),
            symbols,
            max_length,
            debug,
            trace: show || debug[b'N' as usize] != 0,
            multiply: self.explicit_multiply,
            nominal: self.nominal_digits,
            digits: self.usable_digits,
            atan: &outcome.atan,
            emit,
        }
    }

    pub(super) fn evaluate(&self) {
        let symbols = self.display();
        let outcome = Outcome::empty();
        let mut eval = self.evaluation(true, &outcome, &symbols);
        for expr in &self.expressions {
            eval.argument(expr, self.complexity(expr));
        }
    }

    unsafe fn print_index_value(
        &self,
        machine: &Machine,
        value: Raw,
        dx: f64,
        expr: &CStr,
        n: usize,
    ) {
        printf(
            c"%8zu %10s {%3d} = ".as_ptr(),
            n,
            expr.as_ptr(),
            i32::from(self.complexity(expr)),
        );
        machine.print_value(value, self.nominal_digits, true);
        if dx != 0. {
            printf(c", dx = %.*g".as_ptr(), self.usable_digits - 8, dx);
        }
        libc::putchar(10);
    }

    // Option errors occur before a search has been constructed.
    pub(super) fn print_end(&self, code: c_int) -> ! {
        self.summary(&Outcome::empty(), Search::default());
        std::process::exit(code)
    }

    fn summary(&self, outcome: &Outcome, state: Search) {
        let Search {
            lhs: l,
            rhs: r,
            total,
        } = state;
        let legend = (self.enable_output && self.out_expr_format <= 2).then(|| {
            let flags = outcome.atan.get();
            Legend {
                definitions: std::array::from_fn(|i| {
                    if outcome.needed[i].get() {
                        self.symbols[i].definition
                    } else {
                        None
                    }
                }),
                atan1: i32::from(flags & 1),
                atan2: i32::from(flags >> 1),
                radians: outcome.radians.get().into(),
                trig_units: outcome.units.get(),
            }
        });
        let stats =
            (self.enable_output && (l.inserted != 0 || r.inserted != 0)).then(|| SearchStats {
                complexity: [l.high.into(), r.high.into()],
                pruned: [l.pruned, r.pruned],
                generated: [l.generated, r.generated, total],
                seconds: self.start.elapsed().as_secs_f64(),
                retained: [l.inserted, r.inserted],
                memory_kib: outcome.reserved.get().div_ceil(1024) as i64,
                memory_bytes: outcome.reserved.get() as u64,
                verifications: outcome.verifications.get(),
                comparisons: outcome.comparisons.get(),
            });
        print_summary(
            outcome.exact.get() && self.restrict_subexpr < 6,
            self.debug[b's' as usize] != 0,
            legend.as_ref(),
            stats.as_ref(),
            emit,
        );
    }

    pub(super) fn search(&mut self, registry: &Registry) -> c_int {
        let Some((narrow, verifier)) = (unsafe { self.prepare() }) else {
            return 1;
        };
        let outcome = Outcome::empty();
        let mut state = Search::default();
        let memory_limit = if self.max_memory.is_nan() {
            usize::MAX
        } else {
            self.max_memory as usize
        };
        let result = self.passes(
            registry,
            verifier,
            narrow,
            memory_limit,
            &outcome,
            &mut state,
        );
        match result {
            Ok(()) | Err(Stop::Match) => (),
            Err(Stop::Memory) => {
                let reserved = outcome.reserved.get();
                let message = format!(
                    "(Stopping now because the next search allocation would exceed the {memory_limit}-byte limit, with {reserved} bytes reserved.)\n"
                );
                emit(message.as_bytes());
            }
            Err(Stop::Slow) => emit(b"Exiting now because memory has gotten very slow.\n"),
            Err(Stop::Allocation) => eprintln!("{}: Out of memory", self.program.to_string_lossy()),
        }
        self.summary(&outcome, state);
        i32::from(matches!(result, Err(Stop::Allocation)))
    }

    fn passes(
        &self,
        registry: &Registry,
        verifier: Verifier,
        narrow: bool,
        memory_limit: usize,
        outcome: &Outcome,
        state: &mut Search,
    ) -> Result<(), Stop> {
        // Each additional search level quadruples the expression budget.
        let level = 2.0 + self.level;
        let budget = if level >= -2.0 {
            2000.0 * 4.0_f64.powf(level)
        } else {
            2000.0
        };
        let symbols = &self.display();
        let monitor = self.debug[b'M' as usize] != 0;
        let counters = Counters::default();
        let mut memory = crate::timing::Monitor::default();
        let mut observe = |bytes, total| {
            memory.update(
                self.start,
                &counters,
                self.slowdown_ratio,
                self.min_memory,
                bytes,
                total,
            )
        };
        let mut reports = Promotion {
            state: outcome,
            memory_limit,
            monitor: monitor.then_some(&mut observe),
            symbols,
            debug: &self.debug,
            weights: std::array::from_fn(|i| self.symbols[i].weight),
            equals: symbols.infix[b'=' as usize],
            minimum: self.min_match_distance,
            maximum: self.initial_distance,
            best: self.initial_distance,
            max_matches: self.max_matches,
            restriction: self.restrict_subexpr.into(),
            exact_exit: self.exact_exit,
            zero_distance: self.max_match_distance == 0.,
            max_len: MAX_ELEN as usize,
            digits: self.usable_digits as usize,
            width: if self.relative_x {
                44
            } else if cfg!(feature = "double") {
                40
            } else {
                37
            },
            format: self.out_expr_format,
            multiply: self.explicit_multiply,
            refine: self.refinement,
            solve: self.solve_for_x,
            output: self.enable_output,
            relative: self.relative_x,
            wide: self.wide_output,
            favor_rhs: self.one_sided || self.solve_for_x,
            emit,
        };
        let alphabet = self.alphabet(registry);
        let trace = self.debug[b'y' as usize] != 0;
        if self.debug[b'z' as usize] != 0 {
            alphabet.print_weights();
        }
        if trace {
            unsafe {
                printf(
                    c"Will stop after generating searchmax=%g expressions\n".as_ptr(),
                    budget,
                );
            }
        }
        let eval = self.evaluation(false, outcome, symbols);
        let machine = eval.machine;
        let debug = eval.debug;
        let (min, max) = self.inputs.bounds();
        let names: Vec<_> = self.expressions.iter().map(|s| s.as_c_str()).collect();
        let checks = Checks {
            min,
            max,
            overflow: self.overflow,
            vanished: self.vanished_dx,
            restriction: self.restrict_subexpr,
            canon: self.canon_ops as i16,
            side: 0,
            debug,
            counters: monitor.then_some(&counters),
            names: &names,
            nominal: self.nominal_digits,
        };
        let mut stack = Stack::new(
            eval.max_length,
            (debug[b'm' as usize] != 0).then_some(machine),
        );
        if !cfg!(feature = "double") && reports.memory_limit == usize::MAX {
            stack.cache_powers();
        }
        let index = ExprIndex::new(
            machine.value_bytes(),
            reports.max_len,
            BLOCK_BYTES,
            memory_limit,
        );
        let index = index.ok_or(Stop::Memory)?;
        reports.reserve(index.reserved())?;
        let mut engine = Engine {
            checks,
            stack,
            index,
            matching: Matching::new(
                eval,
                reports,
                verifier,
                self.min_best_match,
                self.vanished_dx,
                !self.no_cv_simplify,
            ),
        };
        state.lhs.high = 1;
        state.rhs.high = 1;
        let exhausted = loop {
            let lhs = next_pass(state);
            let high = state.side(lhs).high;
            // Only completed passes contribute to the final totals.
            let pass = engine.generate(&alphabet, high, lhs)?;
            if trace {
                unsafe {
                    let side = if lhs { c"LHS" } else { c"RHS" };
                    printf(
                        c"finished %s from {%d} to {%d}: %g forms expanded, %g expressions.\n"
                            .as_ptr(),
                        side.as_ptr(),
                        i32::from(high),
                        i32::from(high),
                        pass.forms,
                        pass.generated,
                    );
                    if lhs {
                        libc::putchar(10);
                    }
                }
            }
            let status = finish_pass(
                state,
                lhs,
                pass,
                alphabet.max_complexity(),
                self.one_sided,
                budget,
            );
            if status == 2 && outcome.count.get() == 0 {
                search_exhausted(
                    state.lhs.high.into(),
                    state.rhs.high.into(),
                    MAX_ELEN.into(),
                    self.restricted_symbols.into(),
                    self.anagram.into(),
                    (self.derivative_margin == 0.).into(),
                    emit,
                );
            }
            if trace || self.debug[b'0' as usize] != 0 {
                unsafe {
                    printf(
                        c"gen_total %g (lhs %ld rhs %ld) searchmax %g gnm %ld\n".as_ptr(),
                        state.total,
                        state.lhs.inserted,
                        state.rhs.inserted,
                        budget,
                        outcome.count.get() as c_long,
                    );
                    let depth = engine
                        .index
                        .visit((self.debug[b'0' as usize] != 0).then_some(
                            |value, dx, expr: &CStr, n| {
                                self.print_index_value(machine, value, dx, expr, n)
                            },
                        ));
                    printf(
                        c"Current tree stats:\n       Nodes: %ld\n  Page depth: %u\n".as_ptr(),
                        state.lhs.inserted + state.rhs.inserted,
                        depth,
                    );
                }
            }
            if outcome.count.get() == 0 {
                let seconds = self.start.elapsed().as_secs_f64();
                if trace || (seconds > 2.0 && self.allow_slow_message) {
                    print_progress(state.total, seconds, emit);
                    unsafe {
                        libc::fflush(std::ptr::null_mut());
                    }
                }
            }
            if status != 0 {
                break status == 2;
            }
        };
        search_advice(
            self.level,
            trace.into(),
            (self.enable_output && !exhausted).into(),
            (outcome.count.get() != 0).into(),
            self.exact_exit.into(),
            narrow.into(),
            emit,
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parsed(args: &[&str]) -> Settings {
        let mut storage: Vec<_> = args
            .iter()
            .map(|arg| std::ffi::CString::new(*arg).unwrap().into_bytes_with_nul())
            .collect();
        let argv: Vec<_> = storage.iter_mut().map(|s| s.as_mut_ptr().cast()).collect();
        unsafe { crate::parse(&argv) }
    }

    #[test]
    fn consecutive_searches_own_their_options_and_results() {
        let restricted = parsed(&[
            "ries",
            "-p",
            "3.688",
            "-l-3",
            "-Sx2r",
            "--symbol-names",
            ":x:t",
        ]);
        let regular = parsed(&["ries", "-p", "3.688", "-l-3"]);
        for (mut settings, name, matches) in [(restricted, b"t", 0), (regular, b"x", 5)] {
            let registry = unsafe { settings.finish() };
            assert_eq!(settings.display().infix[b'x' as usize], name);
            settings.enable_output = false;
            let (narrow, verifier) = unsafe { settings.prepare() }.unwrap();
            let outcome = Outcome::empty();
            let mut state = Search::default();
            settings
                .passes(
                    &registry,
                    verifier,
                    narrow,
                    usize::MAX,
                    &outcome,
                    &mut state,
                )
                .unwrap();
            assert_eq!(outcome.count.get(), matches);
        }
    }

    #[test]
    fn an_empty_side_finishes_and_the_other_keeps_searching() {
        let mut s = Search::default();
        for (lhs, inserted, status) in [(1, 1, 0), (0, 0, 0), (0, 0, 0), (0, 0, 2)] {
            assert_eq!(next_pass(&mut s), lhs != 0);
            assert_eq!(
                finish_pass(
                    &mut s,
                    lhs != 0,
                    Pass {
                        inserted,
                        generated: 1.0,
                        ..Pass::default()
                    },
                    3,
                    true,
                    100.0
                ),
                status
            );
        }
        assert_eq!(s.total, 4.0);
    }
}
