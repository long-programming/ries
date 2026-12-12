//! Next-symbol selection for a single postfix stack effect.
const MAX_WEIGHT: usize = 100;

#[derive(Clone, Copy, Default)]
pub(super) struct Op {
    pub sym: u8,
    pub weight: i16,
    pub limit: i16,
    pub rules: u32,
}

pub(super) struct SymbolFilter {
    // through[w + 1] contains all symbols of weight at most w (0..=100).
    through: [u32; MAX_WEIGHT + 2],
    excluded: [u32; 32],
    pub(super) all: u32,
    x: u32,
    pub(super) disabled: u32,
    pub(super) ops: [Op; 32],
}

pub(super) struct Selection {
    pub(super) eligible: u32,
    pub(super) heavy: u32,
    pub(super) light: u32,
    pub(super) forbidden: u32,
}

pub struct Alphabet {
    pub(super) filters: [SymbolFilter; 3],
    pub(super) limits: [i16; 256],
    pub(super) limit: i16,
    pub(super) weight: [[i16; 2]; 3],
}

impl Alphabet {
    /// A symbol's bit position preserves its registration order during a search.
    pub fn new(
        groups: &[Vec<(u8, i16)>; 3],
        limits: [i16; 256],
        limit: i16,
        masks: &[u32; 256],
    ) -> Self {
        let mut filters = std::array::from_fn(|_| SymbolFilter {
            through: [0; MAX_WEIGHT + 2],
            excluded: [0; 32],
            all: 0,
            x: 0,
            disabled: 0,
            ops: [Op::default(); 32],
        });
        let mut weight = [[MAX_WEIGHT as i16, 0]; 3];
        for (kind, group) in groups.iter().enumerate() {
            for (i, &(op, w)) in group.iter().enumerate() {
                let bit = 1u32
                    .checked_shl(i as u32)
                    .expect("a stack effect supports at most 32 symbols");
                add(
                    &mut filters[kind],
                    bit,
                    op,
                    w,
                    limits[op as usize],
                    masks[op as usize],
                );
                weight[kind][0] = weight[kind][0].min(w);
                weight[kind][1] = weight[kind][1].max(w);
            }
        }
        Self {
            filters,
            weight,
            limits,
            limit,
        }
    }

    // The heaviest form is a unary chain or as many binary operators as
    // fit with one unary operator for an even expression length.
    pub fn max_complexity(&self) -> i16 {
        let [a, b, c] = self.weight.map(|w| i32::from(w[1]));
        let n = i32::from(self.limit) - 1;
        (a + n / 2 * (a + c) + n % 2 * b).max(a + n * b) as i16
    }

    pub fn print_weights(&self) {
        unsafe {
            libc::puts(c"Symbol weight ranges:\n seft  num  minw  maxw".as_ptr());
            for (i, [lo, hi]) in self.weight.iter().enumerate() {
                libc::printf(
                    c"   %c   %3d   %3d   %3d\n".as_ptr(),
                    i32::from(b'a') + i as i32,
                    self.filters[i].all.count_ones() as i32,
                    i32::from(*lo),
                    i32::from(*hi),
                );
            }
        }
    }
}

fn add(group: &mut SymbolFilter, bit: u32, symbol: u8, weight: i16, limit: i16, mut rules: u32) {
    group.ops[bit.trailing_zeros() as usize] = Op {
        sym: symbol,
        weight,
        limit,
        rules,
    };
    if limit <= 0 {
        group.disabled |= bit;
    }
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

pub(super) fn select(
    group: &SymbolFilter,
    low: i32,
    high: i32,
    mut attrs: u32,
    exhausted: u32,
    first_lhs: bool,
) -> Selection {
    let through = |i: i32| group.through[i.clamp(0, MAX_WEIGHT as i32 + 1) as usize];
    let light = through(low);
    let heavy = !through(high.saturating_add(1));
    let mut forbidden = 0;
    while attrs != 0 {
        forbidden |= group.excluded[attrs.trailing_zeros() as usize];
        attrs &= attrs - 1;
    }
    let allowed = if first_lhs { group.x } else { group.all };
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
    fn registered_weights_bound_both_even_and_odd_length_forms() {
        for (limit, unary, expected) in [(5, 2, 54), (6, 2, 56), (6, 20, 110)] {
            let forms = [
                vec![(b'x', 7), (b'1', 10)],
                vec![(b'r', unary)],
                vec![(b'+', 12)],
            ];
            let alphabet = Alphabet::new(&forms, [limit; 256], limit, &[0; 256]);
            assert_eq!(alphabet.max_complexity(), expected);
            assert_eq!(alphabet.weight[0], [7, 10]);
        }
    }

    #[test]
    fn masks_agree_with_individual_symbol_checks() {
        let [mut group, _, _] = Alphabet::new(&Default::default(), [0; 256], 21, &[0; 256]).filters;
        // Include tied weights, both endpoints and the highest symbol and rule bits.
        let symbols = [
            (1, b'1', 0, 1),
            (2, b'x', 10, 2),
            (4, b'2', 10, 3),
            (1 << 31, b'p', 100, 1 << 31),
        ];
        for (bit, symbol, weight, rules) in symbols {
            add(&mut group, bit, symbol, weight, 21, rules);
        }
        let bounds = [-1, 0, 1, 9, 10, 11, 99, 100, 101];
        for low in bounds {
            for high in bounds {
                for attrs in [0, 1, 2, 3, 1 << 31] {
                    for (exhausted, first_lhs) in [(0, false), (2, false), (0, true), (2, true)] {
                        let got = select(&group, low, high, attrs, exhausted, first_lhs);
                        let mut eligible = 0;
                        for (bit, symbol, weight, rules) in symbols {
                            let w = i32::from(weight);
                            assert_eq!(got.heavy & bit != 0, w > high);
                            assert_eq!(got.light & bit != 0, w < low);
                            assert_eq!(got.forbidden & bit != 0, attrs & rules != 0);
                            if (low..=high).contains(&w)
                                && attrs & rules == 0
                                && exhausted & bit == 0
                                && (!first_lhs || symbol == b'x')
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
