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
#[ignore = "C baseline can report a roundoff-only improvement"]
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
#[ignore = "C baseline skips an available opposite-side pair at level -3"]
fn shallow_search_recovers_the_closer_root() {
    // tan(pi/x) = pi-2 on the branch nearest 3.688.
    let pi = Float::with_val(256, Constant::Pi);
    let witness = pi.clone() / (pi - 2u32).atan();
    let bound = (witness - oracle::decimal(NEIGHBORS.target).unwrap()).abs();
    let text = search(&binary(), &NEIGHBORS);
    let found = candidates(&text, NEIGHBORS.target).unwrap();
    assert!(found.iter().any(|m| m.error <= bound.clone() + 1e-60));
}

#[test]
#[ignore = "C baseline interprets 12x as 120"]
fn malformed_decimal_is_rejected_before_search() {
    let out = run(&binary(), &["12x", "-n1"]);
    assert!(out.status.code().is_some_and(|s| s != 0));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("Your target value:"));
}

#[test]
#[ignore = "C baseline returns 242 after a successful early stop on Linux"]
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
#[ignore = "C double build labels a rounded match exact"]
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
