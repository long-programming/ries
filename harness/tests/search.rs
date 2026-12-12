use ries_harness::{
    binary, candidates, command, generated, oracle, search_args, search_text, Case, GAUSSIAN,
    NEIGHBORS,
};
use rug::{float::Constant, Float};
use std::{env, path::Path, process::Output};

fn run(bin: &Path, args: &[&str]) -> Output {
    command(bin)
        .args(args)
        .output()
        .expect("cannot run the RIES binary; run make test")
}

fn search(bin: &Path, case: &Case) -> String {
    let out = run(bin, &search_args(case));
    search_text(&out).unwrap().to_owned()
}

fn double_binary() -> std::path::PathBuf {
    env::var_os("RIES_DOUBLE_BIN")
        .map(Into::into)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ries-double"))
}

fn usable_digits(bin: &Path) -> usize {
    let version = run(bin, &["--version"]);
    let version = String::from_utf8(version.stdout).unwrap();
    version
        .lines()
        .find_map(|s| s.strip_suffix(" usable)"))
        .unwrap()
        .split_whitespace()
        .last()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn startup_constants_match_independent_decimal_references() {
    for bin in [binary(), double_binary()] {
        let out = run(&bin, &["-Dz", "1", "--eval-expression", "p"]);
        let text = search_text(&out).unwrap();
        for name in ["phi", "e", "pi"] {
            assert!(
                text.lines()
                    .any(|l| l.starts_with(&format!("init_num: k_{name} "))
                        && l.ends_with(" diff 0")),
                "{text}"
            );
        }
    }
}

#[test]
fn decimal_output_carries_across_powers_of_ten_and_scales_small_values() {
    for bin in [binary(), double_binary()] {
        for (input, expected) in [
            ("9.9999999999999999999999999999999999999", "10."),
            ("1e-301", "1e-301"),
        ] {
            let out = run(&bin, &[input, "--eval-expression", "x"]);
            let trace = search_text(&out).unwrap();
            assert!(trace.contains(&format!("[x] = {expected};")), "{trace}");
        }
    }
}

#[test]
fn canonical_reduction_respects_a_digit_already_used_in_the_expression() {
    for bin in [binary(), double_binary()] {
        let out = run(
            &bin,
            &[
                "2.50631415926",
                "-l-3",
                "-Sx12nr*/+",
                "-O2",
                "--canon-reduction",
                "nr25",
                "-DFf",
            ],
        );
        let trace = search_text(&out).unwrap();
        assert!(trace.contains("el 1 [2] val=2, dv=0"));
        assert!(trace.contains("[11+2/] val=1, dv=0"));
        assert!(!trace.contains("[22/]"));
    }
}

#[test]
fn canonical_division_reports_the_numeric_class_instead_of_stack_depth() {
    for bin in [binary(), double_binary()] {
        let out = run(
            &bin,
            &["2.50631415926", "-l-3", "--canon-reduction", "nr25", "-Df"],
        );
        let trace = search_text(&out).unwrap();
        assert!(trace.contains("[22/] val=1, dv=0, tg 6"), "{trace}");
    }
}

#[test]
fn newton_refines_the_same_root_with_and_without_postfix_cancellation() {
    for bin in [binary(), double_binary()] {
        let mut args = vec!["2.141592653", "-l-2", "--canon-reduction", "nr25", "-DnQ"];
        let reduced = run(&bin, &args);
        args.push("--no-canon-simplify");
        let full = run(&bin, &args);
        let first_root = |out: &Output, prefix: &str| {
            let trace = search_text(out).unwrap();
            let (_, steps) = trace.split_once("cv.simplify: [x1+2/]=[p2/]\n").unwrap();
            assert!(steps.starts_with(prefix), "{steps}");
            let first = steps.split("cv.simplify:").next().unwrap();
            let root = first.split_once("converged precisely on ").unwrap().1;
            root.lines().next().unwrap().to_owned()
        };
        let root = first_root(&reduced, "  remove shared trailing [2/]\nnewton RHS [p]");
        assert!(root.starts_with("2.14159265358979"), "{root}");
        assert_eq!(root, first_root(&full, "newton RHS [p2/]"));
    }
}

#[test]
fn target_and_constant_classes_follow_the_selected_restriction() {
    for bin in [binary(), double_binary()] {
        for (x, tag) in [("2", "int"), ("2.25", "rat"), ("2.125", "alg")] {
            let out = run(&bin, &["-a", x, "--eval-expression", "x", "p", "e", "f"]);
            let text = search_text(&out).unwrap();
            for (op, class) in [("x", tag), ("p", "alg"), ("e", "alg"), ("f", "cons")] {
                assert!(
                    text.lines()
                        .any(|line| line.starts_with(&format!("[{op}] = "))
                            && line.contains(&format!(" {class}, complexity"))),
                    "{text}"
                );
            }
        }
    }
}

#[test]
fn postfix_square_uses_the_selected_native_precision() {
    for bin in [binary(), double_binary()] {
        let expected = if usable_digits(&bin) == 15 {
            "1;"
        } else {
            "1.000000000000000"
        };
        let out = run(&bin, &["1.0000000000000000555", "--eval-expression", "xs"]);
        let row = search_text(&out)
            .unwrap()
            .lines()
            .find(|s| s.starts_with("[xs] = "))
            .unwrap();
        assert!(row.starts_with(&format!("[xs] = {expected}")), "{row}");
        assert!(row.contains("d/dx = 2 "), "{row}");
    }
}

#[test]
fn lambert_w_uses_the_principal_branch_and_checks_the_domain() {
    for bin in [binary(), double_binary()] {
        for (x, expr, expected, dx) in [
            ("2", "xW", "0.85260550201372", 0.2301098375),
            ("-0.35", "xW", "-0.71663881645607", 7.225899645),
            ("1", "x1-W", "0;", 1.0),
            ("1", "eW", "1;", 0.0),
        ] {
            let out = run(&bin, &[x, "--eval-expression", expr]);
            let row = search_text(&out)
                .unwrap()
                .lines()
                .find(|l| l.starts_with('['))
                .unwrap();
            assert!(row.starts_with(&format!("[{expr}] = {expected}")), "{row}");
            let d: f64 = row
                .split_once("d/dx = ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap();

            assert!((d - dx).abs() < 5e-7, "{row}");
        }
        let out = run(&bin, &["--eval-expression", "1nW"]);
        assert!(search_text(&out)
            .unwrap()
            .contains("Lambert W outside its real domain"));
        let out = run(&bin, &["-Sx2W", "-F0", "-n1", "0.85260550201372549"]);
        assert!(search_text(&out).unwrap().contains("x = 2W"));
    }
}

#[test]
fn exponential_handles_negative_inputs_and_checks_significance() {
    for bin in [binary(), double_binary()] {
        let out = run(&bin, &["1", "--eval-expression", "1nE", "xnE"]);
        let text = search_text(&out).unwrap();
        for (expr, derivative) in [("1nE", "0 "), ("xnE", "-0.3678794")] {
            assert!(
                text.lines().any(
                    |line| line.starts_with(&format!("[{expr}] = 0.36787944117"))
                        && line.contains(&format!("d/dx = {derivative}"))
                ),
                "{text}"
            );
        }
        for (x, expr, error) in [
            ("1e-6", "xE", "Loss of significance"),
            ("-1e-6", "xE", "Loss of significance"),
            ("-20000", "xE", "Loss of significance"),
            ("1e250", "xlnE", "Underflow in derivative"),
        ] {
            let out = run(&bin, &[x, "--eval-expression", expr]);
            let text = search_text(&out).unwrap();
            assert!(text.contains(error), "{text}");
        }
    }
}

#[test]
fn derivatives_distinguish_singularities_from_constant_subexpressions() {
    for bin in [binary(), double_binary()] {
        for (x, expr, expected) in [
            ("1", "x1-q", "Error -22"),
            ("1", "x1-sq", "Error -22"),
            ("1", "x11-q+", "[x11-q+] = 1; d/dx = 1 "),
            ("1", "11-qx+", "[11-qx+] = 1; d/dx = 1 "),
            ("3", "8nxv", "Error -2"),
            ("-8", "x3v", "d/dx = 0.0833333"),
            ("3", "2x^", "d/dx = 5.545177"),
            ("3", "x2^", "d/dx = 6 "),
            ("1e-200", "xx/", "[xx/] = 1; d/dx = 0 "),
            ("1e155", "xr", "d/dx = -1e-310 "),
            ("1e155", "1x/", "d/dx = -1e-310 "),
            ("1e200", "xr", "Error -23"),
            ("1e200", "1x/", "Error -23"),
        ] {
            let out = run(&bin, &[x, "--eval-expression", expr]);
            let text = search_text(&out).unwrap();
            assert!(
                text.contains(expected),
                "{x} {expr} expected {expected}, got {text}"
            );
        }
    }
    for (bin, expected) in [(double_binary(), "Error -4"), (binary(), "[xs] = 1e+400")] {
        let out = run(&bin, &["1e200", "--eval-expression", "xs"]);
        let text = search_text(&out).unwrap();
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn gaussian_search_recovers_the_known_root() {
    let text = search(&binary(), &GAUSSIAN);
    let found = candidates(&text, GAUSSIAN.target).unwrap();
    let target = oracle::decimal(GAUSSIAN.target).unwrap();
    let expected = ((Float::with_val(256, Constant::Pi) / 2u32).sqrt() - target).abs();
    assert!(found
        .iter()
        .any(|m| (m.error.clone() - &expected).abs() < 1e-60));
}

#[test]
fn atan2_evaluates_scaled_arguments_and_axes() {
    for bin in [binary(), double_binary()] {
        // For any positive k, atan2(k*x,k) at x=1 has angle pi/4 and slope 1/2.
        for (expr, value, slope) in [
            ("x99^sssss*99^sssssA", std::f64::consts::FRAC_PI_4, "0.5"),
            ("x99^sssssr*99^sssssrA", std::f64::consts::FRAC_PI_4, "0.5"),
            ("x7*x94+*A", 7.0_f64.atan2(13.0), "0"),
            ("x1-2A", 0.0, "0.5"),
            ("2x1-A", std::f64::consts::FRAC_PI_2, "-0.5"),
            ("11-11-A", 0.0, "0"),
        ] {
            let out = run(&bin, &["1", "--eval-expression", expr]);
            let text = search_text(&out).unwrap();
            let line = text.lines().find(|l| l.starts_with('[')).expect(text);
            let reported = line.split_once(" = ").unwrap().1.split(';').next().unwrap();
            assert!(
                (reported.parse::<f64>().unwrap() - value).abs() < 1e-14,
                "{line}"
            );
            // The product's derivative stores k in f64. In binary128 the
            // quotient f64(k)/(2*k) for this reciprocal rounds one ULP low.
            if expr == "x99^sssssr*99^sssssrA" && usable_digits(&bin) == 33 {
                let dx: f64 = line
                    .split_once("d/dx = ")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!(dx.to_bits().abs_diff(0.5_f64.to_bits()) <= 1, "{line}");
            } else {
                assert!(line.contains(&format!("d/dx = {slope} ")), "{line}");
            }
        }
        for (target, expr, error) in [
            ("1", "x1-11-A", "Overflow or NaN in derivative"),
            ("1", "x1-1nA", "Overflow or NaN in derivative"),
            ("1e200", "x1A", "Underflow in derivative"),
        ] {
            let out = run(&bin, &[target, "--eval-expression", expr]);
            assert!(search_text(&out).unwrap().contains(error), "{expr}");
        }
    }
}

#[test]
fn shallow_search_reaches_the_reference_accuracy() {
    let text = search(&binary(), &NEIGHBORS);
    assert!(generated(&text).unwrap() > 0);
    let found = candidates(&text, NEIGHBORS.target).unwrap();
    assert!(found.iter().any(|m| m.error < 0.004048));
}

#[test]
fn double_build_exercises_the_precision_fixture() {
    let bin = double_binary();
    let version = run(&bin, &["--version"]);
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains("precision: double ("));
    let text = search(&bin, &GAUSSIAN);
    let found = candidates(&text, GAUSSIAN.target).unwrap();
    assert!(found.iter().any(|m| m.error < 2e-18));
}

#[test]
fn gaussian_refinements_improve_verified_accuracy() {
    let text = search(&binary(), &GAUSSIAN);
    let found = candidates(&text, GAUSSIAN.target).unwrap();
    let tolerance = oracle::decimal("1e-60").unwrap();
    for pair in found.windows(2) {
        assert!(
            pair[1].error.clone() + &tolerance < pair[0].error,
            "{} = {} did not improve on {} = {}",
            pair[1].lhs,
            pair[1].rhs,
            pair[0].lhs,
            pair[0].rhs
        );
    }
}

#[test]
fn second_neighbor_sees_the_latest_verified_distance() {
    for bin in [binary(), double_binary()] {
        let out = run(&bin, &["-F0", NEIGHBORS.target, "-l-3", "-Doq"]);
        let trace = search_text(&out).unwrap();
        let (_, pair) = trace.split_once("check_match [xrT] ?= [p2-]\n").unwrap();
        assert!(pair.starts_with("check_match score 0.00183549, best_match 0.00404714,"));
        let (steps, _) = pair.split_once("Matched neighbor 2 on the right").unwrap();
        assert!(steps.contains("root: 3.689837"));
    }
}

#[test]
fn shallow_search_recovers_the_closer_root() {
    let pi = Float::with_val(256, Constant::Pi);
    // tan(pi/x) = pi-2, x+7 = -1/5, and x-9 = sqrt(5), respectively.
    for (target, root) in [
        ("3.688", pi.clone() / (pi - 2u32).atan()),
        ("-7.1865", Float::with_val(256, -36) / 5u32),
        ("11.2431", Float::with_val(256, 5).sqrt() + 9u32),
    ] {
        let bound = (root - oracle::decimal(target).unwrap()).abs() + 1e-60;
        for bin in [binary(), double_binary()] {
            let text = search(
                &bin,
                &Case {
                    target,
                    ..NEIGHBORS
                },
            );
            let found = candidates(&text, target).unwrap();
            assert!(
                found.iter().any(|m| m.error <= bound),
                "{} missed witness for {target}",
                bin.display()
            );
        }
    }
}

#[test]
fn search_respects_small_reservation_limits() {
    let eval = run(
        &binary(),
        &["--max-memory", "0", "1.25", "--eval-expression", "2r"],
    );
    assert!(search_text(&eval).unwrap().contains("[2r] = 0.5"));
    for limit in [0, 40000, 100000, 250000] {
        let out = run(
            &binary(),
            &["-F0", "3.688", "-l2", "--max-memory", &limit.to_string()],
        );
        let text = search_text(&out).unwrap();
        let reserved = text
            .lines()
            .find_map(|s| s.strip_suffix(" bytes reserved.)"))
            .and_then(|s| s.split_whitespace().last())
            .and_then(|s| s.parse::<usize>().ok())
            .expect("expected a memory limit stop");
        assert!(reserved <= limit, "{reserved} > {limit}");
    }
}

// A larger index header used to stop just before this match on Linux.
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
#[test]
fn capped_search_retains_last_match_in_both_modes() {
    for bin in [binary(), double_binary()] {
        let out = run(
            &bin,
            &[
                "--max-memory",
                "100500",
                "--no-refinement",
                "-n70",
                "-s",
                "-l0",
                "3.688",
            ],
        );
        assert!(search_text(&out).unwrap().contains("x = 1/sqrt(pi)+pi"));
    }
}

#[test]
fn malformed_decimal_is_rejected_before_search() {
    let out = run(&binary(), &["12x", "-n1"]);
    assert!(out.status.code().is_some_and(|s| s != 0));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("Your target value:"));
}

#[test]
fn requested_match_limit_exits_successfully() {
    let out = run(&binary(), &["-F0", NEIGHBORS.target, "-n1"]);
    assert_eq!(
        candidates(search_text(&out).unwrap(), NEIGHBORS.target)
            .unwrap()
            .len(),
        1
    );
    assert!(out.status.success());
}

#[test]
fn double_build_does_not_report_a_false_exact_match() {
    let text = search(&double_binary(), &GAUSSIAN);
    for m in candidates(&text, GAUSSIAN.target).unwrap() {
        assert!(
            !m.reported.is_zero() || m.error < 1e-60,
            "{} = {} reported zero error, verified {:.8e}",
            m.lhs,
            m.rhs,
            m.error
        );
    }
}

#[test]
fn exact_only_mode_distinguishes_decimal_roundoff_from_an_integer_root() {
    let double = double_binary();
    let near = run(
        &double,
        &[
            "-F0",
            "1.00000000000000001",
            "-l-3",
            "--max-match-distance",
            "0",
        ],
    );
    let text = search_text(&near).unwrap();
    assert!(!text.contains("('exact' match)"), "{text}");
    assert!(text.contains("No solution"), "{text}");

    let integer = run(&binary(), &["-F0", "1729", "-ie"]);
    let text = search_text(&integer).unwrap();
    let records = candidates(text, "1729").unwrap();
    assert!(records.last().unwrap().error.is_zero());
    assert!(text.contains("Stopping now because -ie"));
    assert!(integer.status.success());
}

#[test]
fn no_refinement_keeps_multiple_verified_matches_in_range() {
    let out = run(
        &binary(),
        &[
            "-F0",
            "3.688",
            "--no-refinement",
            "--max-match-distance",
            "0.04",
            "-n3",
        ],
    );
    let text = search_text(&out).unwrap();
    let records = candidates(text, "3.688").unwrap();
    assert_eq!(records.len(), 3);
    assert!(records.iter().all(|m| m.error <= 0.04));
}

#[test]
fn positive_minimum_excludes_exact_matches() {
    let out = run(
        &binary(),
        &[
            "-F0",
            "1",
            "--min-match-distance",
            "0.005",
            "--max-match-distance",
            "0.01",
            "-l-3",
        ],
    );
    let records = candidates(search_text(&out).unwrap(), "1").unwrap();
    assert!(records.iter().all(|m| m.error >= 0.005 && m.error <= 0.01));
}

#[test]
fn decimal_aliases_and_trailing_zeros_set_the_match_window() {
    for bin in [binary(), double_binary()] {
        for (target, midpoint) in [(" +1,2 E-1 ", "8r"), ("-,12", "8rn"), (",12", "8r")] {
            let out = run(&bin, &["--mad", "-s", "-F0", "-l-2", target]);
            let text = search_text(&out).unwrap();
            assert!(
                text.lines().any(
                    |row| row.trim_start().starts_with(&format!("x = {midpoint} "))
                        && row.contains("('exact' match)")
                ),
                "{text}"
            );
        }
        let out = run(&bin, &["--mad", "-s", "-F0", "-l-2", "0.120"]);
        assert!(!search_text(&out).unwrap().contains("x = 8r "));
    }
}

#[test]
fn last_digit_beyond_double_precision_uses_native_resolution() {
    let target = "1.00000000000000001";
    let double = run(&double_binary(), &["--mad", "-l-4", target]);
    assert!(search_text(&double)
        .unwrap()
        .contains("Ignoring --match-all-digits"));
    let bin = binary();
    if usable_digits(&bin) >= 18 {
        let out = run(&bin, &["--mad", "-l-4", target]);
        let text = search_text(&out).unwrap();
        assert!(text.contains(target), "{text}");
        assert!(!text.contains("Ignoring --match-all-digits"), "{text}");
    }
}

#[test]
fn every_target_is_validated_before_later_arguments_can_replace_it() {
    for target in ["12x", "1e", "1e5000", "1e-5000", "2.3.4"] {
        let out = run(&binary(), &[target, "3.688", "-n1"]);
        assert!(out.status.code().is_some_and(|s| s != 0));
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("Invalid decimal target"),
            "{target}"
        );
    }
}

#[test]
fn a_profile_target_can_be_replaced_by_a_later_argument() {
    let profile = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/decimal-target.ries"
    );
    for (args, midpoint) in [
        (vec!["--include", profile], "8r"),
        (vec!["--include", profile, "-.12"], "8rn"),
    ] {
        let out = run(&binary(), &args);
        let text = search_text(&out).unwrap();
        assert!(
            text.lines()
                .any(|s| s.contains(&format!("x = {midpoint} ")) && s.contains("('exact' match)")),
            "{text}"
        );
    }
}

