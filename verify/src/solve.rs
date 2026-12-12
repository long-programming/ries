//! Peel the LHS root operator and apply its inverse to the RHS in postfix order.
use crate::structure::postfix_splits;
use std::ffi::{c_char, c_int};

type NegativeRoot = extern "C" fn(*mut u8, *mut u8, c_int) -> c_int;
type Trace = extern "C" fn(*mut u8, *mut u8, usize, *const c_char, *const c_char);

fn append(rhs: &mut [u8], end: usize, symbols: &[u8]) -> usize {
    let n = symbols.len();
    rhs[end..end + n].copy_from_slice(symbols);
    rhs[end + n] = 0;
    end + n
}

fn solve(
    lhs: &mut [u8],
    effects: &[u8],
    left_lengths: &mut [usize],
    rhs: &mut [u8],
    negative_root: NegativeRoot,
    trace: Option<Trace>,
) -> isize {
    let depth = postfix_splits(effects, left_lengths);
    if depth != 1 {
        return depth;
    }
    let mut len = effects.len();
    let mut end = rhs.iter().position(|&c| c == 0).unwrap();
    while len != 0 {
        let op = lhs[len - 1];
        let left = left_lengths[len - 1];
        let (inverse, before, after) = match op {
            b'+' => (b'-', c"subtracting '", c"' from both sides"),
            b'-' => (b'+', c"adding '", c"' to both sides"),
            b'*' => (b'/', c"dividing both sides by '", c"'"),
            b'/' => (b'*', c"multiplying both sides by '", c"'"),
            b'^' => (b'v', c"taking the '", c"' root of both sides"),
            b'v' => (b'^', c"raising both sides to the '", c"' power"),
            b'L' => (b'^', c"raising '", c"' to the power of both sides"),
            b'E' => (b'l', c"taking the natural logarithm of both sides", c""),
            b'l' => (b'E', c"raising e to the power of both sides", c""),
            b'n' => (b'n', c"negating both sides", c""),
            b'q' => (b's', c"squaring both sides", c""),
            b's' => (b'q', c"taking the square root of both sides", c""),
            b'r' => (b'r', c"taking the reciprocal of both sides", c""),
            b'W' => (b'*', c"replacing 'W(a) = b' with 'a = b e^b'", c""),
            _ => break,
        };
        // A rewrite must fit completely before changing either expression.
        let needed = match op {
            b'W' => end + 2,
            _ => len - left, // the right operand followed by the inverse
        };
        if needed > rhs.len() - end - 1 {
            break;
        }
        // When just q fits, stage the exact inputs used by the native sign check.
        // Restore both strings before announcing or committing the transformation.
        let last_slot = op == b's' && rhs.len() - end == 2;
        if last_slot {
            lhs[left] = 0;
            append(rhs, end, b"q");
            let negative = negative_root(lhs.as_mut_ptr(), rhs.as_mut_ptr(), 0) != 0;
            lhs[left] = op;
            rhs[end] = 0;
            if negative {
                break;
            }
        }
        if let Some(trace) = trace {
            trace(
                lhs.as_mut_ptr(),
                rhs.as_mut_ptr(),
                left,
                before.as_ptr(),
                after.as_ptr(),
            );
        }
        let arg = &lhs[left..len - 1];
        if op == b'L' {
            // log_base(a) = rhs gives a = base ^ rhs.
            let n = arg.len();
            rhs.copy_within(..end, n);
            rhs[..n].copy_from_slice(arg);
            end += n;
        } else if op == b'W' {
            rhs.copy_within(..end, end);
            end *= 2;
            end = append(rhs, end, b"E");
        } else {
            end = append(rhs, end, arg);
        }
        end = append(rhs, end, &[inverse]);
        len = left;
        lhs[len] = 0;
        if op == b's' && !last_slot && negative_root(lhs.as_mut_ptr(), rhs.as_mut_ptr(), 1) != 0 {
            end = append(rhs, end, b"n");
        }
    }
    depth
}

/// # Safety
/// Buffers are disjoint and initialized: lhs has len + 1 bytes, effects and
/// left_lengths have len entries, and rhs has capacity bytes. Both expressions
/// are NUL-terminated. Callbacks may inspect the strings only during the call.
#[no_mangle]
pub unsafe extern "C" fn ries_solve_for_x(
    lhs: *mut u8,
    len: usize,
    effects: *const u8,
    left_lengths: *mut usize,
    rhs: *mut u8,
    capacity: usize,
    negative_root: NegativeRoot,
    trace: Option<Trace>,
) -> isize {
    solve(
        std::slice::from_raw_parts_mut(lhs, len + 1),
        std::slice::from_raw_parts(effects, len),
        std::slice::from_raw_parts_mut(left_lengths, len),
        std::slice::from_raw_parts_mut(rhs, capacity),
        negative_root,
        trace,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_operand_order_square_root_sign_and_lambert_capacity() {
        extern "C" fn negative(_: *mut u8, _: *mut u8, _: c_int) -> c_int {
            1
        }
        for (input, effects, capacity, lhs_out, rhs_out) in [
            ("x3+s", "aacb", 12, "x", "2rqn3-"),
            ("x3L", "aac", 12, "x", "32r^"),
            ("xWW", "abb", 7, "xW", "2r2rE*"),
            ("xW", "ab", 6, "xW", "2r"),
            ("xS", "ab", 12, "xS", "2r"),
            ("x2+W", "aacb", 8, "x2+", "2r2rE*"),
            ("x2LW", "aacb", 8, "x2L", "2r2rE*"),
            ("xsW", "abb", 8, "xs", "2r2rE*"),
        ] {
            let mut lhs = input.as_bytes().to_vec();
            lhs.push(0);
            let mut rhs = vec![0; capacity];
            rhs[..2].copy_from_slice(b"2r");
            let mut splits = vec![0; input.len()];
            assert_eq!(
                solve(
                    &mut lhs,
                    effects.as_bytes(),
                    &mut splits,
                    &mut rhs,
                    negative,
                    None
                ),
                1
            );
            for (buffer, expected) in [(&lhs, lhs_out), (&rhs, rhs_out)] {
                let result = std::ffi::CStr::from_bytes_until_nul(buffer).unwrap();
                assert_eq!(result.to_bytes(), expected.as_bytes(), "{input}");
            }
        }
    }
    #[test]
    fn positive_square_root_can_use_the_last_slot() {
        extern "C" fn positive(_: *mut u8, _: *mut u8, _: c_int) -> c_int {
            0
        }
        let mut lhs = *b"xsW\0";
        let mut rhs = *b"2r\0\0\0\0\0\0";
        assert_eq!(
            solve(&mut lhs, b"abb", &mut [0; 3], &mut rhs, positive, None),
            1
        );
        assert_eq!(&lhs[..2], b"x\0");
        assert_eq!(&rhs, b"2r2rE*q\0");
    }
}
