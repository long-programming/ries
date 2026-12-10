//! RIES accepts a signed decimal, with an optional exponent. The last
//! mantissa digit sets the width of a --match-all-digits interval.
use std::ffi::{c_char, CStr};

pub(super) struct Decimal {
    pub text: String,
    pub unit_exponent: i64,
    last_digit: usize,
}

impl Decimal {
    pub fn parse(input: &str) -> Option<Self> {
        let text = input.replace(' ', "").replace(',', ".");
        let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((&text, "0"));
        let unsigned = mantissa.strip_prefix(['+', '-']).unwrap_or(mantissa);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let last_digit = mantissa.rfind(|c: char| c.is_ascii_digit())?;
        let unit_exponent = exponent
            .parse::<i64>()
            .ok()?
            .checked_sub(i64::try_from(fraction.len()).ok()?)?;
        Some(Self {
            text,
            unit_exponent,
            last_digit,
        })
    }
}

/// Call C only for rounding into its native double or long double.
/// # Safety
/// Input must be NUL-terminated. The callback may modify its temporary
/// string during the call and must not retain the pointer.
#[no_mangle]
pub unsafe extern "C" fn ries_parse_decimal(
    input: *const c_char,
    native: unsafe extern "C" fn(*mut c_char, usize) -> i32,
) -> i32 {
    let Ok(input) = CStr::from_ptr(input).to_str() else {
        return 0;
    };
    let Some(decimal) = Decimal::parse(input) else {
        return 0;
    };
    let mut bytes = decimal.text.into_bytes();
    bytes.push(0);
    native(bytes.as_mut_ptr().cast(), decimal.last_digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_place_of_the_last_mantissa_digit() {
        for (text, exponent, digit) in [
            (" +0,12 0E+2 ", -1, b'0'),
            ("-001.", 0, b'1'),
            (",0200e-7", -11, b'0'),
            ("3e008", 8, b'3'),
        ] {
            let d = Decimal::parse(text).unwrap();
            assert_eq!(d.unit_exponent, exponent);
            assert_eq!(d.text.as_bytes()[d.last_digit], digit);
        }
    }

    #[test]
    fn requires_a_complete_decimal() {
        for s in [
            "",
            "+",
            ".",
            "-.e1",
            "1.2.3",
            "1,2.3",
            "1e",
            "1e+",
            "1e1e2",
            "12x",
            "1_2",
            "0x1p2",
            "NaN",
            "1e99999999999999999999",
        ] {
            assert!(Decimal::parse(s).is_none(), "{s}");
        }
    }
}
