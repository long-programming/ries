//! Balance the two sides by retained values, then stop at the configured work budget.
#![forbid(unsafe_code)]
use crate::{diag, emit, number, short};
use crate::{print_progress, search_advice, search_exhausted, Engine, Pass};
use crate::{print_summary, Legend, Outcome, Promotion, SearchStats};
use crate::{settings::*, symbols::Registry};
use crate::{Checks, Evaluation, Machine, Matching, Raw, Stack};
use crate::{Counters, ExprIndex, Stop, Symbols, Verifier};
use crate::{Match, SearchError, StopReason};
use libc::c_long;
use std::ffi::CStr;

pub enum Destination<'a> {
    Console(&'a CStr),
    Collect,
}

pub struct Run {
    pub matches: Vec<Match>,
    pub stats: SearchStats,
    pub stop_reason: StopReason,
}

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
    threads_used: usize,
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

    pub fn evaluate(&self) {
        let symbols = self.display();
        let outcome = Outcome::empty();
        let mut eval = self.evaluation(true, &outcome, &symbols);
        for expr in &self.expressions {
            eval.argument(expr, self.complexity(expr));
        }
    }

    fn print_index_value(&self, machine: &Machine, value: Raw, dx: f64, expr: &CStr, n: usize) {
        diag(format!(
            "{n:8} {:>10} {{{:3}}} = ",
            expr.to_string_lossy(),
            self.complexity(expr)
        ));
        machine.print_value(value, self.nominal_digits, true);
        if dx != 0. {
            diag(format!(", dx = {}", number(dx, self.usable_digits - 8)));
        }
        diag("\n");
    }

    pub fn empty_summary(&self) {
        self.summary(&Outcome::empty(), Search::default(), true);
    }

    fn summary(&self, outcome: &Outcome, state: Search, console: bool) -> SearchStats {
        let Search {
            lhs: l,
            rhs: r,
            total,
            threads_used,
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
        let stats = SearchStats {
            threads_used,
            complexity: [l.high.into(), r.high.into()],
            pruned: [l.pruned, r.pruned],
            generated: [l.generated, r.generated, total],
            seconds: self.start.elapsed().as_secs_f64(),
            retained: [l.inserted, r.inserted],
            memory_kib: outcome.reserved.get().div_ceil(1024) as i64,
            memory_bytes: outcome.reserved.get() as u64,
            verifications: outcome.verifications.get(),
            comparisons: outcome.comparisons.get(),
        };
        if console {
            if !self.machine.extras.is_empty() && self.enable_output {
                emit(b"\n  Catalog matches use finite decimals. Residuals exclude source uncertainty.\n");
            }
            print_summary(
                outcome.exact.get() && self.restrict_subexpr < 6 && self.machine.extras.is_empty(),
                self.debug[b's' as usize] != 0,
                legend.as_ref(),
                (self.enable_output && (l.inserted != 0 || r.inserted != 0)).then_some(&stats),
                emit,
            );
        }
        stats
    }

    pub fn run(&mut self, registry: &Registry, dest: Destination) -> Result<Run, SearchError> {
        let program = match dest {
            Destination::Console(name) => Some(name),
            Destination::Collect => {
                self.enable_output = false;
                None
            }
        };
        let (narrow, verifier) = self.prepare(program)?;
        let mut matches = Vec::new();
        let outcome = Outcome::empty();
        let mut state = Search::default();
        let memory_limit = self.max_memory;
        let console = program.is_some();
        let result = self.passes(
            registry,
            verifier,
            narrow,
            &outcome,
            &mut state,
            (!console).then_some(&mut matches),
        );
        let reason = match result {
            Ok(reason) | Err(Stop::Match(reason)) => Ok(reason),
            Err(Stop::Memory) => {
                if console {
                    let reserved = outcome.reserved.get();
                    diag(format!("(Stopping now because the next search allocation would exceed the {memory_limit}-byte limit, with {reserved} bytes reserved.)\n"));
                }
                Ok(StopReason::MemoryLimit)
            }
            Err(Stop::Slow) => {
                if console {
                    diag("Exiting now because memory has gotten very slow.\n");
                }
                Ok(StopReason::SlowMemory)
            }
            Err(Stop::WorkerUnavailable) => Err(SearchError::WorkerUnavailable),
            Err(Stop::Allocation) => Err(SearchError::Allocation),
        };
        let stats = self.summary(&outcome, state, console);
        Ok(Run {
            matches,
            stats,
            stop_reason: reason?,
        })
    }

    pub(crate) fn checks<'a>(&'a self, names: &'a [&'a CStr]) -> Checks<'a> {
        let (min, max) = self.inputs.bounds();
        Checks {
            min,
            max,
            overflow: self.overflow,
            vanished: self.vanished_dx,
            restriction: self.restrict_subexpr,
            canon: self.canon_ops as i16,
            side: 0,
            debug: &self.debug,
            names,
            nominal: self.nominal_digits,
        }
    }

    fn passes(
        &self,
        registry: &Registry,
        verifier: Verifier,
        narrow: bool,
        outcome: &Outcome,
        state: &mut Search,
        collect: Option<&mut Vec<Match>>,
    ) -> Result<StopReason, Stop> {
        let console = collect.is_none();
        // Each additional search level quadruples the expression budget.
        let memory_limit = self.max_memory;
        let budget = if self.level >= -4.0 {
            self.budget()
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
            collect,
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
            } else if self.machine.mantissa_bits() == 53 {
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
            diag(format!(
                "Will stop after generating searchmax={} expressions\n",
                short(budget)
            ));
        }
        let eval = self.evaluation(false, outcome, symbols);
        let machine = eval.machine;
        let debug = eval.debug;
        let names: Vec<_> = self.expressions.iter().map(|s| s.as_c_str()).collect();
        let checks = self.checks(&names);
        let mut stack = Stack::new(
            eval.max_length,
            (debug[b'm' as usize] != 0).then_some(machine),
        );
        if self.machine.mantissa_bits() != 53 && reports.memory_limit == usize::MAX {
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
        // Diagnostics and named expression searches observe the live walk.
        let threads = if debug.iter().any(|&flag| flag != 0) || !names.is_empty() {
            1
        } else {
            self.threads
        };
        let mut engine = Engine {
            counters: monitor.then_some(&counters),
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
        #[cfg(feature = "bench-index")]
        {
            engine.index.timings.enabled = console;
        }
        state.lhs.high = 1;
        state.rhs.high = 1;
        let exhausted = loop {
            let lhs = next_pass(state);
            let high = state.side(lhs).high;
            // Only completed passes contribute to the final totals.
            // Amortize thread startup over the larger passes.
            let active = threads.min(1 + state.total as usize / 4096);
            state.threads_used = active;
            let pass = engine.generate(&alphabet, high, lhs, active)?;
            if trace {
                let side = if lhs { "LHS" } else { "RHS" };
                diag(format!("finished {side} from {{{high}}} to {{{high}}}: {} forms expanded, {} expressions.\n",short(pass.forms),short(pass.generated)));
                if lhs {
                    diag("\n");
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
            if console && status == 2 && outcome.count.get() == 0 {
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
                diag(format!(
                    "gen_total {} (lhs {} rhs {}) searchmax {} gnm {}\n",
                    short(state.total),
                    state.lhs.inserted,
                    state.rhs.inserted,
                    short(budget),
                    outcome.count.get() as c_long
                ));
                let depth = engine
                    .index
                    .visit((self.debug[b'0' as usize] != 0).then_some(
                        |value, dx, expr: &CStr, n| {
                            self.print_index_value(machine, value, dx, expr, n)
                        },
                    ));
                diag(format!(
                    "Current tree stats:\n       Nodes: {}\n  Page depth: {depth}\n",
                    state.lhs.inserted + state.rhs.inserted
                ));
            }
            if console && outcome.count.get() == 0 {
                let seconds = self.start.elapsed().as_secs_f64();
                if trace || (seconds > 2.0 && self.allow_slow_message) {
                    print_progress(state.total, seconds, emit);
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                }
            }
            if status != 0 {
                break status == 2;
            }
        };
        if console {
            search_advice(
                self.level,
                trace.into(),
                (self.enable_output && !exhausted).into(),
                (outcome.count.get() != 0).into(),
                self.exact_exit.into(),
                narrow.into(),
                emit,
            );
        }
        Ok(if exhausted {
            StopReason::Exhausted
        } else {
            StopReason::WorkLimit
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
