//! Optional benchmark. Time the real mixed workload, then replay all
//! successful queries against the completed index without mutating it.
use super::*;
use crate::scalar::{native_precision, Machine, Real};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Timings {
    pub(crate) queries: Vec<Raw>,
    totals: [(Duration, usize); 2],
}

impl Timings {
    pub(super) fn record(&mut self, elapsed: Duration, hit: bool) {
        let (time, n) = &mut self.totals[usize::from(hit)];
        *time += elapsed;
        *n += 1;
    }
}

impl ExprIndex {
    pub(super) fn replay(&self) {
        let n = self.timings.queries.len();
        if n == 0 {
            return;
        }
        for (label, (time, count)) in ["miss", "hit"].into_iter().zip(self.timings.totals) {
            eprintln!("lookup,{label},{count},{}", time.as_nanos());
        }
        let machine = Machine::new(self.value_bytes == 8);
        let passes = 100_000usize.div_ceil(n);
        let start = Instant::now();
        for _ in 0..passes {
            native_precision!(machine, N, self.read_only::<N>(&machine));
        }
        eprintln!(
            "lookup,replay,{},{}",
            passes * n,
            start.elapsed().as_nanos()
        );
    }

    fn read_only<N: Real>(&self, m: &Machine) {
        let mut path = [(NONE, 0); LEVELS];
        for &raw in &self.timings.queries {
            let key = N::load(raw, m);
            let found = self.locate(key.double() as f32, &mut path, |p| {
                // Captured solver records have at least 16 bytes in either mode.
                let other = unsafe { p.cast::<Raw>().read_unaligned() };
                N::load(other, m).partial_cmp(&key).unwrap()
            });
            black_box(found.expect("captured key missing from completed index"));
        }
    }
}
