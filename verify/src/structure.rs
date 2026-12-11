//! Operand boundaries for successive prefixes peeled by the equation solver.
fn postfix_splits(effects: &[u8], left_lengths: &mut [usize]) -> isize {
    let mut depth = 0;
    let mut last_complete = 0;
    for (i, &effect) in effects.iter().enumerate() {
        match effect {
            b'a' => depth += 1, // push a value
            b'c' => depth -= 1, // replace two operands with one
            _ => {}
        }
        if depth <= 0 {
            return -1;
        }
        if depth == 1 {
            left_lengths[i] = match effect {
                b'b' => i,             // unary: everything before the operator
                b'c' => last_complete, // binary: the last complete prefix is its left operand
                _ => 0,
            };
            last_complete = i + 1;
        }
    }
    depth
}

/// # Safety
/// The two pointers must refer to disjoint arrays of `len` initialized effects
/// and `len` initialized, writable lengths, respectively.
#[no_mangle]
pub unsafe extern "C" fn ries_postfix_splits(
    effects: *const u8,
    left_lengths: *mut usize,
    len: usize,
) -> isize {
    postfix_splits(
        std::slice::from_raw_parts(effects, len),
        std::slice::from_raw_parts_mut(left_lengths, len),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_operands_end_at_complete_prefixes() {
        // x2+ sq 3 4 sq / - (postfix), where both binary operands contain operators.
        let mut left = [0; 9];
        assert_eq!(postfix_splits(b"aacbaabcc", &mut left), 1);
        assert_eq!([left[0], left[2], left[3], left[8]], [0, 1, 3, 4]);
    }

    #[test]
    fn distinguishes_empty_underflow_and_unfinished_inputs() {
        for (effects, depth) in [
            (&b""[..], 0),
            (b"b", -1),
            (b"ac", -1),
            (b"aabb", 2),
            (b"a0", 1), // a no-op leaves the previous stack depth in place
        ] {
            assert_eq!(postfix_splits(effects, &mut [0; 4]), depth);
        }
    }
}