#[test]
fn output_formats_render_the_same_equation() {
    for (option, equation) in [
        (None, "2 x = pi"),
        (Some("-F0"), "x2* = p"),
        (Some("-F1"), "2.x = p"),
        (Some("-F2"), "2 x = pi"),
        (Some("-F3"), "x 2 * = pi"),
        (Some("-F"), "x 2 * = pi"),
        (Some("-F +002 "), "2 x = pi"),
        (Some("-F-0"), "x2* = p"),
    ] {
        let out = command(&binary())
            .args(["1.57", "-Sx2p*", "-l-2"])
            .args(option)
            .output()
            .unwrap();
        assert!(
            search_text(&out).unwrap().lines().any(|line| {
                line.split_once("for x")
                    .is_some_and(|(lhs_rhs, _)| lhs_rhs.trim() == equation)
            }),
            "{option:?}"
        );
    }
}

#[test]
fn wide_output_aligns_exact_and_approximate_matches() {
    for bin in [binary(), double_binary()] {
        let extra = if usable_digits(&bin) == 33 { 15 } else { 0 };
        for (target, value, ratio) in [
            ("2", "('exact' match)", "infinity"),
            ("1.57", "= T + 0.000796327", "1972"),
        ] {
            let out = run(&bin, &["--wide-output", "-Sx2p*", "-l-2", target]);
            let text = search_text(&out).unwrap();
            let row = text
                .lines()
                .find(|l| l.contains("(1 part in "))
                .expect(text);
            assert_eq!(row.rfind("x = "), Some(49), "{row}");
            assert_eq!(row.find(value), Some(75 + extra), "{row}");
            assert_eq!(
                row.find(&format!("(1 part in {ratio})")),
                Some(98 + extra),
                "{row}"
            );
        }
    }
}

