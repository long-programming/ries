//! Balance the two sides by retained values, then stop at the configured work budget.
use crate::{settings::*, timing::ries_elapsed};
use libc::{c_char, c_int, c_long, printf};
use ries_verify::{print_progress, search_advice, search_exhausted};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Side {
    high: i16,
    done: i16,
    inserted: c_long,
    generated: f64,
    pruned: f64,
}

#[repr(C)]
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

#[repr(C)]
#[derive(Default)]
struct Pass {
    forms: f64,
    generated: f64,
    pruned: f64,
    inserted: c_long,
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

#[repr(C)]
#[derive(Default)]
struct Options {
    max_len: c_int,
    anagram: c_int,
    default_margin: c_int,
    narrow: c_int,
    trace: c_int,
    dump: c_int,
}

extern "C" {
    #[link_name = "search"]
    static mut SNAPSHOT: Search;
    static mut g_num_matches: f64;
    static mut g_exhaust_cpx: i16;
    fn ries_prepare_search(options: &mut Options, budget: f64, target: *const c_char);
    fn ries_generate_pass(weight: i16, lhs: i16) -> Pass;
    fn bt_stats();
    fn write_output(text: *const u8, size: usize);
}

pub(crate) extern "C" fn emit(text: *const u8, size: usize) {
    unsafe { write_output(text, size) }
}

pub(super) unsafe fn run(program: *const c_char) -> c_int {
    // Each additional search level quadruples the expression budget.
    let level = 2.0 + g_levadj;
    let budget = if level >= -2.0 {
        2000.0 * 4.0_f64.powf(level)
    } else {
        2000.0
    };
    let mut options = Options::default();
    let Some(digits) = crate::target::prepare(program) else {
        return 1;
    };
    ries_prepare_search(&mut options, budget, digits.as_ptr());
    let mut state = Search::default();
    state.lhs.high = 1;
    state.rhs.high = 1;
    let exhausted = loop {
        let lhs = next_pass(&mut state);
        let high = state.side(lhs).high;
        // A match or allocation limit can print the partial summary inside this pass.
        SNAPSHOT = state;
        let pass = ries_generate_pass(high, lhs.into());
        if options.trace != 0 {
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
            g_exhaust_cpx,
            g_one_sided != 0,
            budget,
        );
        SNAPSHOT = state;
        if status == 2 && g_num_matches == 0.0 {
            search_exhausted(
                state.lhs.high.into(),
                state.rhs.high.into(),
                options.max_len,
                NOS_options,
                options.anagram,
                options.default_margin,
                emit,
            );
        }
        if options.trace != 0 || options.dump != 0 {
            printf(
                c"gen_total %g (lhs %ld rhs %ld) searchmax %g gnm %ld\n".as_ptr(),
                state.total,
                state.lhs.inserted,
                state.rhs.inserted,
                budget,
                g_num_matches as c_long,
            );
            bt_stats();
        }
        if g_num_matches == 0.0 {
            let seconds = ries_elapsed();
            if options.trace != 0 || (seconds > 2.0 && g_allow_slow_message != 0) {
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
        options.trace,
        (g_enable_output != 0 && !exhausted).into(),
        (g_num_matches != 0.0).into(),
        g_exact_exit,
        options.narrow,
        emit,
    );
    crate::print_end(0)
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
