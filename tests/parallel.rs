//! Run through both public entry points. Include stops inside a parallel pass.
use ries::{Precision, SearchError, SearchOptions, SearchResult, StopReason};
use std::process::Command;

const TARGET: &str = "2.50631415926535897932";

fn compare(options: SearchOptions, stop: StopReason) {
    let serial = options.search(TARGET).unwrap();
    assert_eq!(serial.stop_reason, stop);
    assert_eq!(serial.stats.threads_used, 1);
    let counts = |run: &SearchResult| {
        let s = &run.stats;
        (
            s.generated,
            s.pruned,
            s.retained,
            s.comparisons,
            s.verifications,
            s.memory_bytes,
        )
    };
    for threads in [2, 4] {
        let run = SearchOptions {
            threads,
            ..options.clone()
        }
        .search(TARGET)
        .unwrap();
        assert!((2..=threads).contains(&run.stats.threads_used));
        assert_eq!(run.stop_reason, serial.stop_reason);
        assert_eq!(run.matches, serial.matches);
        assert_eq!(counts(&run), counts(&serial));
    }
}

#[test]
fn parallel_passes_preserve_records_and_work() {
    for precision in [Precision::Double, Precision::Extended] {
        compare(
            SearchOptions {
                level: 0,
                precision,
                ..Default::default()
            },
            StopReason::WorkLimit,
        );
    }
}

#[test]
fn early_stops_preserve_partial_results_and_join_workers() {
    compare(
        SearchOptions {
            max_memory_bytes: Some(350_000),
            ..Default::default()
        },
        StopReason::MemoryLimit,
    );
    compare(
        SearchOptions {
            max_matches: 13,
            ..Default::default()
        },
        StopReason::MatchLimit,
    );
}

#[test]
fn reject_invalid_thread_counts_and_skip_workers_for_short_searches() {
    for threads in [0, ries::MAX_THREADS + 1] {
        let options = SearchOptions {
            threads,
            ..Default::default()
        };
        assert_eq!(
            options.search(TARGET).unwrap_err(),
            SearchError::InvalidThreads
        );
    }
    for arg in ["0", "-1", "2x", "2.5", "9999999999999999999999999999"] {
        let output = Command::new(env!("CARGO_BIN_EXE_ries"))
            .args(["-p", "--threads", arg, TARGET])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains("--threads requires"));
    }
    let options = SearchOptions {
        threads: 4,
        level: -3,
        ..Default::default()
    };
    let run = options.search("3.688").unwrap();
    assert_eq!(run.stats.threads_used, 1);
    assert_eq!(run.best().unwrap().equation, "tanpi(1/x) = pi-2");
}

#[test]
fn cli_preserves_canonical_reduction_and_debug_trace_order() {
    for flags in [["--canon-reduction", "nr25"], ["-Dv", "-Sx12345+-*/sq"]] {
        let run = |threads| {
            let output = Command::new(env!("CARGO_BIN_EXE_ries"))
                .args(["-p", "--threads", threads, "-l0", TARGET])
                .args(flags)
                .output()
                .unwrap();
            assert!(output.status.success());
            let text = String::from_utf8(output.stdout).unwrap();
            text.lines()
                .map(|s| s.split("  Time:").next().unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(run("1"), run("4"));
    }
}
