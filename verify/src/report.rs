//! Byte-oriented report layout, including user-defined symbol names.
use std::ffi::{c_char, c_int, CStr};
use std::io::Write;

pub(super) type Output = extern "C" fn(*const u8, usize);

unsafe extern "C" {
    fn snprintf(out: *mut c_char, n: usize, format: *const c_char, ...) -> c_int;
}

// Match the native printf rules for significant digits, exponent signs and rounding.
pub(super) fn number(x: f64, format: &CStr, precision: c_int) -> String {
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

pub(super) fn spaces(line: &mut Vec<u8>, n: usize) {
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

#[repr(C)]
pub struct Legend {
    definitions: [*const c_char; 256],
    atan1: c_int,
    atan2: c_int,
    radians: c_int,
    trig_units: f64,
}

impl Legend {
    unsafe fn print(&self, out: &mut Vec<u8>) {
        let mut definitions = self.definitions;
        let atan = &mut definitions[b'A' as usize];
        if !atan.is_null() {
            if self.atan2 == 0 {
                *atan = std::ptr::null();
            }
            if self.atan1 != 0 {
                definitions[0] =
                    c"atan2(s) = Angle of ray from origin through point (1,s)".as_ptr();
            }
        }
        let mut pending: Vec<_> = definitions
            .into_iter()
            .filter(|p| !p.is_null())
            .map(|p| CStr::from_ptr(p).to_bytes())
            .filter(|s| !s.is_empty())
            .collect();
        // The longest definition that fits wins. Equal lengths retain symbol order.
        pending.sort_by_key(|s| std::cmp::Reverse(s.len()));
        if !pending.is_empty() {
            out.push(b'\n');
        }
        let mut room: usize = 77;
        while !pending.is_empty() {
            if let Some(i) = pending.iter().position(|s| s.len() < room || room == 77) {
                let s = pending.remove(i);
                out.extend(b"  ");
                out.extend(s);
                room = room.saturating_sub(2 + s.len());
            } else {
                out.push(b'\n');
                room = 77;
            }
        }
        if room != 77 {
            out.push(b'\n');
        }
        if self.trig_units != 0.0 {
            let units = if self.radians != 0 {
                "2 pi".into()
            } else {
                number(self.trig_units, c"%.*g", 6)
            };
            writeln!(
                out,
                "  For the trig functions, {units} units are a full circle."
            )
            .unwrap();
        }
    }
}

#[repr(C)]
pub struct SearchStats {
    complexity: [c_int; 2],
    pruned: [f64; 2],
    generated: [f64; 3],
    seconds: f64,
    retained: [i64; 2],
    memory_kib: i64,
    memory_bytes: u64,
    verifications: u64,
    comparisons: u64,
}

fn count(x: f64, width: c_int) -> String {
    let digits = width - i32::from(x < 0.0);
    let s = number(x, c"%.*g", digits);
    if s.contains(['e', 'E']) {
        number(x, c"%.*e", digits - 6)
    } else if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

impl SearchStats {
    fn print(&self, out: &mut Vec<u8>) {
        let [l, r] = self.complexity;
        let [lp, rp] = self.pruned;
        let [lg, rg, generated] = self.generated;
        let [li, ri] = self.retained;
        out.extend(b"\n                         --LHS--      --RHS--      -Total-\n");
        writeln!(out, "     max complexity: {l:11}  {r:11}  {:11}", l + r).unwrap();
        writeln!(
            out,
            "          dead-ends: {:>11}  {:>11}  {:>11}  Time: {}",
            count(lp, 11),
            count(rp, 11),
            count(lp + rp, 11),
            number(self.seconds, c"%.*f", 3)
        )
        .unwrap();
        writeln!(
            out,
            "        expressions: {:>11}  {:>11}  {:>11}",
            count(lg, 11),
            count(rg, 11),
            count(generated, 11)
        )
        .unwrap();
        write!(
            out,
            "           distinct: {li:11}  {ri:11}  {:11}  Memory: ",
            li + ri
        )
        .unwrap();
        if self.memory_kib > 1024 {
            writeln!(out, "{}KiB", self.memory_kib).unwrap();
        } else {
            writeln!(out, "{} B", self.memory_bytes).unwrap();
        }
        writeln!(out, "     verification calls: {}\n", self.verifications).unwrap();
        writeln!(out, "        Pair comparisons: {}", self.comparisons).unwrap();
        let pairs = li as f64 * ri as f64;
        write!(
            out,
            "        Possible retained pairs:   {:>20}",
            count(pairs, 20)
        )
        .unwrap();
        if pairs > 9999.0 {
            write!(out, " ({})", number(pairs, c"%.*g", 4)).unwrap();
        }
        out.push(b'\n');
    }
}

#[no_mangle]
pub unsafe extern "C" fn ries_print_summary(
    exact: c_int,
    roundoff: c_int,
    legend: Option<&Legend>,
    stats: Option<&SearchStats>,
    emit: Output,
) {
    let mut out = Vec::new();
    if exact != 0 {
        out.extend(b"\n  NOTE: 'exact' match may result from floating-point roundoff error.\n");
    }
    if roundoff != 0 {
        out.extend(b"\n  NOTE: Some values will have lost significance in the last one or\n  two digits due to round-off during intermediate calculations.\n");
    }
    if let Some(legend) = legend {
        legend.print(&mut out);
    }
    if let Some(stats) = stats {
        stats.print(&mut out);
    }
    emit(out.as_ptr(), out.len());
}

#[no_mangle]
pub extern "C" fn ries_print_progress(generated: f64, seconds: f64, emit: Output) {
    let msg = format!(
        "  Still searching: {:>11} expr and {} sec so far...     \r",
        count(generated, 11),
        number(seconds, c"%.*f", 3)
    );
    emit(msg.as_ptr(), msg.len());
}

#[no_mangle]
pub extern "C" fn ries_print_help(emit: Output) {
    let text = b"Usage:
  ries [options] target-value

Target value is required and may be any number. Options include:
  -l3   Search further (``level-3 search'')
  -x    Show matched values as ``x = value'' rather than ``x = T + epsilon''
  -s    (Sort of) solve by transforming to ``x = ...'' form
  -N+-/ Do not use symbols +, - or /
  -S    Show list of all available symbols
  -l    Restrict to Liouvillian solutions
  -a    Restrict to algebraic solutions
  -c    Restrict to ``constructible'' (straightedge and compass) solutions
  -r    Restrict to rational solutions (-re for exact match)
  -i    Restrict to integer solutions (-ie for exact match)

There are many more options; get the full manual at mrob.com/ries
";
    emit(text.as_ptr(), text.len());
}

#[no_mangle]
pub unsafe extern "C" fn ries_print_version(
    version: *const c_char,
    precision: *const c_char,
    nominal: c_int,
    usable: c_int,
    max_len: c_int,
    profile: *const c_char,
    math_details: Option<extern "C" fn()>,
    emit: Output,
) {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "Intel-64",
        "x86" => "Intel-32",
        "powerpc" | "powerpc64" => "PowerPC",
        _ => "Unknown",
    };
    let mathlib = if math_details.is_some() {
        "stand-alone"
    } else {
        "standard"
    };
    // These two names are build constants. Profile paths and symbol names are raw bytes.
    let version = CStr::from_ptr(version).to_string_lossy();
    let precision = CStr::from_ptr(precision).to_string_lossy();
    let mut out = format!(
        "ries version of {version}, Copyright (C) 2000-2026 Robert P. Munafo
  architecture: {arch}
  precision: {precision} ({nominal} nominal, {usable} usable)
  mathlib: {mathlib}
  candidate verification: Rust/MPFR (at least 256 bits)
  MAX_ELEN == {max_len}
"
    )
    .into_bytes();
    if !profile.is_null() {
        out.extend(b"  profile: ");
        out.extend(CStr::from_ptr(profile).to_bytes());
        out.push(b'\n');
    }
    if let Some(details) = math_details {
        out.push(b'\n');
        emit(out.as_ptr(), out.len());
        out.clear();
        details();
    }
    out.extend(b"\nRIES is provided under the GPL license v3. Source code at mrob.com/ries\nThis is free software; see the source for copying conditions.  There is NO\nwarranty; not even for MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.\n");
    emit(out.as_ptr(), out.len());
}

#[repr(C)]
pub struct SymbolInfo {
    effect: u8,
    weight: i16,
    name: *const c_char,
    description: *const c_char,
}

#[no_mangle]
pub unsafe extern "C" fn ries_print_symbols(symbols: &[SymbolInfo; 256], emit: Output) {
    let mut out = Vec::new();
    for (effect, title) in [
        (b'a', "Explicit values"),
        (b'b', "Functions of one argument"),
        (b'c', "Functions of two arguments"),
    ] {
        writeln!(out, "{title}:\n sym seft wght name description").unwrap();
        for (op, sym) in symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| s.effect == effect)
        {
            out.extend([b' ', b' ', op as u8]);
            write!(out, "    {}   {:2}   ", effect as char, sym.weight).unwrap();
            let name = CStr::from_ptr(sym.name).to_bytes();
            out.extend(name);
            spaces(&mut out, 4_usize.saturating_sub(name.len()));
            if !sym.description.is_null() {
                out.push(b' ');
                out.extend(CStr::from_ptr(sym.description).to_bytes());
            }
            out.push(b'\n');
        }
        out.push(b'\n');
    }
    emit(out.as_ptr(), out.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_switch_to_scientific_notation_when_the_field_is_full() {
        for (n, width, printed) in [
            (10_000_000_001.0, 11, "10000000001"),
            (100_000_000_000.0, 11, "1.00000e+11"),
            (1.28e22, 20, "1.28000000000000e+22"),
        ] {
            assert_eq!(count(n, width), printed);
        }
    }

    #[test]
    fn legend_packs_definitions_in_symbol_order_on_ties() {
        let mut legend = Legend {
            definitions: [std::ptr::null(); 256],
            atan1: 1,
            atan2: 0,
            radians: 1,
            trig_units: std::f64::consts::TAU,
        };
        for (op, def) in [(b'A', c"atan2(s,c)"), (b'C', c"cos"), (b'S', c"sin")] {
            legend.definitions[op as usize] = def.as_ptr();
        }
        let mut out = Vec::new();
        unsafe {
            legend.print(&mut out);
        }
        assert_eq!(out, b"\n  atan2(s) = Angle of ray from origin through point (1,s)  cos  sin\n  For the trig functions, 2 pi units are a full circle.\n");
    }
}
