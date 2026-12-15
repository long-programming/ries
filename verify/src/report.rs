//! Byte-oriented report layout, including user-defined symbol names.
use std::ffi::{c_int, CStr};
use std::io::Write;

pub(super) type Output = fn(&[u8]);

// Symbol names and profile paths need not be UTF-8.
pub fn emit(text: &[u8]) {
    let _ = std::io::stdout().lock().write_all(text);
}

pub fn diag(text: impl AsRef<[u8]>) {
    emit(text.as_ref());
}

pub fn short(x: f64) -> String {
    number(x, 6)
}

// Match the native printf rules for significant digits, exponent signs and rounding.
pub fn number(x: f64, precision: c_int) -> String {
    formatted(x, c"%.*g", precision)
}

fn formatted(x: f64, format: &CStr, precision: c_int) -> String {
    let mut buf = [0u8; 64];
    unsafe {
        libc::snprintf(
            buf.as_mut_ptr().cast(),
            buf.len(),
            format.as_ptr(),
            precision,
            x,
        );
    }
    CStr::from_bytes_until_nul(&buf)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

pub(super) fn spaces(line: &mut Vec<u8>, n: usize) {
    line.resize(line.len() + n, b' ');
}

pub(super) fn print_match(
    row: &crate::Promotion,
    [lhs, rhs]: [&[u8]; 2],
    root: &[u8],
    delta: f64,
    ratio: f64,
    cost: i32,
) {
    let equals = row.equals;
    let width = row.width;
    let right_slot = width - width / if row.favor_rhs { 8 } else { 2 };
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

    if row.wide {
        line.extend(b"x = ");
        line.extend(root);
        // Reserve the digits plus a possible sign and decimal point.
        let root_width = (row.digits + 2).max(20);
        spaces(&mut line, 2 + root_width.saturating_sub(root.len()));
    }
    let start = line.len();
    if delta == 0.0 && row.uses_catalog() {
        line.extend(b"(decimal match)");
    } else if delta == 0.0 {
        line.extend(b"('exact' match)");
    } else if !row.relative {
        line.extend(b"for x = ");
        line.extend(root);
    } else {
        if !row.wide {
            line.extend(b"for x ");
        }
        line.extend(if delta < 0.0 { b"= T - " } else { b"= T + " });
        line.extend(number(delta.abs(), 6).bytes());
    }
    let value_width = if row.relative { 23 } else { 14 + row.digits };
    let overflow = (lhs.len() + rhs.len()).saturating_sub(width);
    let value_len = line.len() - start + overflow;
    spaces(&mut line, value_width.saturating_sub(value_len));
    if row.wide {
        let ratio = if delta == 0.0 {
            "infinity".to_owned()
        } else if ratio < 100.0 {
            let tenths = (ratio * 10.0 + 0.5) as i32;
            format!("{}.{}", tenths / 10, tenths % 10)
        } else if ratio < 1e8 {
            ((ratio + 0.5) as i32).to_string()
        } else {
            formatted(ratio, c"%.*e", 3)
        };
        write!(line, "{:<22}", format!("(1 part in {ratio})")).unwrap();
    }
    writeln!(line, " {{{}}}", cost).unwrap();
    (row.emit)(&line);
}

pub struct Legend {
    pub definitions: [Option<&'static CStr>; 256],
    pub atan1: c_int,
    pub atan2: c_int,
    pub radians: c_int,
    pub trig_units: f64,
}

impl Legend {
    fn print(&self, out: &mut Vec<u8>) {
        let mut definitions = self.definitions;
        let atan = &mut definitions[b'A' as usize];
        if atan.is_some() {
            if self.atan2 == 0 {
                *atan = None;
            }
            if self.atan1 != 0 {
                definitions[0] = Some(c"atan2(s) = Angle of ray from origin through point (1,s)");
            }
        }
        let mut pending: Vec<_> = definitions
            .into_iter()
            .flatten()
            .map(CStr::to_bytes)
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
                number(self.trig_units, 6)
            };
            writeln!(
                out,
                "  For the trig functions, {units} units are a full circle."
            )
            .unwrap();
        }
    }
}

