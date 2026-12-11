//! Redundant postfix patterns and their permitted rewrites.
use std::ffi::{c_char, c_int, CStr};

unsafe extern "C" {
    fn printf(fmt: *const c_char, ...) -> c_int;
}

const SAME: u32 = 0x0001; // K K -
const ONE: u32 = 0x0002; // 1 -
const TWO: u32 = 0x0004; // 2 -
const NEG: u32 = 0x0008; // n -
const RECIP: u32 = 0x0010; // r -
const SMALL: u32 = 0x0020; // J K -   where J and K are both 5 or less
const ASCENDING: u32 = 0x0040; // J K -   where J < K
const RHS: u32 = 0x0080; // set only when filling RHS list
const SQUARE_ROOT: u32 = 0x0100; // op -   where op is 's' or 'q'
const START_ONE: u32 = 0x0200; // 1 K -
const LOG: u32 = 0x0400; // l -
const EXP: u32 = 0x0800; // E -
const PI: u32 = 0x1000; // p -
const SAME_PRODUCT: u32 = 0x2000; // K * K -
const SAME_SUM: u32 = 0x4000; // K + K -
const PLUS: u32 = 0x8000; // + -
const MUL: u32 = 0x10000; // * -
const POW: u32 = 0x20000; // ^ -
const FIRST_E: u32 = 0x40000; // e <expr> <seft_c_op>
const FIRST_ONE: u32 = 0x80000; // 1 <expr> <seft_c_op>
const FIRST_RECIP: u32 = 0x100000; // r <expr> <seft_c_op>

// A rewrite is valid only when all replacement operators can be used freely.
// Keep registration order for the rule trace. Only the two pi/trig rules
// depend on the trigonometric argument scale.
const RULES: &[(&CStr, u8, u32)] = &[
    (c"", b'x', RHS),
    (c"nr", b'n', RECIP),            // [rn] => [nr]
    (c"", b'n', NEG),                // [nn] => []
    (c"1", b'r', ONE),               // [1r] => [1]
    (c"", b'r', RECIP),              // [rr] => []
    (c"1", b's', ONE),               // [1s] => [1]
    (c"4", b's', TWO),               // [2s] => [4]
    (c"s", b's', NEG),               // [ns] => [s]
    (c"rs", b's', RECIP),            // [rs] => [sr]
    (c"4^", b's', SQUARE_ROOT),      // [qs] => []; [ss] => [4^]
    (c"1", b'q', ONE),               // [1q] => [1]
    (c"rq", b'q', RECIP),            // [rq] => [qr]
    (c"4v", b'q', SQUARE_ROOT),      // [sq] => []; [qq] => [4v]
    (c"", b'l', ONE),                // [1l] => 0
    (c"ln", b'l', RECIP),            // [rl] => [ln]
    (c"", b'l', EXP),                // [El] => []
    (c"", b'E', LOG),                // [lE] => []
    (c"Er", b'E', NEG),              // [nE] => [Er]
    (c"Sn", b'S', NEG),              // [nS] => [Sn]
    (c"C", b'C', NEG),               // [nC] => [C]
    (c"2*", b'+', SAME),             // [KK+] => [K2*]
    (c"*23456789", b'+', SMALL),     // [25+]=>[7]; [55+]=>[52*]
    (c"+", b'+', ASCENDING),         // [jK+] => [Kj+]
    (c"-", b'+', NEG),               // [n+] => [-]
    (c"", b'-', SAME),               // [KK-] => 0
    (c"1234n", b'-', SMALL),         // [JK-] => [L] or [Ln]
    (c"12345678n", b'-', ASCENDING), // [35-] => [2n]
    (c"+", b'-', NEG),               // [n-] => [+]
    (c"s", b'*', SAME),              // [KK*] => [Ks]
    (c"*", b'*', ASCENDING),         // [jK*] => [Kj*]
    (c"*", b'*', ONE),               // [1*] => []
    (c"*n", b'*', NEG),              // [n*] => [*n]
    (c"/", b'*', RECIP),             // [r*] => [/]
    (c"1", b'/', SAME),              // [KK/] => [1]
    (c"r", b'/', START_ONE),         // [1K/] => [Kr]
    (c"", b'/', ONE),                // [1/] => []
    (c"/n", b'/', NEG),              // [n/] => [/n]
    (c"*", b'/', RECIP),             // [r/] => [*]
    (c"", b'^', ONE),                // [1^] => []
    (c"s", b'^', TWO),               // [2^] => [s]
    (c"^r", b'^', NEG),              // [n^] => [^r]
    (c"1", b'^', START_ONE),         // [1K^] => [1]
    (c"v", b'^', RECIP),             // [r^] => [v]
    (c"", b'v', ONE),                // [1v] => []
    (c"q", b'v', TWO),               // [2v] => [q]
    (c"vr", b'v', NEG),              // [nv] => [vr]
    (c"1", b'v', START_ONE),         // [1Kv] => [1]
    (c"^", b'v', RECIP),             // [rv] => [^]
    (c"1", b'L', SAME),              // [KKL] => [1]
    (c"", b'L', ONE),                // [1L] => undefined
    (c"Ln", b'L', RECIP),            // [rL] => [Ln]
    (c"", b'L', START_ONE),          // [1KL] => 0
    (c"", b'S', PI),                 // [pS] => 0
    (c"1n", b'C', PI),               // [pC] => [1n]
    (c"", b'/', SAME_PRODUCT),       // [K*K/] -> []
    (c"", b'-', SAME_SUM),           // [K+K-] -> []
    (c"", b'+', PLUS),               // [ABC++] -> [AB+C+]
    (c"", b'*', MUL),                // [ABC**] -> [AB*C*]
    (c"^", b'^', MUL),               // [ABC*^] -> [AB^C^]
    (c"", b'q', POW),                // [AB^q] -> [AqB^]
    (c"es", b'E', TWO),              // [2E] => [es]
    (c"E", b'^', FIRST_E),           // [e..^] => [..E]
    (c"", b'*', FIRST_ONE),          // [1..*] => [..]
    (c"r", b'/', FIRST_ONE),         // [1../] => [..r]
    (c"", b'v', FIRST_RECIP),        // [r..v] => [..vr]
    (c"", b'^', FIRST_RECIP),        // [r..^] => [..^r]
    (c"e", b'E', ONE),               // [1E] => [e]
];

