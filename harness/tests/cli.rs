use ries_harness::{binary, command};

#[test]
fn options_cannot_take_operands_from_the_including_file_or_command() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/operand-boundary.ries"
    );
    let out = command(&binary())
        .args(["--include", fixture, "2", "--version"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("--max-matches should be followed"));
}

#[test]
fn expression_limit_applies_across_repeated_options() {
    for (extra, success) in [(8, true), (9, false)] {
        let out = command(&binary())
            .arg("--find-expression")
            .args(["p"; 8])
            .arg("--eval-expression")
            .args(std::iter::repeat_n("2", extra))
            .arg("--version")
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success);
        if !success {
            assert!(String::from_utf8(out.stdout)
                .unwrap()
                .contains("--eval-expression takes at most 16 arguments"));
        }
    }
}

#[test]
fn initial_and_later_profile_markers_preserve_option_order() {
    let profile_dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/default-profile"
    );
    for (prefix, expected) in [
        (&[][..], "x2* = p"),
        (&["-p"][..], "2 x = pi"),
        (&["-p", "-F3", "-p"][..], "x2* = p"),
    ] {
        let out = std::process::Command::new(binary())
            .env(
                if cfg!(windows) { "USERPROFILE" } else { "HOME" },
                profile_dir,
            )
            .args(prefix)
            .args(["1.57", "-Sx2p*", "-l-2"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.lines()
                .any(|line| line.trim_start().starts_with(expected)),
            "{text}"
        );
    }
}

#[test]
fn empty_numeric_operands_are_rejected_before_search() {
    for (option, value) in [("--max-memory", ""), ("--max-equate-value", " \t")] {
        let out = command(&binary())
            .args([option, value, "--version"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8(out.stdout)
            .unwrap()
            .contains(&format!("{option} should be followed")));
    }
}

#[test]
fn symbol_tuples_reset_separators_and_read_the_full_weight() {
    let mut equations = Vec::new();
    for weight in ["12.4:*", "000000000000000000000012.4:*"] {
        let out = command(&binary())
            .args([
                "--symbol-names",
                ":_:_",
                ":p:old_name",
                "--symbol-names",
                ":~:~",
                ":p:ring_pi~value",
                "--symbol-weights",
                weight,
                "-Sx2p*",
                "1.57",
                "-l-2",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        equations.push(
            text.lines()
                .find(|line| line.contains("2 x = ring_pi value"))
                .unwrap()
                .to_owned(),
        );
    }
    assert_eq!(equations[0], equations[1]);
}

#[cfg(unix)]
#[test]
fn large_anagram_counts_do_not_disable_digits() {
    let out = command(&binary())
        .args(["-l-3", "-Sx2+", "--numeric-anagram"])
        .arg("2".repeat(32768))
        .args(["-F0", "4"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("x = 22+"), "{text}");
}

#[test]
fn contradictory_equation_bounds_explain_the_required_order() {
    let min = "--min-equate-value";
    let max = "--max-equate-value";
    for (args, relation) in [
        ([min, "2", max, "1"], "must be greater than"),
        ([min, "2", max, "nan"], "must be greater than"),
        ([max, "2", min, "nan"], "must be less than"),
        ([max, "2", min, "2"], "must be less than"),
    ] {
        let out = command(&binary()).args(args).output().unwrap();
        assert!(!out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        let expected = format!("{} argument {relation} {} argument", args[2], args[0]);
        assert!(text.contains(&expected), "{text}");
    }
}