pub struct SearchStats {
    pub threads_used: usize,
    pub complexity: [c_int; 2],
    pub pruned: [f64; 2],
    pub generated: [f64; 3],
    pub seconds: f64,
    pub retained: [libc::c_long; 2],
    pub memory_kib: i64,
    pub memory_bytes: u64,
    pub verifications: u64,
    pub comparisons: u64,
}

fn count(x: f64, width: c_int) -> String {
    let digits = width - i32::from(x < 0.0);
    let s = number(x, digits);
    if s.contains(['e', 'E']) {
        formatted(x, c"%.*e", digits - 6)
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
            formatted(self.seconds, c"%.*f", 3)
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
            write!(out, " ({})", number(pairs, 4)).unwrap();
        }
        out.push(b'\n');
    }
}

pub fn print_summary(
    exact: bool,
    roundoff: bool,
    legend: Option<&Legend>,
    stats: Option<&SearchStats>,
    emit: Output,
) {
    let mut out = Vec::new();
    if exact {
        out.extend(b"\n  NOTE: 'exact' match may result from floating-point roundoff error.\n");
    }
    if roundoff {
        out.extend(b"\n  NOTE: Some values will have lost significance in the last one or\n  two digits due to round-off during intermediate calculations.\n");
    }
    if let Some(legend) = legend {
        legend.print(&mut out);
    }
    if let Some(stats) = stats {
        stats.print(&mut out);
    }
    emit(&out);
}

pub fn print_progress(generated: f64, seconds: f64, emit: Output) {
    let msg = format!(
        "  Still searching: {:>11} expr and {} sec so far...     \r",
        count(generated, 11),
        formatted(seconds, c"%.*f", 3)
    );
    emit(msg.as_bytes());
}

pub fn print_help(emit: Output) {
    let text = b"Usage:
  ries [options] target-value

Target value is required and may be any number. Options include:
  -l3   Search further (``level-3 search'')
  --list-constants   List optional constants, digits, codes and sources
  --constants NAMES  Add comma-separated names or all (default none)
  --relations        Search selected pairs (default core set, -l-1)
  --relations-tsv    Tab-separated evidence. Use --constants catalog for all pairs
  --threads N   Use up to N threads for expression generation (default 1)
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
    emit(text);
}

pub fn print_version(
    precision: &str,
    nominal: c_int,
    usable: c_int,
    max_len: c_int,
    profile: Option<&CStr>,
    emit: Output,
) {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "Intel-64",
        "x86" => "Intel-32",
        "powerpc" | "powerpc64" => "PowerPC",
        _ => "Unknown",
    };
    let version = "2026 May 06";
    let mut out = format!(
        "ries version of {version}, Copyright (C) 2000-2026 Robert P. Munafo
  architecture: {arch}
  precision: {precision} ({nominal} nominal, {usable} usable)
  mathlib: standard
  candidate verification: Rust/MPFR (at least 256 bits)
  MAX_ELEN == {max_len}
"
    )
    .into_bytes();
    if let Some(profile) = profile {
        out.extend(b"  profile: ");
        out.extend(profile.to_bytes());
        out.push(b'\n');
    }
    out.extend(b"\nRIES is provided under the GPL license v3. Source code at mrob.com/ries\nThis is free software; see the source for copying conditions.  There is NO\nwarranty; not even for MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.\n");
    emit(&out);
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
            definitions: [None; 256],
            atan1: 1,
            atan2: 0,
            radians: 1,
            trig_units: std::f64::consts::TAU,
        };
        for (op, def) in [(b'A', c"atan2(s,c)"), (b'C', c"cos"), (b'S', c"sin")] {
            legend.definitions[op as usize] = Some(def);
        }
        let mut out = Vec::new();
        legend.print(&mut out);
        assert_eq!(out, b"\n  atan2(s) = Angle of ray from origin through point (1,s)  cos  sin\n  For the trig functions, 2 pi units are a full circle.\n");
    }
}
