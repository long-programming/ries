use ries::{MatchKind, Precision, Restriction, SearchError, SearchOptions, StopReason};
use std::process::Command;

fn shallow() -> SearchOptions {
    SearchOptions {
        level: -3,
        ..Default::default()
    }
}

#[test]
fn independent_precisions_preserve_the_decimal_and_signed_offsets() {
    let runs = [Precision::Double, Precision::Extended].map(|precision| {
        std::thread::spawn(move || {
            SearchOptions {
                precision,
                solve_for_x: true,
                level: 1,
                ..Default::default()
            }
            .search("1.25331413731550025")
            .unwrap()
        })
    });
    for (run, reason) in runs
        .into_iter()
        .zip([StopReason::DistanceLimit, StopReason::WorkLimit])
    {
        let result = run.join().unwrap();
        assert_eq!(result.stop_reason, reason);
        let best = result.best().unwrap();
        assert_eq!((best.lhs.as_str(), best.rhs.as_str()), ("x", "2p/rq"));
        assert_eq!(best.equation, "x = sqrt(pi/2)");
        assert_eq!(best.complexity, 63);
        assert!(best.offset.prec() >= 256 && best.root.prec() >= 256);
        assert!(best.offset > 1.20788e-18 && best.offset < 1.20789e-18);
        assert_eq!(
            best.root.clone() - &best.offset,
            ries::Float::with_val(256, ries::Float::parse("1.25331413731550025").unwrap())
        );
        assert!(result.matches[0].offset < 0);
    }
}

#[test]
fn default_precision_matches_cli_in_discovery_order() {
    assert_eq!(
        shallow().precision == Precision::Double,
        cfg!(feature = "double")
    );
    let result = shallow().search("3.688").unwrap();
    assert_eq!(result.stop_reason, StopReason::WorkLimit);
    assert_eq!(result.matches.len(), 5);
    let best = result.best().unwrap();
    assert_eq!(best.kind, MatchKind::Record);
    assert_eq!(best.equation, "tanpi(1/x) = pi-2");
    assert!(best.offset > 0.001837 && best.offset < 0.001838);
    let output = Command::new(env!("CARGO_BIN_EXE_ries"))
        .args(["-p", "-l-3", "3.688"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let equations = text.lines().filter_map(|line| {
        line.split_once("for x = T")
            .map(|(eq, _)| eq.split_whitespace().collect::<Vec<_>>())
    });
    assert!(equations.eq(result
        .matches
        .iter()
        .map(|m| m.equation.split_whitespace().collect::<Vec<_>>())));
    assert!(text.contains(&format!("Pair comparisons: {}", result.stats.comparisons)));
    assert!(text.contains(&format!(
        "verification calls: {}",
        result.stats.verifications
    )));
    assert!(result.stats.generated >= result.stats.retained && result.stats.retained > 0);
    assert!(result.stats.pruned > 0 && result.stats.memory_bytes > 0);
}

#[test]
fn limits_return_partial_results_and_searches_are_reusable() {
    let mut options = SearchOptions {
        max_matches: 1,
        ..shallow()
    };
    let result = options.search("3.688").unwrap();
    assert_eq!(result.stop_reason, StopReason::MatchLimit);
    assert_eq!(result.matches.len(), 1);
    options.max_memory_bytes = Some(1);
    let limited = options.search("3.688").unwrap();
    assert_eq!(limited.stop_reason, StopReason::MemoryLimit);
    assert!(limited.stats.memory_bytes <= 1 && limited.best().is_none());
    options.max_memory_bytes = None;
    options.stop_on_exact = true;
    let exact = options.search("2").unwrap();
    assert_eq!(exact.stop_reason, StopReason::ExactMatch);
    assert!(exact.best().unwrap().offset.is_zero());
    assert_eq!(result.matches, options.search("3.688").unwrap().matches);
}

#[test]
fn simpler_ties_do_not_consume_the_record_limit() {
    let result = SearchOptions {
        max_matches: 2,
        ..shallow()
    }
    .search("9.01198878")
    .unwrap();
    let [first, simpler, next] = &result.matches[..] else {
        panic!("{result:?}")
    };
    assert_eq!(result.stop_reason, StopReason::MatchLimit);
    assert_eq!(simpler.kind, MatchKind::Simpler);
    assert_eq!(simpler.equation, "x = 9");
    assert_eq!(simpler.root, first.root);
    assert!(simpler.complexity < first.complexity);
    assert_eq!(next.kind, MatchKind::Record);
    assert_eq!(result.best(), Some(next));
}

#[test]
fn restricted_symbols_and_exhaustion() {
    let mut options = SearchOptions {
        symbols: Some("2r".into()),
        one_sided: true,
        ..shallow()
    };
    let empty = options.search("3.688").unwrap();
    assert_eq!(empty.stop_reason, StopReason::Exhausted);
    assert!(empty.best().is_none());
    options.symbols = Some("x2W".into());
    options.max_matches = 1;
    let run = options.search("0.85260550201372549").unwrap();
    assert_eq!(run.best().unwrap().equation, "x = W(2)");
}

#[test]
fn invalid_input_returns_typed_errors() {
    use SearchError::*;
    for target in ["", "12x", "NaN", "1\0", "π"] {
        assert_eq!(ries::search(target).unwrap_err(), InvalidTarget);
    }
    assert_eq!(ries::search("0").unwrap_err(), ZeroTarget);
    assert_eq!(ries::search("1e999").unwrap_err(), TargetOutOfRange);
    let mut options = shallow();
    for (codes, error) in [
        ("xλ", UnknownSymbol('λ')),
        ("2?", UnknownSymbol('?')),
        ("x", MissingConstant),
        ("x2", MissingOperator),
    ] {
        options.symbols = Some(codes.into());
        assert_eq!(options.search("1").unwrap_err(), error);
    }
    for level in [-5, i32::MAX] {
        assert_eq!(
            SearchOptions { level, ..shallow() }
                .search("1")
                .unwrap_err(),
            InvalidLevel
        );
    }
    assert_eq!(
        SearchOptions {
            max_matches: 0,
            ..shallow()
        }
        .search("1")
        .unwrap_err(),
        InvalidMatchLimit
    );
}

#[test]
fn library_stays_silent() {
    // Capture the whole process, including diagnostics that bypass Rust's test capture.
    if std::env::var_os("RIES_TEST_CHILD").is_some() {
        println!("begin");
        let options = SearchOptions {
            restriction: Restriction::Integer,
            max_matches: 1,
            ..shallow()
        };
        options.search("3.688").unwrap();
        options.search("1e-15").unwrap();
        SearchOptions {
            max_memory_bytes: Some(1),
            ..options
        }
        .search("1")
        .unwrap();
        println!("end");
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "library_stays_silent", "--nocapture"])
        .env("RIES_TEST_CHILD", "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("begin\nend"), "{text}");
}
