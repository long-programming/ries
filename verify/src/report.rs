//! Byte-oriented report layout, including user-defined symbol names.
use std::ffi::{c_char, c_int, CStr};
use std::io::Write;

type Output = extern "C" fn(*const u8, usize);

unsafe extern "C" {
    fn snprintf(out: *mut c_char, n: usize, format: *const c_char, ...) -> c_int;
}

// Match the native printf rules for significant digits, exponent signs and rounding.
fn number(x: f64, format: &CStr, precision: c_int) -> String {
    let mut buf = [0; 64];
    unsafe {
        snprintf(buf.as_mut_ptr(), buf.len(), format.as_ptr(), precision, x);
    }
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

#[repr(C)]
pub struct MatchRow {
    lhs: *const c_char,
    rhs: *const c_char,
    equals: *const c_char,
    root: *const c_char,
    delta: f64,
    ratio: f64,
    digits: c_int,
    width: c_int,
    relative: c_int,
    wide: c_int,
    favor_rhs: c_int,
    complexity: c_int,
}

fn spaces(line: &mut Vec<u8>, n: usize) {
    line.resize(line.len() + n, b' ');
}

#[no_mangle]
pub unsafe extern "C" fn ries_print_match(row: &MatchRow, emit: Output) {
    let [lhs, rhs, equals, root] =
        [row.lhs, row.rhs, row.equals, row.root].map(|p| CStr::from_ptr(p).to_bytes());
    let width = row.width as usize;
    let right_slot = width - width / if row.favor_rhs != 0 { 8 } else { 2 };
    let padding = width.saturating_sub(lhs.len() + rhs.len());
    let right_pad = right_slot.saturating_sub(rhs.len()).min(padding);
    let mut line = Vec::new();
    spaces(&mut line, 1 + padding - right_pad);
    line.extend(lhs);
    line.push(b' ');
    line.extend(equals);
    line.push(b' ');
    line.extend(rhs);
    spaces(&mut line, 1 + right_pad);

    if row.wide != 0 {
        line.extend(b"x = ");
        line.extend(root);
        spaces(&mut line, 2 + 20_usize.saturating_sub(root.len()));
    }
    let start = line.len();
    if row.delta == 0.0 {
        line.extend(b"('exact' match)");
    } else if row.relative == 0 {
        line.extend(b"for x = ");
        line.extend(root);
    } else {
        if row.wide == 0 {
            line.extend(b"for x ");
        }
        line.extend(if row.delta < 0.0 {
            b"= T - "
        } else {
            b"= T + "
        });
        line.extend(number(row.delta.abs(), c"%.*g", 6).bytes());
    }
    let value_width = if row.relative != 0 {
        23
    } else {
        14 + row.digits as usize
    };
    let overflow = (lhs.len() + rhs.len()).saturating_sub(width);
    let value_len = line.len() - start + overflow;
    spaces(&mut line, value_width.saturating_sub(value_len));
    if row.wide != 0 {
        let ratio = if row.delta == 0.0 {
            "infinity".to_owned()
        } else if row.ratio < 100.0 {
            let tenths = (row.ratio * 10.0 + 0.5) as i32;
            format!("{}.{}", tenths / 10, tenths % 10)
        } else if row.ratio < 1e8 {
            ((row.ratio + 0.5) as i32).to_string()
        } else {
            number(row.ratio, c"%.*e", 3)
        };
        write!(line, "{:<22}", format!("(1 part in {ratio})")).unwrap();
    }
    writeln!(line, " {{{}}}", row.complexity).unwrap();
    emit(line.as_ptr(), line.len());
}
