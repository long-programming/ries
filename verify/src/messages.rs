//! Human-readable diagnostics and command-line search messages.
use crate::report::{number, spaces, Output};
use std::ffi::{c_char, c_int, CStr};
use std::io::Write;

// The native arithmetic and stack evaluator return 0 or a negative error code.
const ERRORS: [&CStr; 24] = [
    c"No Error",
    c"Divide by zero",
    c"Root of a negative value",
    c"Logarithm of a negative value",
    c"Overflow",
    c"Trigonometric argument out of range",
    c"Trigonometric argument generates near-constant",
    c"Loss of significance",
    c"Power of a negative base",
    c"Logarithm to base 1 or negative base",
    c"Illegal symbol",
    c"Zero derivative in Newton iteration",
    c"Newton iteration did not converge",
    c"Expression is too long",
    c"Metastack overflow",
    c"Symbol of unknown seft",
    c"Stack overflow",
    c"Stack underflow",
    c"Null expression",
    c"Incomplete expression",
    c"Disallowed exponent",
    c"Disallowed trigonometric argument",
    c"Overflow or NaN in derivative",
    c"Underflow in derivative",
];

fn error(code: i16) -> &'static CStr {
    ERRORS
        .get((-i32::from(code)) as usize)
        .copied()
        .unwrap_or(c"Unknown error")
}

fn tag(code: c_int) -> &'static CStr {
    [c"none", c"tran", c"elem", c"alg", c"cons", c"rat", c"int"]
        .get(code as usize)
        .copied()
        .unwrap_or(c"none")
}

#[no_mangle]
pub extern "C" fn err_string(code: i16) -> *const c_char {
    error(code).as_ptr()
}

