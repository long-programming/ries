//! Bounded real PSLQ, following Ferguson, Bailey and Arno.
//! B is transposed here. Its integer rows track y, so A is unnecessary.
use super::{real, Float};

struct State {
    y: Vec<Float>,
    h: Vec<Vec<Float>>,
    b: Vec<Vec<i64>>,
}

impl State {
    fn new(x: &[Float]) -> Self {
        let n = x.len();
        let mut s = vec![real(0); n + 1];
        for i in (0..n).rev() {
            s[i] = real(&s[i + 1] + real(x[i].square_ref()));
        }
        s.iter_mut().for_each(Float::sqrt_mut);
        let y = x.iter().map(|v| real(v / &s[0])).collect();
        let mut h = vec![vec![real(0); n - 1]; n];
        let mut b = vec![vec![0; n]; n];
        for i in 0..n {
            b[i][i] = 1;
            for j in 0..i {
                h[i][j] = -real(&x[i] * &x[j]) / &s[j] / &s[j + 1];
            }
            if i + 1 < n {
                h[i][i] = real(&s[i + 1] / &s[i]);
            }
        }
        Self { y, h, b }
    }

    fn reduce(&mut self, start: usize, end: usize) -> Option<()> {
        for i in start..self.y.len() {
            for j in (0..i.min(end)).rev() {
                let ratio = real(&self.h[i][j] / &self.h[j][j]).round();
                let t = ratio.to_i32_saturating()?;
                if ratio != t {
                    return None;
                }
                if t == 0 {
                    continue;
                }
                let (before, row) = self.h.split_at_mut(i);
                for (a, b) in row[0][..=j].iter_mut().zip(&before[j]) {
                    *a -= real(b * t);
                }
                let (before, row) = self.y.split_at_mut(i);
                before[j] += real(&row[0] * t);
                let (before, row) = self.b.split_at_mut(i);
                for (a, b) in before[j].iter_mut().zip(&row[0]) {
                    *a = a.checked_add(b.checked_mul(i64::from(t))?)?;
                }
            }
        }
        Some(())
    }

    fn step(&mut self, height: i32) -> Option<()> {
        let n = self.y.len();
        // The diagonal norm bounds the length of a possible relation.
        // f64 is used only for pivot choice and a conservative stopping rule.
        let mut max = 0.0_f64;
        let mut best = 0.;
        let mut pivot = 0;
        let mut scale = 1.;
        for (i, row) in self.h[..n - 1].iter().enumerate() {
            let d = row[i].to_f64().abs();
            max = max.max(d);
            if d * scale > best {
                pivot = i;
                best = d * scale;
            }
            scale *= 1.2;
        }
        if max * f64::from(height) * (n as f64).sqrt() < 0.9 {
            return None;
        }
        let m = pivot;
        self.y.swap(m, m + 1);
        self.b.swap(m, m + 1);
        self.h.swap(m, m + 1);
        if m + 2 < n {
            // Restore lower trapezoidal form with a Givens rotation.
            let (a, b) = (&self.h[m][m], &self.h[m][m + 1]);
            let norm = real(a.hypot_ref(b));
            let (c, s) = (real(a / &norm), real(b / &norm));
            for row in &mut self.h[m..] {
                let (a, b) = (&row[m], &row[m + 1]);
                let pair = (real(a * &c) + b * &s, real(b * &c) - a * &s);
                (row[m], row[m + 1]) = pair;
            }
        }
        self.reduce(m + 1, m + 2)
    }
}

pub(super) fn solve(x: &[Float], height: i32, tolerance: &Float) -> Option<Vec<i32>> {
    let mut state = State::new(x);
    state.reduce(1, x.len())?;
    for _ in 0..2000 {
        for (v, row) in state.y.iter().zip(&state.b) {
            if *v.as_abs() <= *tolerance && row.iter().all(|k| k.unsigned_abs() <= height as u64) {
                return Some(row.iter().map(|&k| k as i32).collect());
            }
        }
        state.step(height)?;
    }
    None
}
