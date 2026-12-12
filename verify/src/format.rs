//! Extract decimal digits in the selected search precision and render the CLI notation.
use crate::{
    native::powi,
    scalar::{native_precision, Machine, Real},
    stack::Raw,
};

/// # Safety
/// The value matches the selected native precision. The caller provides a
/// separate writable buffer of length bytes, which may be uninitialized.
#[no_mangle]
pub unsafe extern "C" fn ries_format_native(
    m: &Machine,
    out: *mut u8,
    length: i32,
    sign: u8,
    precision: i32,
    value: &Raw,
) {
    if length <= 0 {
        return;
    }
    let len = length as usize;
    let text = if len < 8 {
        "!".repeat(len - 1)
    } else {
        native_precision!(
            m,
            N,
            render(
                m,
                N::load(*value, m),
                len,
                sign,
                precision.clamp(1, 35) as usize
            )
        )
    };
    std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len());
    out.add(text.len()).write(0);
}

pub(crate) fn render<N: Real>(
    m: &Machine,
    value: N,
    len: usize,
    flag: u8,
    precision: usize,
) -> String {
    let num = |x| N::new(x, m);
    let sign = if value < num(0.) {
        b'-'
    } else if flag == b'+' {
        b'+'
    } else {
        0
    };
    let mut r = value.abs();
    if r >= num(f64::INFINITY) {
        return if sign == b'-' { "-inf" } else { "+inf" }.into();
    }
    if r.double().is_nan() {
        return "NaN".into();
    }
    if r == num(0.) {
        return format_digits(len, sign, 0, b"0");
    }

    // Scale very small numbers in two steps to keep the power representable.
    let mut e = r.math(b'g', r, m).double() as i32;
    let one = num(1.);
    let ten = num(10.);
    let power = |n| powi(ten, n, one);
    r = match e {
        ..=-301 => r * power(300) / power(e + 300),
        -300..=-1 => r * power(-e),
        0 => r,
        _ => r / power(e),
    };
    if r >= ten {
        r = r / ten;
        e += 1;
    } else if r < one {
        r = r * ten;
        e -= 1;
    }
    if !(r >= one && r < ten) {
        return "fmt-err".into();
    }

    let mut buf = [b'0'; 36];
    for digit in &mut buf[..=precision] {
        let mut d = r.double() as u8;
        // Narrowing a value just below an integer can round up to it.
        if r < num(f64::from(d)) {
            d -= 1;
        }
        *digit += d;
        r = (r - num(f64::from(d))) * ten;
    }
    let (digits, guard) = buf.split_at_mut(precision);
    if guard[0] >= b'5' {
        if let Some(i) = digits.iter().rposition(|&c| c < b'9') {
            digits[i] += 1;
            digits[i + 1..].fill(b'0');
        } else {
            digits.fill(b'0');
            digits[0] = b'1';
            e += 1;
        }
    }
    format_digits(len, sign, e, digits)
}

fn format_digits(length: usize, sign: u8, exponent: i32, digits: &[u8]) -> String {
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
        if exponent > 0 && exponent < digits.len() as i32 {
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
    text.truncate(end);
    text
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
            assert_eq!(format_digits(len, sign, e, digits.as_bytes()), want);
        }
    }
}
