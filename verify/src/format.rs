//! Render the native converter's significant digits in RIES's CLI notation.
use std::slice;

/// # Safety
/// The C converter supplies 1..=35 ASCII digits. Output is a separate,
/// writable buffer of at least 8 bytes, including the trailing NUL.
#[no_mangle]
pub unsafe extern "C" fn ries_format_digits(
    out: *mut u8,
    length: usize,
    sign: u8,
    exponent: i32,
    digits: *const u8,
    precision: usize,
) {
    let digits = slice::from_raw_parts(digits, precision);
    let d = std::str::from_utf8(digits)
        .ok()
        .filter(|s| s.bytes().all(|c| c.is_ascii_digit()));
    let mut text = String::with_capacity(48);
    if sign != 0 {
        text.push(char::from(sign));
    }
    let end = length - 1;
    let space = end - text.len();
    if let Some(d) = d {
        let tail = d.trim_end_matches('0');
        if exponent > 0 && exponent < precision as i32 {
            let point = exponent as usize + 1;
            if space < point {
                text.push_str("fmt-err");
            } else {
                text.push_str(&d[..point]);
                // RIES spells integral multi-digit values with a trailing dot.
                text.push('.');
                text.push_str(tail.get(point..).unwrap_or(""));
            }
        } else if exponent == 0 {
            text.push_str(&d[..1]);
            if tail.len() > 1 {
                text.push('.');
                text.push_str(&tail[1..]);
            }
        } else if (-4..0).contains(&exponent) {
            if space < (1 - exponent) as usize + 1 {
                text.push_str("fmt-err");
            } else {
                text.push_str("0.");
                for _ in 1..-exponent {
                    text.push('0');
                }
                text.push_str(tail);
            }
        } else {
            let suffix = format!("e{exponent:+}");
            if space < suffix.len() + 2 {
                text.push_str("fmt-err");
            } else {
                text.push_str(&d[..1]);
                if tail.len() > 1 {
                    text.push('.');
                    text.push_str(&tail[1..]);
                }
                text.truncate(end - suffix.len());
                text.push_str(&suffix);
            }
        }
    } else {
        text.push_str("fmt-err");
    }
    let n = text.len().min(end);
    // C may supply an uninitialized destination. Only write the result bytes.
    std::ptr::copy_nonoverlapping(text.as_ptr(), out, n);
    out.add(n).write(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_digits_and_buffer_limits() {
        for (digits, e, sign, len, want) in [
            ("12000", 1, 0, 16, "12."),
            ("00000", 0, b'+', 16, "+0"),
            ("12300", -4, b'-', 16, "-0.000123"),
            ("12345", -5, 0, 16, "1.2345e-5"),
            ("12345", 120, 0, 8, "1.e+120"),
        ] {
            let mut result = [0xa5; 18];
            unsafe {
                ries_format_digits(
                    result.as_mut_ptr(),
                    len,
                    sign,
                    e,
                    digits.as_ptr(),
                    digits.len(),
                );
            }
            assert_eq!(&result[..want.len()], want.as_bytes());
            assert_eq!(result[want.len()], 0);
            assert!(result[len..].iter().all(|&byte| byte == 0xa5));
        }
    }
}
