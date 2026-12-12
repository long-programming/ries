//! Enumerate viable postfix stack-effect sequences in registration order.
use crate::Stop;
use libc::{c_int, printf};
use std::ffi::CStr;

pub(super) struct Config {
    pub weight: [[i16; 2]; 3],
    pub target: i16,
    pub first_weight: [i16; 2],
    pub min_symbol: i16,
    pub limit: i16,
    pub unary: bool,
    pub binary: bool,
    pub trace: bool,
}

struct Generator<'a, F> {
    cfg: &'a Config,
    symbols: Vec<u8>,
    heights: Vec<i16>,
    arg1: Vec<i16>,
    visit: F,
}

impl<F: FnMut(&[u8], &[i16], i16, i16) -> Result<(), Stop>> Generator<'_, F> {
    fn trace(&self, message: &CStr, len: usize) {
        if self.cfg.trace {
            // Every caller supplies a literal with one bounded string conversion.
            unsafe { printf(message.as_ptr(), len as c_int, self.symbols.as_ptr()) };
        }
    }

    fn walk(&mut self, pos: usize, stack: i16, low: i16, high: i16) -> Result<f64, Stop> {
        self.trace(c"gf_1 [%.*s)\n", pos);
        let mut count = 0.0;
        let len = pos + 1;
        for kind in 0..3 {
            if (kind == 1 && !self.cfg.unary) || (kind == 2 && !self.cfg.binary) {
                continue;
            }
            self.symbols[pos] = b'a' + kind as u8;
            let height = stack + 1 - kind as i16;
            let [lo, hi] = if pos == 0 && kind == 0 {
                self.cfg.first_weight
            } else {
                self.cfg.weight[kind]
            };
            let min = low.wrapping_add(lo);
            let max = high.wrapping_add(hi);
            let prune = if height < 1 {
                Some(c"gf_1 prune [%.*s) stack would underflow\n")
            } else if i32::from(min) + i32::from(self.cfg.min_symbol) > i32::from(self.cfg.target) {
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
                if min > self.cfg.target {
                    self.trace(c"gf_1 [%.*s] min weight too big for expressions\n", len);
                } else if max < self.cfg.target {
                    self.trace(c"gf_1 [%.*s] max weight too small for expressions\n", len);
                } else {
                    self.trace(c"gf_1 generating expressions on form [%.*s]\n", len);
                    (self.visit)(&self.symbols[..len], &self.arg1[..len], min, max)?;
                    count += 1.0;
                }
            }
            if prune.is_none() && len < self.cfg.limit as usize {
                count += self.walk(len, height, min, max)?;
            }
        }
        Ok(count)
    }
}

pub(super) fn generate(
    cfg: &Config,
    visit: impl FnMut(&[u8], &[i16], i16, i16) -> Result<(), Stop>,
) -> Result<f64, Stop> {
    let limit = cfg.limit.max(0) as usize;
    if limit == 0 {
        return Ok(0.0);
    }
    Generator {
        cfg,
        symbols: vec![0; limit],
        heights: vec![0; limit],
        arg1: vec![-1; limit],
        visit,
    }
    .walk(0, 0, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_cost_unary_stops_at_length_limit_and_keeps_form_order() {
        let cfg = Config {
            target: 1,
            first_weight: [0, 1],
            min_symbol: 0,
            limit: 3,
            weight: [[0, 1], [0, 0], [1, 1]],
            unary: true,
            binary: true,
            trace: false,
        };
        let mut forms = Vec::new();
        let count = generate(&cfg, |shape, indices, _, _| {
            if shape == b"aac" {
                assert_eq!(indices, [-1, -1, 0]);
            }
            forms.push(shape.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(count, 4.);
        assert_eq!(forms, [b"a".as_slice(), b"aac", b"ab", b"abb"]);
    }
}