#[test]
fn symbol_list_reports_custom_names_and_weights() {
    let out = run(
        &binary(),
        &[
            "-S",
            "--symbol-names",
            ":x:quantity",
            "--symbol-weights",
            "97:x",
        ],
    );
    let text = search_text(&out).unwrap();
    let row = "  x    a   97   quantity the variable of the equation";
    assert!(text.lines().any(|line| line == row), "{text}");
    assert!(
        text.find(row) < text.find("Functions of one argument:"),
        "{text}"
    );
}

#[test]
fn eval_reports_the_previous_steps_before_a_stack_error() {
    let out = run(&binary(), &["1.25", "--eval-expression", "x1", "x+"]);
    let text = search_text(&out).unwrap();
    assert!(
        text.contains("1 = 1 int\nError: incomplete expression (1 item(s) remain on stack)\n\n")
    );
    assert!(text.contains("x = 1.25 (d/dx = 1) rat\nError -17 from eval: Stack underflow\n\n"));
}

#[test]
fn infix_rendering_preserves_operand_order_and_names() {
    let out = run(
        &binary(),
        &[
            "1.2",
            "--explicit-multiply",
            "--symbol-names",
            ":x:t",
            "--eval-expression",
            "xn2+",
            "x2/r",
            "x1A",
            "x2A",
            "x2L",
            "x23+*",
        ],
    );
    let text = search_text(&out).unwrap();
    for expected in [
        "2-t",
        "2/t",
        "atan2(t)",
        "atan2(t,2)",
        "log_2(t)",
        "(3+2)*t",
    ] {
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with(&format!("{expected} = "))),
            "{text}"
        );
    }
}

