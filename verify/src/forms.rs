//! Enumerate viable postfix stack-effect sequences in registration order.
use std::ffi::{c_char, c_int, CStr};

#[repr(C)]
pub struct Config {
    low: i16,
    high: i16,
    using_x: i16,
    min_symbol: i16,
    limit: i16,
    weight: [[i16; 2]; 3],
    unary: u8,
    binary: u8,
    trace: u8,
}

type Visit = extern "C" fn(&Config, *const u8, *const i16, i16, i16, i16);

struct Generator<'a> {
    cfg: &'a Config,
    symbols: Vec<u8>,
    heights: Vec<i16>,
    arg1: Vec<i16>,
    visit: Visit,
}

impl Generator<'_> {
    fn trace(&self, message: &CStr, len: usize) {
        if self.cfg.trace != 0 {
            unsafe extern "C" {
                fn printf(format: *const c_char, ...) -> c_int;
            }
            // Every caller supplies a literal with one bounded string conversion.
            unsafe { printf(message.as_ptr(), len as c_int, self.symbols.as_ptr()) };
        }
    }

    fn walk(&mut self, pos: usize, stack: i16, low: i16, high: i16) -> f64 {
        self.trace(c"gf_1 [%.*s)\n", pos);
        let mut count = 0.0;
        let len = pos + 1;
        for kind in 0..3 {
            if (kind == 1 && self.cfg.unary == 0) || (kind == 2 && self.cfg.binary == 0) {
                continue;
            }
            self.symbols[pos] = b'a' + kind as u8;
            let height = stack + 1 - kind as i16;
            let min = low.wrapping_add(self.cfg.weight[kind][0]);
            let max = high.wrapping_add(self.cfg.weight[kind][1]);
            let prune = if height < 1 {
                Some(c"gf_1 prune [%.*s) stack would underflow\n")
            } else if i32::from(min) + i32::from(self.cfg.min_symbol) > i32::from(self.cfg.high) {
                Some(c"gf_1 prune [%.*s) complexity\n")
            } else if len + height as usize > self.cfg.limit as usize + 1 {
                Some(c"gf_1 prune [%.*s) stack too high\n")
            } else {
                None
            };
            if let Some(reason) = prune {
                self.trace(reason, len);
            }
            self.heights[pos] = height;
            self.arg1[pos] = if kind == 2 {
                self.heights[..pos.saturating_sub(1)]
                    .iter()
                    .rposition(|&h| h == height)
                    .map_or(-1, |i| i as i16)
            } else {
                -1
            };
            if height == 1 {
                if min > self.cfg.high {
                    self.trace(c"gf_1 [%.*s] min weight too big for expressions\n", len);
                } else if max < self.cfg.low {
                    self.trace(c"gf_1 [%.*s] max weight too small for expressions\n", len);
                } else {
                    self.trace(c"gf_1 generating expressions on form [%.*s]\n", len);
                    self.symbols[len] = 0;
                    (self.visit)(
                        self.cfg,
                        self.symbols.as_ptr(),
                        self.arg1.as_ptr(),
                        len as i16,
                        min,
                        max,
                    );
                    count += 1.0;
                }
            }
            if prune.is_none() && len < self.cfg.limit as usize {
                count += self.walk(len, height, min, max);
            }
        }
        count
    }
}

#[no_mangle]
pub extern "C" fn ries_forms(cfg: &Config, visit: Visit) -> f64 {
    let limit = cfg.limit.max(0) as usize;
    if limit == 0 {
        return 0.0;
    }
    Generator {
        cfg,
        symbols: vec![0; limit + 1],
        heights: vec![0; limit],
        arg1: vec![-1; limit],
        visit,
    }
    .walk(0, 0, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static FORMS: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
    }

    extern "C" fn collect(
        _: &Config,
        shape: *const u8,
        arg1: *const i16,
        len: i16,
        _: i16,
        _: i16,
    ) {
        // The visitor borrows len symbols and operand indices for this call.
        let shape = unsafe { std::slice::from_raw_parts(shape, len as usize) };
        let indices = unsafe { std::slice::from_raw_parts(arg1, len as usize) };
        if shape == b"aac" {
            assert_eq!(indices, [-1, -1, 0]);
        }
        FORMS.with_borrow_mut(|v| v.push(shape.to_vec()));
    }

    #[test]
    fn zero_cost_unary_stops_at_length_limit_and_keeps_form_order() {
        let cfg = Config {
            low: 0,
            high: 100,
            using_x: 0,
            min_symbol: 0,
            limit: 3,
            weight: [[1, 1], [0, 0], [1, 1]],
            unary: 1,
            binary: 1,
            trace: 0,
        };
        assert_eq!(ries_forms(&cfg, collect), 4.0);
        FORMS.with_borrow_mut(|v| {
            assert_eq!(std::mem::take(v), [b"a".as_slice(), b"aac", b"ab", b"abb"])
        });
    }
}
