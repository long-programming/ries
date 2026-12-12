//! Redundant postfix patterns and their permitted rewrites.
#![forbid(unsafe_code)]
use crate::report::diag;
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
const RULES: &[(&str, u8, u32)] = &[
    ("", b'x', RHS),
    ("nr", b'n', RECIP),            // [rn] => [nr]
    ("", b'n', NEG),                // [nn] => []
    ("1", b'r', ONE),               // [1r] => [1]
    ("", b'r', RECIP),              // [rr] => []
    ("1", b's', ONE),               // [1s] => [1]
    ("4", b's', TWO),               // [2s] => [4]
    ("s", b's', NEG),               // [ns] => [s]
    ("rs", b's', RECIP),            // [rs] => [sr]
    ("4^", b's', SQUARE_ROOT),      // [qs] => []; [ss] => [4^]
    ("1", b'q', ONE),               // [1q] => [1]
    ("rq", b'q', RECIP),            // [rq] => [qr]
    ("4v", b'q', SQUARE_ROOT),      // [sq] => []; [qq] => [4v]
    ("", b'l', ONE),                // [1l] => 0
    ("ln", b'l', RECIP),            // [rl] => [ln]
    ("", b'l', EXP),                // [El] => []
    ("", b'E', LOG),                // [lE] => []
    ("Er", b'E', NEG),              // [nE] => [Er]
    ("Sn", b'S', NEG),              // [nS] => [Sn]
    ("C", b'C', NEG),               // [nC] => [C]
    ("2*", b'+', SAME),             // [KK+] => [K2*]
    ("*23456789", b'+', SMALL),     // [25+]=>[7]; [55+]=>[52*]
    ("+", b'+', ASCENDING),         // [jK+] => [Kj+]
    ("-", b'+', NEG),               // [n+] => [-]
    ("", b'-', SAME),               // [KK-] => 0
    ("1234n", b'-', SMALL),         // [JK-] => [L] or [Ln]
    ("12345678n", b'-', ASCENDING), // [35-] => [2n]
    ("+", b'-', NEG),               // [n-] => [+]
    ("s", b'*', SAME),              // [KK*] => [Ks]
    ("*", b'*', ASCENDING),         // [jK*] => [Kj*]
    ("*", b'*', ONE),               // [1*] => []
    ("*n", b'*', NEG),              // [n*] => [*n]
    ("/", b'*', RECIP),             // [r*] => [/]
    ("1", b'/', SAME),              // [KK/] => [1]
    ("r", b'/', START_ONE),         // [1K/] => [Kr]
    ("", b'/', ONE),                // [1/] => []
    ("/n", b'/', NEG),              // [n/] => [/n]
    ("*", b'/', RECIP),             // [r/] => [*]
    ("", b'^', ONE),                // [1^] => []
    ("s", b'^', TWO),               // [2^] => [s]
    ("^r", b'^', NEG),              // [n^] => [^r]
    ("1", b'^', START_ONE),         // [1K^] => [1]
    ("v", b'^', RECIP),             // [r^] => [v]
    ("", b'v', ONE),                // [1v] => []
    ("q", b'v', TWO),               // [2v] => [q]
    ("vr", b'v', NEG),              // [nv] => [vr]
    ("1", b'v', START_ONE),         // [1Kv] => [1]
    ("^", b'v', RECIP),             // [rv] => [^]
    ("1", b'L', SAME),              // [KKL] => [1]
    ("", b'L', ONE),                // [1L] => undefined
    ("Ln", b'L', RECIP),            // [rL] => [Ln]
    ("", b'L', START_ONE),          // [1KL] => 0
    ("", b'S', PI),                 // [pS] => 0
    ("1n", b'C', PI),               // [pC] => [1n]
    ("", b'/', SAME_PRODUCT),       // [K*K/] -> []
    ("", b'-', SAME_SUM),           // [K+K-] -> []
    ("", b'+', PLUS),               // [ABC++] -> [AB+C+]
    ("", b'*', MUL),                // [ABC**] -> [AB*C*]
    ("^", b'^', MUL),               // [ABC*^] -> [AB^C^]
    ("", b'q', POW),                // [AB^q] -> [AqB^]
    ("es", b'E', TWO),              // [2E] => [es]
    ("E", b'^', FIRST_E),           // [e..^] => [..E]
    ("", b'*', FIRST_ONE),          // [1..*] => [..]
    ("r", b'/', FIRST_ONE),         // [1../] => [..r]
    ("", b'v', FIRST_RECIP),        // [r..v] => [..vr]
    ("", b'^', FIRST_RECIP),        // [r..^] => [..^r]
    ("e", b'E', ONE),               // [1E] => [e]
];

pub fn pruning_rules(allowed: &[i16; 256], limit: i16, radians: bool, trace: bool) -> [u32; 256] {
    let mut masks = [0; 256];
    for &(required, sym, rule) in RULES {
        if rule == PI && !radians {
            continue;
        }
        if required
            .as_bytes()
            .iter()
            .all(|&s| allowed[s as usize] >= limit)
        {
            masks[sym as usize] |= rule;
            if trace {
                diag(format!(
                    "Using rule {required:>8} {} {rule:4x}\n",
                    char::from(sym)
                ));
            }
        }
    }
    masks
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

pub(super) fn prefix_attrs(form: &[u8], prefix: &[u8], arg1: i16, rhs: bool, trace: bool) -> u32 {
    let len = prefix.len();
    let mut attrs = if rhs { RHS } else { 0 };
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
    if trace {
        diag(format!(
            "attributes for [{}){}: ",
            String::from_utf8_lossy(prefix),
            char::from(form[len])
        ));
        let suffix = |n| {
            diag(" (");
            diag(&prefix[len - n..]);
            diag(")");
        };
        let labels = |entries: &[(u32, &[u8])]| {
            for (bit, label) in entries {
                if attrs & bit != 0 {
                    diag(" ");
                    diag(label);
                }
            }
        };
        if triple {
            suffix(3);
        }
        labels(&[
            (SAME_PRODUCT, b"K*K"),
            (SAME_SUM, b"K+K"),
            (FIRST_E, b"e..<op>"),
            (FIRST_ONE, b"1..<op>"),
            (FIRST_RECIP, b"r..<op>"),
        ]);
        if pair {
            suffix(2);
        }
        labels(&[
            (SAME, b"KK"),
            (SMALL, b"55"),
            (START_ONE, b"1K"),
            (ASCENDING, b"jK"),
        ]);
        suffix(1);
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
        diag("\n");
    }
    attrs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruning_requires_an_unrestricted_replacement_and_correct_angle_units() {
        let mut allowed = [21; 256];
        let masks = pruning_rules(&allowed, 21, true, false);
        assert_ne!(masks[b'S' as usize] & PI, 0);
        assert_ne!(masks[b'+' as usize] & SAME, 0);
        allowed[b'2' as usize] = 1;
        let masks = pruning_rules(&allowed, 21, false, false);
        assert_eq!(masks[b'S' as usize] & PI, 0);
        assert_eq!(masks[b'+' as usize] & SAME, 0);
        assert_ne!(masks[b'x' as usize] & RHS, 0);
    }
}
