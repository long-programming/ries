//! Balance the two sides by retained values, then stop at the configured work budget.
use std::ffi::c_long;

#[repr(C)]
#[derive(Default)]
pub struct Side {
    high: i16,
    done: i16,
    inserted: c_long,
    generated: f64,
    pruned: f64,
}

#[repr(C)]
#[derive(Default)]
pub struct Search {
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

#[no_mangle]
pub extern "C" fn ries_next_pass(search: &mut Search, step: i16) -> i32 {
    let lhs = search.lhs.done == 0
        && (search.rhs.done != 0 || search.lhs.inserted <= search.rhs.inserted);
    let side = search.side(lhs);
    side.high = side.high.saturating_add(step);
    i32::from(lhs)
}

#[no_mangle]
pub extern "C" fn ries_finish_pass(
    search: &mut Search,
    lhs: i32,
    inserted: c_long,
    generated: f64,
    pruned: f64,
    max_complexity: i16,
    one_sided: i32,
    budget: f64,
) -> i32 {
    let side = search.side(lhs != 0);
    side.inserted += inserted;
    side.generated += generated;
    side.pruned += pruned;
    side.done =
        i16::from(side.high >= max_complexity || (lhs != 0 && one_sided != 0 && side.inserted > 0));
    search.total += generated;
    if search.lhs.done != 0 && search.rhs.done != 0 {
        2 // Alphabet exhausted on both sides.
    } else {
        i32::from(search.total >= budget || search.lhs.pruned + search.rhs.pruned >= budget * 15.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_empty_side_finishes_and_the_other_keeps_searching() {
        let mut s = Search::default();
        for (lhs, inserted, status) in [(1, 1, 0), (0, 0, 0), (0, 0, 0), (0, 0, 2)] {
            assert_eq!(ries_next_pass(&mut s, 1), lhs);
            assert_eq!(
                ries_finish_pass(&mut s, lhs, inserted, 1.0, 0.0, 3, 1, 100.0),
                status
            );
        }
        assert_eq!(s.total, 4.0);
    }
}