#[no_mangle]
pub extern "C" fn ries_pruning_rules(
    allowed: &[i16; 256],
    limit: i16,
    radians: i32,
    trace: i32,
    masks: &mut [u32; 256],
) {
    masks.fill(0);
    for &(required, sym, rule) in RULES {
        if rule == PI && radians == 0 {
            continue;
        }
        if required
            .to_bytes()
            .iter()
            .all(|&s| allowed[s as usize] >= limit)
        {
            masks[sym as usize] |= rule;
            if trace != 0 {
                unsafe {
                    printf(
                        c"Using rule %8s %c %4x\n".as_ptr(),
                        required.as_ptr(),
                        i32::from(sym),
                        rule,
                    );
                }
            }
        }
    }
}

fn single(last: u8) -> u32 {
    match last {
        b'1' => ONE,
        b'2' => TWO,
        b'n' => NEG,
        b'r' => RECIP,
        b's' | b'q' => SQUARE_ROOT,
        b'l' => LOG,
        b'E' => EXP,
        b'p' => PI,
        b'+' => PLUS,
        b'*' => MUL,
        b'^' => POW,
        _ => 0,
    }
}

/// # Safety
/// The caller supplies len initialized prefix bytes and len + 1 shape bytes.
#[no_mangle]
pub unsafe extern "C" fn ries_prefix_attrs(
    shape: *const u8,
    expr: *const u8,
    len: usize,
    arg1: i16,
    rhs: i32,
    trace: i32,
) -> u32 {
    let form = unsafe { std::slice::from_raw_parts(shape, len + 1) };
    let prefix = unsafe { std::slice::from_raw_parts(expr, len) };
    let mut attrs = if rhs != 0 { RHS } else { 0 };
    let Some(&last) = prefix.last() else {
        return attrs;
    };
    let suffix = &form[..len];
    let triple = suffix.ends_with(b"aca");
    let pair = suffix.ends_with(b"aa");
    if triple && prefix[len - 3] == last {
        attrs |= match prefix[len - 2] {
            b'*' => SAME_PRODUCT,
            b'+' => SAME_SUM,
            _ => 0,
        };
    }
    if let Some(&first) = prefix.get(arg1 as usize) {
        attrs |= match first {
            b'e' => FIRST_E,
            b'1' => FIRST_ONE,
            b'r' => FIRST_RECIP,
            _ => 0,
        };
    }
    if pair {
        let a = prefix[len - 2];
        if a == last {
            attrs |= SAME;
        }
        if a < b'6' && last < b'6' {
            attrs |= SMALL;
        }
        if a == b'1' {
            attrs |= START_ONE;
        }
        if a < last {
            attrs |= ASCENDING;
        }
    }
    attrs |= single(last);
    if trace != 0 {
        let print = |fmt: &CStr, bytes: &[u8]| unsafe {
            printf(fmt.as_ptr(), bytes.len() as c_int, bytes.as_ptr());
        };
        unsafe {
            printf(
                c"attributes for [%.*s)%c: ".as_ptr(),
                len as c_int,
                expr,
                i32::from(form[len]),
            );
        }
        let labels = |entries: &[(u32, &[u8])]| {
            for (bit, label) in entries {
                if attrs & bit != 0 {
                    print(c" %.*s", label);
                }
            }
        };
        if triple {
            print(c" (%.*s)", &prefix[len - 3..]);
        }
        labels(&[
            (SAME_PRODUCT, b"K*K"),
            (SAME_SUM, b"K+K"),
            (FIRST_E, b"e..<op>"),
            (FIRST_ONE, b"1..<op>"),
            (FIRST_RECIP, b"r..<op>"),
        ]);
        if pair {
            print(c" (%.*s)", &prefix[len - 2..]);
        }
        labels(&[
            (SAME, b"KK"),
            (SMALL, b"55"),
            (START_ONE, b"1K"),
            (ASCENDING, b"jK"),
        ]);
        print(c" (%.*s)", &prefix[len - 1..]);
        labels(&[
            (ONE, b"1"),
            (TWO, b"2"),
            (NEG, b"n"),
            (RECIP, b"r"),
            (LOG, b"l"),
            (EXP, b"E"),
            (PI, b"p"),
            (SQUARE_ROOT, b"sq"),
            (PLUS, b"+"),
            (MUL, b"*"),
            (POW, b"^"),
        ]);
        unsafe {
            printf(c"\n".as_ptr());
        }
    }
    attrs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruning_requires_an_unrestricted_replacement_and_correct_angle_units() {
        let mut allowed = [21; 256];
        let mut masks = [0; 256];
        ries_pruning_rules(&allowed, 21, 1, 0, &mut masks);
        assert_ne!(masks[b'S' as usize] & PI, 0);
        assert_ne!(masks[b'+' as usize] & SAME, 0);
        allowed[b'2' as usize] = 1;
        ries_pruning_rules(&allowed, 21, 0, 0, &mut masks);
        assert_eq!(masks[b'S' as usize] & PI, 0);
        assert_eq!(masks[b'+' as usize] & SAME, 0);
        assert_ne!(masks[b'x' as usize] & RHS, 0);
    }
}
