//! Human-readable diagnostics and command-line search messages.
use crate::report::{number, spaces, Output};
use std::ffi::{c_int, CStr};
use std::io::Write;

// The native arithmetic and stack evaluator return 0 or a negative error code.
const ERRORS: [&CStr; 25] = [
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
    c"Lambert W outside its real domain",
];

pub(super) fn error(code: i16) -> &'static CStr {
    ERRORS
        .get((-i32::from(code)) as usize)
        .copied()
        .unwrap_or(c"Unknown error")
}

pub(super) fn tag(code: c_int) -> &'static str {
    ["none", "tran", "elem", "alg", "cons", "rat", "int"]
        .get(code as usize)
        .copied()
        .unwrap_or("none")
}

pub(crate) fn eval_step(
    expr: &[u8],
    value: &str,
    dx: f64,
    type_tag: c_int,
    digits: c_int,
    debug: bool,
    emit: Output,
) {
    let mut line = Vec::new();
    if debug {
        line.extend(b"eval ");
    }
    spaces(&mut line, 27_usize.saturating_sub(expr.len()));
    line.extend(expr);
    line.extend(b" = ");
    line.extend(value.as_bytes());
    if dx != 0.0 {
        write!(line, " (d/dx = {})", number(dx, digits - 8)).unwrap();
    }
    line.push(b' ');
    line.extend(tag(type_tag).as_bytes());
    line.push(b'\n');
    emit(&line);
}

pub(crate) fn eval_heading(expr: &[u8], x: &str, digits: c_int, emit: Output) {
    let x = x.as_bytes();
    let mut out = b"Evaluating postfix expression '".to_vec();
    out.extend(expr);
    out.push(b'\'');
    if !x.is_empty() {
        out.extend(b" with x=");
        out.extend(x);
        spaces(&mut out, (digits as usize + 6).saturating_sub(x.len()));
    }
    out.push(b'\n');
    emit(&out);
}

pub(crate) fn eval_result(
    expr: &[u8],
    result: Result<(crate::stack::Operand, u16), i16>,
    cost: i16,
    digits: i32,
    emit: Output,
    render: impl FnOnce(crate::stack::Raw) -> String,
) {
    let mut out = Vec::new();
    match result {
        Err(err) => {
            write!(out, "Error {} from eval: ", err).unwrap();
            out.extend(error(err).to_bytes());
        }
        Ok((_, depth)) if depth > 1 => write!(
            out,
            "Error: incomplete expression ({} item(s) remain on stack)",
            depth - 1
        )
        .unwrap(),
        Ok((v, _)) => {
            out.push(b'[');
            out.extend(expr);
            write!(
                out,
                "] = {}; d/dx = {} ",
                render(v.value),
                number(v.dx, digits - 8)
            )
            .unwrap();
            out.extend(tag(v.tag.into()).as_bytes());
            write!(out, ", complexity = {{{}}}", cost).unwrap();
        }
    }
    out.extend(b"\n\n");
    emit(&out);
}

pub fn target_banner(target: &str, digits: c_int, emit: Output) {
    let t = target.as_bytes();
    let mut out = b"\n   Your target value: T = ".to_vec();
    out.extend(t);
    let digits = digits as usize;
    // The address is right-aligned after the left-aligned numeric field.
    spaces(
        &mut out,
        (digits + 6).saturating_sub(t.len()) + 2 + 31_usize.saturating_sub(digits),
    );
    out.extend(b"mrob.com/ries\n\n");
    emit(&out);
}

pub fn search_exhausted(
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
    emit(text.as_bytes());
}

pub fn search_advice(
    level: f64,
    debug: c_int,
    show: c_int,
    matched: c_int,
    exact_exit: c_int,
    narrow: c_int,
    emit: Output,
) {
    let mut out = Vec::new();
    if debug != 0 {
        writeln!(out, "Level {} search complete.", number(level, 0)).unwrap();
    }
    if show != 0 {
        let next = (level + 1.0).floor() as i32;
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
    emit(&out);
}

pub(super) fn stop(p: &crate::Promotion, exact: bool, close: bool) -> Option<crate::StopReason> {
    let restricted = exact && p.exact_exit;
    let matches = p.state.count.get();
    let limit = matches as f64 >= p.max_matches;
    let stop = if restricted || (exact && p.zero_distance) {
        crate::StopReason::ExactMatch
    } else if close {
        crate::StopReason::DistanceLimit
    } else if limit {
        crate::StopReason::MatchLimit
    } else {
        return None;
    };
    if p.collect.is_some() {
        return Some(stop);
    }
    let reason = match p.restriction {
        6 if restricted => "-ie option was given.".into(),
        5 if restricted => "-re option was given.".into(),
        4 if restricted => "-ce option was given.".into(),
        _ if exact && p.zero_distance && p.uses_catalog() => "the decimal inputs match.".into(),
        _ if exact && p.zero_distance => "an exact match was found.".into(),
        _ if restricted => "--min-match-distance 0 or --max-match-distance 0\n  was given.".into(),
        _ if close => format!(
            "best match is within {:>7} of target value.",
            number(p.best, 3)
        ),
        _ if limit && matches == 1 => "1 match was found.".into(),
        _ => format!("{matches} matches were found."),
    };
    let text = format!("  (Stopping now because {reason})\n");
    (p.emit)(text.as_bytes());
    Some(stop)
}
