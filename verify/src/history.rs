//! Only accepted, non-refining matches enter the history. Each record stores a
//! byte count, its binary64 offset, and the NUL-terminated sides of its equations.
use crate::Verifier;
use std::ffi::CStr;

#[derive(Default)]
pub(super) struct History(Vec<u8>);

impl History {
    fn records(&self) -> impl Iterator<Item = (f64, &[u8])> {
        let mut rest = self.0.as_slice();
        std::iter::from_fn(move || {
            let (length, body) = rest.split_first_chunk::<4>()?;
            let (record, next) = body.split_at(u32::from_ne_bytes(*length) as usize);
            rest = next;
            let (offset, keys) = record.split_first_chunk::<8>().unwrap();
            Some((f64::from_ne_bytes(*offset), keys))
        })
    }

    pub(super) fn contains(&self, lhs: &[u8], rhs: &[u8]) -> bool {
        self.records().any(|(_, keys)| {
            let mut sides = keys.split(|&b| b == 0);
            while let (Some(l), Some(r)) = (sides.next(), sides.next()) {
                if (l, r) == (lhs, rhs) {
                    return true;
                }
            }
            false
        })
    }

    fn record(&mut self, delta: f64, pairs: &[(&[u8], &[u8])], remaining: usize) -> Option<usize> {
        let size = 8 + pairs
            .iter()
            .map(|(l, r)| l.len() + r.len() + 2)
            .sum::<usize>();
        let size_field = u32::try_from(size).ok()?;
        let old = self.0.capacity();
        let needed = self.0.len().checked_add(4 + size)?;
        if needed > old {
            let limit = old.saturating_add(remaining);
            if needed > limit {
                return None;
            }
            let capacity = needed.max(old.saturating_mul(2)).min(limit);
            self.0.try_reserve_exact(capacity - self.0.len()).ok()?;
        }
        self.0.extend_from_slice(&size_field.to_ne_bytes());
        self.0.extend_from_slice(&delta.to_ne_bytes());
        for (lhs, rhs) in pairs {
            self.0.extend_from_slice(lhs);
            self.0.push(0);
            self.0.extend_from_slice(rhs);
            self.0.push(0);
        }
        Some(self.0.capacity() - old)
    }

    pub(super) fn remember(
        &mut self,
        delta: f64,
        original: [&[u8]; 2],
        solved: [&[u8]; 2],
        compact: Option<[&[u8]; 2]>,
        remaining: usize,
    ) -> Option<usize> {
        let mut pairs = [(original[0], original[1]); 3];
        let mut count = 1;
        for [l, r] in [Some(solved), compact].into_iter().flatten() {
            if !pairs[..count].contains(&(l, r)) {
                pairs[count] = (l, r);
                count += 1;
            }
        }
        self.record(delta, &pairs[..count], remaining)
    }

    pub(super) fn seen_delta(&self, delta: f64) -> bool {
        self.records().any(|(d, _)| d == delta)
    }
}

/// # Safety
/// Both sides must be NUL-terminated symbol strings.
#[no_mangle]
pub unsafe extern "C" fn ries_seen_equation(v: &Verifier, lhs: *const u8, rhs: *const u8) -> i32 {
    i32::from(v.history.contains(
        CStr::from_ptr(lhs.cast()).to_bytes(),
        CStr::from_ptr(rhs.cast()).to_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_forms_share_one_record_at_the_budget_boundary() {
        let mut history = History::default();
        let key: [&[u8]; 2] = [b"x", b"1"];
        // Four length bytes, eight for the delta, two symbols and two NULs.
        assert_eq!(history.remember(0., key, key, Some(key), 15), None);
        assert!(!history.seen_delta(0.));
        assert_eq!(history.remember(0., key, key, Some(key), 16), Some(16));
        assert!(history.contains(b"x", b"1"));
        assert!(history.seen_delta(-0.));
    }

    #[test]
    fn remembers_only_whole_equations_and_never_partially_adds_a_record() {
        let mut history = History::default();
        let key = (&b"x"[..], &b"1=2"[..]);
        assert_eq!(history.record(-0.0, &[key], 0), None);
        assert!(!history.contains(key.0, key.1));
        let growth = history.record(-0.0, &[key], 18).unwrap();
        assert!(growth <= 18);
        assert!(history.contains(key.0, key.1));
        assert!(!history.contains(b"x=1", b"2"));
        let long = [b'1'; 160];
        assert_eq!(history.record(1.0, &[(&long, b"z")], 1), None);
        assert_eq!(history.records().count(), 1);
        history.record(1.0, &[(&long, b"z")], 256).unwrap();
        assert!(!history.contains(&long[..120], b"z"));
        assert!(history.contains(&long, b"z"));
    }
}
