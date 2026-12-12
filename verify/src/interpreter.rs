//! Evaluate checked postfix sequences. A search generates the same operations
//! incrementally, with a reversible stack for backtracking.
use std::{
    ffi::{c_char, c_void, CStr},
    slice,
};

type Step = unsafe extern "C" fn(*mut c_void, u8, usize, i32) -> i16;

/// # Safety
/// expr is NUL terminated, effects has 256 entries, and step can use its
/// context for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn ries_eval(
    expr: *const c_char,
    effects: *const u8,
    max_length: usize,
    context: *mut c_void,
    step: Step,
) -> i16 {
    let expr = CStr::from_ptr(expr).to_bytes();
    let effects = slice::from_raw_parts(effects, 256);
    let derivatives = i32::from(expr.contains(&b'x'));
    let (mut depth, mut saved, mut actions) = (0usize, 0usize, 0usize);
    for (position, &op) in expr.iter().enumerate() {
        if position >= max_length {
            return -13; // expression too long
        }
        let (pops, pushes) = match effects[usize::from(op)] {
            b'0' => (0, 0),
            b'a' => (0, 1),
            b'b' => (1, 1),
            b'c' => (2, 1),
            _ => return -15, // unknown stack effect
        };
        if depth < pops {
            return -17; // stack underflow
        }
        depth = depth - pops + pushes;
        if depth > max_length.div_ceil(2) {
            return -16; // stack overflow
        }
        saved += pops;
        actions += pops + pushes;
        if saved >= max_length || actions > max_length * 2 {
            return -14; // undo storage exhausted
        }
        let err = step(context, op, position, derivatives);
        if err != 0 {
            return err;
        }
    }
    if depth == 0 {
        -17
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    unsafe extern "C" fn visit(ctx: *mut c_void, _: u8, i: usize, dx: i32) -> i16 {
        let calls = &mut *ctx.cast::<Vec<i32>>();
        assert_eq!(i, calls.len());
        calls.push(dx);
        0
    }

    #[test]
    fn validates_each_prefix_before_executing_it() {
        let mut effects = [0; 256];
        for (op, role) in [(b'x', b'a'), (b'1', b'a'), (b'+', b'c'), (b' ', b'0')] {
            effects[op as usize] = role;
        }
        for (input, status, dx, steps) in [
            ("", -17, 0, 0),
            (" ", -17, 0, 1),
            ("1+", -17, 0, 1),
            ("1?", -15, 0, 1),
            ("111", -16, 0, 2),
            ("1x+", 0, 1, 3),
            ("1x+1", -13, 1, 3),
        ] {
            let mut calls: Vec<i32> = vec![];
            let expr = CString::new(input).unwrap();
            let status_actual = unsafe {
                ries_eval(
                    expr.as_ptr(),
                    effects.as_ptr(),
                    3,
                    (&mut calls as *mut Vec<i32>).cast(),
                    visit,
                )
            };
            assert_eq!((status_actual, calls), (status, vec![dx; steps]), "{input}");
        }
    }
}