#[no_mangle]
pub extern "C" fn tagname(code: c_int) -> *const c_char {
    tag(code).as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn ries_print_eval_step(
    expression: *const c_char,
    value: *const c_char,
    dx: f64,
    type_tag: c_int,
    digits: c_int,
    debug: c_int,
    emit: Output,
) {
    let mut line = Vec::new();
    if debug != 0 {
        line.extend(b"eval ");
    }
    let expr = CStr::from_ptr(expression).to_bytes();
    spaces(&mut line, 27_usize.saturating_sub(expr.len()));
    line.extend(expr);
    line.extend(b" = ");
    line.extend(CStr::from_ptr(value).to_bytes());
    if dx != 0.0 {
        write!(line, " (d/dx = {})", number(dx, c"%.*g", digits - 8)).unwrap();
    }
    line.push(b' ');
    line.extend(tag(type_tag).to_bytes());
    line.push(b'\n');
    emit(line.as_ptr(), line.len());
}

#[no_mangle]
pub unsafe extern "C" fn ries_eval_heading(
    expression: *const c_char,
    target: *const c_char,
    digits: c_int,
    emit: Output,
) {
    let expr = CStr::from_ptr(expression).to_bytes();
    let x = CStr::from_ptr(target).to_bytes();
    let mut out = b"Evaluating postfix expression '".to_vec();
    out.extend(expr);
    out.push(b'\'');
    if !x.is_empty() {
        out.extend(b" with x=");
        out.extend(x);
        spaces(&mut out, (digits as usize + 6).saturating_sub(x.len()));
    }
    out.push(b'\n');
    emit(out.as_ptr(), out.len());
}

#[no_mangle]
pub unsafe extern "C" fn ries_eval_result(
    expression: *const c_char,
    value: *const c_char,
    dx: f64,
    type_tag: c_int,
    err: i16,
    stack: c_int,
    cost: c_int,
    digits: c_int,
    emit: Output,
) {
    let mut out = Vec::new();
    if err != 0 {
        write!(out, "Error {} from eval: ", err).unwrap();
        out.extend(error(err).to_bytes());
    } else if stack > 0 {
        write!(
            out,
            "Error: incomplete expression ({} item(s) remain on stack)",
            stack
        )
        .unwrap();
    } else {
        out.push(b'[');
        out.extend(CStr::from_ptr(expression).to_bytes());
        out.extend(b"] = ");
        out.extend(CStr::from_ptr(value).to_bytes());
        write!(out, "; d/dx = {} ", number(dx, c"%.*g", digits - 8)).unwrap();
        out.extend(tag(type_tag).to_bytes());
        write!(out, ", complexity = {{{}}}", cost).unwrap();
    }
    out.extend(b"\n\n");
    emit(out.as_ptr(), out.len());
}

#[no_mangle]
pub unsafe extern "C" fn ries_target_banner(target: *const c_char, digits: c_int, emit: Output) {
    let t = CStr::from_ptr(target).to_bytes();
    let mut out = b"\n   Your target value: T = ".to_vec();
    out.extend(t);
    let digits = digits as usize;
    // The address is right-aligned after the left-aligned numeric field.
    spaces(
        &mut out,
        (digits + 6).saturating_sub(t.len()) + 2 + 31_usize.saturating_sub(digits),
    );
    out.extend(b"mrob.com/ries\n\n");
    emit(out.as_ptr(), out.len());
}

#[no_mangle]
pub extern "C" fn ries_search_exhausted(
    lhs: c_int,
    rhs: c_int,
    max_len: c_int,
    restricted: c_int,
    anagram: c_int,
    default_margin: c_int,
    emit: Output,
) {
    let mut text = format!("Search space exhausted (complexity LHS {{{lhs}}}, RHS {{{rhs}}}). Possible causes:\n  MAX_ELEN {max_len} too small\n");
    if restricted != 0 {
        text.push_str("  too many symbols excluded via -N, -O or -S\n");
    }
    if anagram != 0 {
        text.push_str("  --numeric-anagram too restrictive\n");
    }
    if default_margin != 0 {
        text.push_str("  target too big or small for k_vanished_dx (use --derivative-margin)\n");
    }
    emit(text.as_ptr(), text.len());
}

#[no_mangle]
pub extern "C" fn ries_search_advice(
    level: f64,
    next: c_int,
    debug: c_int,
    show: c_int,
    matched: c_int,
    exact_exit: c_int,
    narrow: c_int,
    emit: Output,
) {
    let mut out = Vec::new();
    if debug != 0 {
        writeln!(out, "Level {} search complete.", number(level, c"%.*g", 0)).unwrap();
    }
    if show != 0 {
        if matched == 0 {
            let distance = if narrow != 0 {
                " or a larger --max-match-distance"
            } else {
                ""
            };
            writeln!(
                out,
                "No solution was found (try using -l{next}{distance}).  "
            )
            .unwrap();
        } else if exact_exit != 0 {
            writeln!(
                out,
                "               No 'exact' solution was found (try using -l{next})."
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "                  (for more results, use the option '-l{next}')"
            )
            .unwrap();
        }
    }
    emit(out.as_ptr(), out.len());
}

#[no_mangle]
pub extern "C" fn ries_stop_message(
    exact: c_int,
    restriction: c_int,
    exact_exit: c_int,
    zero_distance: c_int,
    close: c_int,
    best: f64,
    limit: c_int,
    matches: i64,
    emit: Output,
) -> c_int {
    let restricted = exact != 0 && exact_exit != 0;
    let reason = match restriction {
        6 if restricted => "-ie option was given.".into(),
        5 if restricted => "-re option was given.".into(),
        4 if restricted => "-ce option was given.".into(),
        _ if exact != 0 && zero_distance != 0 => "an exact match was found.".into(),
        _ if restricted => "--min-match-distance 0 or --max-match-distance 0\n  was given.".into(),
        _ if close != 0 => format!(
            "best match is within {:>7} of target value.",
            number(best, c"%.*g", 3)
        ),
        _ if limit != 0 && matches == 1 => "1 match was found.".into(),
        _ if limit != 0 => format!("{matches} matches were found."),
        _ => return 0,
    };
    let text = format!("  (Stopping now because {reason})\n");
    emit(text.as_ptr(), text.len());
    1
}
