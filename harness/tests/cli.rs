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
