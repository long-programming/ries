//! Next-symbol selection for a single postfix stack effect.
const MAX_WEIGHT: usize = 100; // MAX_SYMBOL_WEIGHT in select.h

#[repr(C)]
pub struct SymbolFilter {
    // through[w + 1] contains all symbols of weight at most w (0..=100).
    through: [u32; MAX_WEIGHT + 2],
    excluded: [u32; 32],
    all: u32,
    x: u32,
}

#[repr(C)]
pub struct Selection {
    eligible: u32,
    heavy: u32,
    light: u32,
    forbidden: u32,
}

#[no_mangle]
pub extern "C" fn ries_filter_add(
    group: &mut SymbolFilter,
    bit: u32,
    symbol: u8,
    weight: i16,
    mut rules: u32,
) {
    for mask in &mut group.through[weight as usize + 1..] {
        *mask |= bit;
    }
    while rules != 0 {
        group.excluded[rules.trailing_zeros() as usize] |= bit;
        rules &= rules - 1;
    }
    group.all |= bit;
    if symbol == b'x' {
        group.x |= bit;
    }
}

#[no_mangle]
pub extern "C" fn ries_select(
    group: &SymbolFilter,
    low: i32,
    high: i32,
    mut attrs: u32,
    exhausted: u32,
    first_lhs: i32,
) -> Selection {
    let through = |i: i32| group.through[i.clamp(0, MAX_WEIGHT as i32 + 1) as usize];
    let light = through(low);
    let heavy = !through(high.saturating_add(1));
    let mut forbidden = 0;
    while attrs != 0 {
        forbidden |= group.excluded[attrs.trailing_zeros() as usize];
        attrs &= attrs - 1;
    }
    let allowed = if first_lhs != 0 { group.x } else { group.all };
    Selection {
        eligible: allowed & !(light | heavy | forbidden | exhausted),
        heavy,
        light,
        forbidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_agree_with_individual_symbol_checks() {
        let mut group = SymbolFilter {
            through: [0; MAX_WEIGHT + 2],
            excluded: [0; 32],
            all: 0,
            x: 0,
        };
        // Include tied weights, both endpoints and the highest symbol and rule bits.
        let symbols = [
            (1, b'1', 0, 1),
            (2, b'x', 10, 2),
            (4, b'2', 10, 3),
            (1 << 31, b'p', 100, 1 << 31),
        ];
        for (bit, symbol, weight, rules) in symbols {
            ries_filter_add(&mut group, bit, symbol, weight, rules);
        }
        let bounds = [-1, 0, 1, 9, 10, 11, 99, 100, 101];
        for low in bounds {
            for high in bounds {
                for attrs in [0, 1, 2, 3, 1 << 31] {
                    for (exhausted, first_lhs) in [(0, 0), (2, 0), (0, 1), (2, 1)] {
                        let got = ries_select(&group, low, high, attrs, exhausted, first_lhs);
                        let mut eligible = 0;
                        for (bit, symbol, weight, rules) in symbols {
                            let w = i32::from(weight);
                            assert_eq!(got.heavy & bit != 0, w > high);
                            assert_eq!(got.light & bit != 0, w < low);
                            assert_eq!(got.forbidden & bit != 0, attrs & rules != 0);
                            if (low..=high).contains(&w)
                                && attrs & rules == 0
                                && exhausted & bit == 0
                                && (first_lhs == 0 || symbol == b'x')
                            {
                                eligible |= bit;
                            }
                        }
                        assert_eq!(got.eligible, eligible);
                    }
                }
            }
        }
    }
}
