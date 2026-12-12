//! Balance the two sides by retained values, then stop at the configured work budget.
use crate::{
    settings::*,
    symbols::{display_symbols, sym_attrs},
    timing::ries_elapsed,
};
use libc::{c_char, c_int, c_long, printf};
use ries_verify::{print_progress, search_advice, search_exhausted, Engine, Pass};
use ries_verify::{print_summary, Legend, Outcome, Promotion, SearchStats};
use ries_verify::{Checks, Evaluation, Machine, Matching, Raw, Stack};
use ries_verify::{Counters, ExprIndex, Stop};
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

unsafe fn complexity(expr: &CStr) -> i16 {
    expr.to_bytes().iter().fold(0i16, |cost, &op| {
        cost.wrapping_add(sym_attrs[op as usize].weight)
    })
}

unsafe fn evaluation(show: bool, outcome: &Outcome) -> Evaluation<'_> {
    // Parsing and any adjustment of the target have finished.
    let machine = &*std::ptr::addr_of!(crate::options::MACHINE);
    let debug = &*std::ptr::addr_of!(debug_flags);
    let max_length = MAX_ELEN as usize;
    Evaluation {
        machine,
        stack: Stack::new(max_length, (debug[b'm' as usize] != 0).then_some(machine)),
        symbols: &*std::ptr::addr_of!(display_symbols),
        max_length,
        debug,
        trace: show || debug[b'N' as usize] != 0,
        multiply: g_explicit_multiply != 0,
        nominal: k_nominal_digits,
        digits: k_usable_digits,
        atan: &outcome.atan,
        emit,
    }
}

pub(super) unsafe fn evaluate() {
    let outcome = Outcome::empty();
    let mut eval = evaluation(true, &outcome);
    for &arg in &g_find_expr[..g_num_find_expr as usize] {
        let expr = CStr::from_ptr(arg.cast());
        eval.argument(expr, complexity(expr));
    }
}

unsafe fn print_index_value(machine: &Machine, value: Raw, dx: f64, expr: &CStr, n: usize) {
    printf(
        c"%8zu %10s {%3d} = ".as_ptr(),
        n,
        expr.as_ptr(),
        i32::from(complexity(expr)),
    );
    machine.print_value(value, k_nominal_digits, true);
    if dx != 0. {
        printf(c", dx = %.*g".as_ptr(), k_usable_digits - 8, dx);
    }
    libc::putchar(10);
}

// Option errors occur before a search has been constructed.
pub(super) unsafe fn print_end(code: c_int) -> ! {
    summary(&Outcome::empty(), Search::default());
    std::process::exit(code)
}

unsafe fn summary(outcome: &Outcome, state: Search) {
    let Search {
        lhs: l,
        rhs: r,
        total,
    } = state;
    let legend = (g_enable_output != 0 && out_expr_format <= 2).then(|| {
        let flags = outcome.atan.get();
        Legend {
            definitions: std::array::from_fn(|i| {
                if outcome.needed[i].get() {
                    sym_attrs[i].definition
                } else {
                    std::ptr::null()
                }
            }),
            atan1: i32::from(flags & 1),
            atan2: i32::from(flags >> 1),
            radians: outcome.radians.get().into(),
            trig_units: outcome.units.get(),
        }
    });
    let stats =
        (g_enable_output != 0 && (l.inserted != 0 || r.inserted != 0)).then(|| SearchStats {
            complexity: [l.high.into(), r.high.into()],
            pruned: [l.pruned, r.pruned],
            generated: [l.generated, r.generated, total],
            seconds: ries_elapsed(),
            retained: [l.inserted, r.inserted],
            memory_kib: outcome.reserved.get().div_ceil(1024) as i64,
            memory_bytes: outcome.reserved.get() as u64,
            verifications: outcome.verifications.get(),
            comparisons: outcome.comparisons.get(),
        });
    print_summary(
        outcome.exact.get() && g_restrict_subexpr < 6,
        debug_flags[b's' as usize] != 0,
        legend.as_ref(),
        stats.as_ref(),
        emit,
    );
}

