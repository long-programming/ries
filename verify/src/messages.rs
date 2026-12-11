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
