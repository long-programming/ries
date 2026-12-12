//! Verify the equation that will be displayed. Only accepted equations affect
//! duplicate history. A less costly representation of a tie consumes no match.
use crate::{display, solve, Decision, Limits, Verifier};
use std::ffi::CStr;

#[repr(C)]
pub struct Promotion<'a> {
    minimum: f64,
    maximum: f64,
    delta: f64,
    max_len: usize,
    forth_width: usize,
    remaining: usize,
    format: i32,
    multiply: i32,
    refine: i32,
    exact: i32,
    output: i32,
    newton: i32,
    symbols: &'a display::Symbols,
    debug: &'a [u8; 128],
    complexity: extern "C" fn(*const u8) -> i16,
    mark: extern "C" fn(*const u8),
    negative_root: Option<solve::NegativeRoot>,
    trace: Option<solve::Trace>,
    preprocess: Option<display::Trace>,
    explain: extern "C" fn(*const u8, *const u8, f64, i32),
    lhs: *const u8,
    rhs: *const u8,
    growth: usize,
    cost: i32,
    atan_flags: i32,
}

impl Promotion<'_> {
    fn duplicate(&self, stage: i32, lhs: *const u8, rhs: *const u8) {
        unsafe {
            if self.debug[b'o' as usize] != 0 {
                let reason = if stage == 4 {
                    c"duplicte delta value"
                } else {
                    c"already reported"
                };
                libc::printf(
                    c"reject%d [%s]=[%s], %s\n".as_ptr(),
                    stage,
                    lhs,
                    rhs,
                    reason.as_ptr(),
                );
            } else if matches!(stage, 2 | 3) && self.debug[b's' as usize] != 0 {
                libc::puts(c"result rejected by unique_eqn() test.".as_ptr());
            }
        }
    }
}

/// # Safety
/// Both original expressions are complete NUL-terminated postfix strings of
/// max_len bytes or less. The callbacks only inspect strings during the call.
/// The symbol names and debug flags stay live throughout promotion.
#[no_mangle]
pub unsafe extern "C" fn ries_promote(
    v: &mut Verifier,
    lhs: *const u8,
    rhs: *const u8,
    p: &mut Promotion<'_>,
) -> i32 {
    let original = [lhs, rhs].map(|s| CStr::from_ptr(s.cast()));
    let mut solved;
    let equation = if let Some(branch) = p.negative_root {
        solved = original.map(|s| s.to_bytes_with_nul().to_vec());
        let [left, right] = &mut solved;
        right.resize(4 * (p.max_len + 1), 0);
        let effects: Vec<_> = original[0]
            .to_bytes()
            .iter()
            .map(|&s| p.symbols.effects[s as usize])
            .collect();
        let mut lengths = vec![0; effects.len()];
        let depth = solve::solve(left, &effects, &mut lengths, right, branch, p.trace);
        if depth != 1 {
            return 0;
        }
        solved
            .each_ref()
            .map(|s| CStr::from_bytes_until_nul(s).unwrap())
    } else {
        original
    };
    let [le, re] = equation.map(|s| s.as_ptr().cast());
    let cost = i32::from((p.complexity)(le)) + i32::from((p.complexity)(re));
    let limits = Limits {
        minimum: p.minimum,
        maximum: p.maximum,
        complexity: cost,
        refine: p.refine,
    };
    let [Ok(l), Ok(r)] = equation.map(CStr::to_str) else {
        return 0;
    };
    let Some((decision, delta)) = v.consider(l, r, p.delta, &limits) else {
        return 0;
    };
    let original_key = original.map(CStr::to_bytes);
    let solved_key = equation.map(CStr::to_bytes);
    let keep_all = p.refine == 0;
    if keep_all {
        if delta == 0.0 && p.exact != 0 {
            return 0;
        }
        if v.history.seen_delta(delta) {
            p.duplicate(4, lhs, rhs);
            return 0;
        }
        if v.history.contains(original_key[0], original_key[1]) {
            p.duplicate(1, lhs, rhs);
            return 0;
        }
    }
    (p.explain)(lhs, rhs, delta, p.newton);
    if keep_all && p.negative_root.is_some() && v.history.contains(solved_key[0], solved_key[1]) {
        p.duplicate(2, lhs, rhs);
        return 0;
    }

    // Historical Forth columns have distinct left and right limits.
    let mut rendered = [0, 1].map(|side| {
        display::render(
            solved_key[side],
            p.symbols,
            p.format,
            p.multiply != 0,
            (side + 1) * p.forth_width,
            p.preprocess,
            p.max_len,
        )
    });
    p.atan_flags = i32::from(rendered[0].atan_flags | rendered[1].atan_flags);
    let infix = matches!(p.format, 1 | 2);
    if keep_all
        && infix
        && v.history
            .contains(&rendered[0].compact, &rendered[1].compact)
    {
        for side in &mut rendered {
            side.compact.push(0);
        }
        p.duplicate(
            3,
            rendered[0].compact.as_ptr(),
            rendered[1].compact.as_ptr(),
        );
        return 0;
    }
    if decision == Decision::Record && p.debug[b's' as usize] != 0 {
        libc::puts(c"therefore:".as_ptr());
    }
    if keep_all {
        let compact = rendered.each_ref().map(|s| s.compact.as_slice());
        let Some(growth) = v.history.remember(
            delta,
            original_key,
            solved_key,
            infix.then_some(compact),
            p.remaining,
        ) else {
            return -1;
        };
        p.growth = growth;
    }

    let text = rendered.map(|mut side| {
        side.text.push(0);
        side.text
    });
    if decision == Decision::Simpler && p.output != 0 && text != v.last {
        libc::printf(
            c"     Simpler match at the same distance: %s = %s (complexity %d)\n".as_ptr(),
            text[0].as_ptr(),
            text[1].as_ptr(),
            cost,
        );
    }
    v.last = text;
    (p.mark)(le);
    (p.mark)(re);
    p.lhs = v.last[0].as_ptr();
    p.rhs = v.last[1].as_ptr();
    p.cost = cost;
    p.delta = delta;
    i32::from(decision == Decision::Record)
}