#[test]
fn long_custom_names_render_the_complete_nested_expression() {
    let name = "abcdefghijklmnopqrstuvwx";
    let expr = format!("x{}", "q".repeat(20));
    let out = run(
        &binary(),
        &[
            "1.2",
            "--symbol-names",
            &format!(":q:{name}"),
            "--eval-expression",
            &expr,
        ],
    );
    let text = search_text(&out).unwrap();
    let printed = format!("{}x{} = ", format!("{name}(").repeat(20), ")".repeat(20));
    assert!(text.contains(&printed), "{text}");
}

#[test]
fn invalid_output_formats_fail_before_search() {
    for option in [
        "-F9",
        "-F-1",
        "-F2xyz",
        "-Fxyz",
        "-F ",
        "-F999999999999999999999",
    ] {
        let out = run(&binary(), &[option, "1.57", "-l-2"]);
        assert!(out.status.code().is_some_and(|code| code != 0), "{option}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("-F requires an output format"), "{option}");
        assert!(!text.contains("Your target value:"), "{option}");
    }
}

#[test]
fn integer_fallback_updates_symbol_limits_before_expanding_forms() {
    for bin in [binary(), double_binary()] {
        let trace = |target| run(&bin, &[target, "-i", "-l-3", "-DG"]);
        let integer = trace("3");
        assert!(search_text(&integer).unwrap().contains("inserted x^2 = 9,"));
        let decimal = trace("3.68");
        let text = search_text(&decimal).unwrap();
        assert!(text.contains("Replacing -i with -r"));
        assert!(!text.contains("inserted x^2"));
    }
}

#[test]
fn anagram_search_restores_symbol_allowances_between_branches() {
    for bin in [binary(), double_binary()] {
        let out = run(
            &bin,
            &["-l-3", "17", "-S+-/*", "--numeric-anagram", "4444", "-F0"],
        );
        let text = search_text(&out).unwrap();
        assert!(text.lines().any(|line| {
            line.trim_start().starts_with("x = 44*44/+ ") && line.contains("('exact' match)")
        }));
        assert_eq!(generated(text).unwrap(), 188);
    }
}

#[test]
fn nested_profiles_keep_arguments_alive_after_returning_to_the_cli() {
    let out = command(&binary())
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
        .args(["--include", "nested-profile"])
        .output()
        .unwrap();
    let text = search_text(&out).unwrap();
    assert!(text.contains("2 x = circle pi"), "{text}");
}

#[test]
fn solved_equation_can_repeat_its_own_input_without_refinement() {
    for bin in [binary(), double_binary()] {
        for fmt in ["-F0", "-F1", "-F2", "-F3"] {
            let out = run(
                &bin,
                &["0.5", "--one-sided", "-Sx2r", "--no-refinement", "-s", fmt],
            );
            let text = search_text(&out).unwrap();
            assert_eq!(text.matches("('exact' match)").count(), 1, "{text}");
        }
    }
}

#[test]
fn shallow_search_reaches_negative_roots_and_a_near_pole() {
    for bin in [binary(), double_binary()] {
        for (target, options, bound) in [
            (
                "-6.146727430799",
                &["", "-s", "--no-canon-simplify"][..],
                7.506e-5,
            ),
            (
                "-5.302475984882",
                &["", "-s", "--no-canon-simplify"],
                3.743e-4,
            ),
            ("-5.302475984882", &["--canon-reduction nr25"], 8.072e-5),
            ("-6.695627100355", &["--canon-reduction nr25"], 3.337e-5),
            // 1/(2-x) = exp(exp(pi)) has a derivative above 10^20 at its root.
            ("1.999999999935", &["-NSTC"], 2.416e-11),
        ] {
            for flags in options {
                let out = command(&bin)
                    .args(["-F0", target, "-l-2"])
                    .args(flags.split_whitespace())
                    .output()
                    .unwrap();
                let text = search_text(&out).unwrap();
                let matches = candidates(text, target).unwrap();
                assert!(matches.iter().any(|m| m.error < bound), "{flags} {text}");
            }
        }
    }
}