pub(super) unsafe fn run(program: *const c_char) -> c_int {
    // Each additional search level quadruples the expression budget.
    let level = 2.0 + g_levadj;
    let budget = if level >= -2.0 {
        2000.0 * 4.0_f64.powf(level)
    } else {
        2000.0
    };
    let Some((narrow, verifier)) = crate::target::prepare(program) else {
        return 1;
    };
    let outcome = Outcome::empty();
    let mut state = Search::default();
    let memory_limit = if g_max_memory.is_nan() {
        usize::MAX
    } else {
        g_max_memory as usize
    };
    let monitor = debug_flags[b'M' as usize] != 0;
    let counters = Counters::default();
    let mut memory = crate::timing::Monitor::default();
    let mut observe =
        |bytes, total| memory.update(&counters, g_mem_bad_ratio, g_min_memory, bytes, total);
    let symbols = &*std::ptr::addr_of!(display_symbols);
    let mut reports = Promotion {
        state: &outcome,
        memory_limit,
        monitor: monitor.then_some(&mut observe),
        symbols,
        debug: &*std::ptr::addr_of!(debug_flags),
        weights: std::array::from_fn(|i| sym_attrs[i].weight),
        equals: CStr::from_ptr(symbols.infix[b'=' as usize]).to_bytes(),
        minimum: g_min_matchsize,
        maximum: g_init_match_dist,
        best: g_init_match_dist,
        max_matches: g_max_matches,
        restriction: g_restrict_subexpr.into(),
        exact_exit: g_exact_exit != 0,
        zero_distance: k_max_match_dist == 0.,
        max_len: MAX_ELEN as usize,
        digits: k_usable_digits as usize,
        width: if g_relative_x != 0 {
            44
        } else if cfg!(feature = "double") {
            40
        } else {
            37
        },
        format: out_expr_format,
        multiply: g_explicit_multiply != 0,
        refine: g_refinement != 0,
        solve: g_solve_for_x != 0,
        output: g_enable_output != 0,
        relative: g_relative_x != 0,
        wide: g_wide_output != 0,
        favor_rhs: g_one_sided != 0 || g_solve_for_x != 0,
        emit,
    };
    let alphabet = crate::symbols::alphabet();
    let trace = debug_flags[b'y' as usize] != 0;
    if debug_flags[b'z' as usize] != 0 {
        alphabet.print_weights();
    }
    if trace {
        printf(
            c"Will stop after generating searchmax=%g expressions\n".as_ptr(),
            budget,
        );
    }
    let eval = evaluation(false, &outcome);
    let machine = eval.machine;
    let debug = eval.debug;
    let (min, max) = (*std::ptr::addr_of!(crate::options::INPUTS)).bounds();
    let names: Vec<_> = g_find_expr[..g_num_find_expr as usize]
        .iter()
        .map(|p| CStr::from_ptr(p.cast()))
        .collect();
    let checks = Checks {
        min,
        max,
        overflow: p_ovr,
        vanished: k_vanished_dx,
        restriction: g_restrict_subexpr,
        canon: g_canon_ops as i16,
        side: 0,
        debug,
        counters: monitor.then_some(&counters),
        names: &names,
        nominal: k_nominal_digits,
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
    let result = (|| {
        let index = index.ok_or(Stop::Memory)?;
        reports.reserve(index.reserved())?;
        let mut engine = Engine {
            checks,
            machine,
            stack,
            index,
            matching: Matching::new(
                eval,
                reports,
                verifier,
                k_min_best_match,
                k_vanished_dx,
                g_no_cv_simplify == 0,
            ),
        };
        state.lhs.high = 1;
        state.rhs.high = 1;
        let exhausted = loop {
            let lhs = next_pass(&mut state);
            let high = state.side(lhs).high;
            // Only completed passes contribute to the final totals.
            let pass = engine.generate(&alphabet, high, lhs)?;
            if trace {
                let side = if lhs { c"LHS" } else { c"RHS" };
                printf(
                    c"finished %s from {%d} to {%d}: %g forms expanded, %g expressions.\n".as_ptr(),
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
            let status = finish_pass(
                &mut state,
                lhs,
                pass,
                alphabet.max_complexity(),
                g_one_sided != 0,
                budget,
            );
            if status == 2 && outcome.count.get() == 0 {
                search_exhausted(
                    state.lhs.high.into(),
                    state.rhs.high.into(),
                    MAX_ELEN.into(),
                    NOS_options,
                    g_anagram,
                    (k_derivative_margin == 0.).into(),
                    emit,
                );
            }
            if trace || debug_flags[b'0' as usize] != 0 {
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
                    .visit((debug_flags[b'0' as usize] != 0).then_some(
                        |value, dx, expr: &CStr, n| print_index_value(machine, value, dx, expr, n),
                    ));
                printf(
                    c"Current tree stats:\n       Nodes: %ld\n  Page depth: %u\n".as_ptr(),
                    state.lhs.inserted + state.rhs.inserted,
                    depth,
                );
            }
            if outcome.count.get() == 0 {
                let seconds = ries_elapsed();
                if trace || (seconds > 2.0 && g_allow_slow_message != 0) {
                    print_progress(state.total, seconds, emit);
                    libc::fflush(std::ptr::null_mut());
                }
            }
            if status != 0 {
                break status == 2;
            }
        };
        search_advice(
            g_levadj,
            trace.into(),
            (g_enable_output != 0 && !exhausted).into(),
            (outcome.count.get() != 0).into(),
            g_exact_exit,
            narrow.into(),
            emit,
        );
        Ok(())
    })();
    let mut code = 0;
    match result {
        Ok(()) | Err(Stop::Match) => (),
        Err(Stop::Memory) => emit(format!("(Stopping now because the next search allocation would exceed the {memory_limit}-byte limit, with {} bytes reserved.)\n", outcome.reserved.get()).as_bytes()),
        Err(Stop::Slow) => emit(b"Exiting now because memory has gotten very slow.\n"),
        Err(Stop::Allocation) => {
            eprintln!("{}: Out of memory", CStr::from_ptr(program).to_string_lossy());
            code=1;
        }
    }
    summary(&outcome, state);
    code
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
