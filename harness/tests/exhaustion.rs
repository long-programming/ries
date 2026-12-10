use ries_harness::{binary, command, generated, search_text};
use std::{
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

#[test]
fn restricted_searches_stop_after_exhausting_both_sides() {
    for (options, count) in [(&["--one-sided", "-Sx2r"][..], 3), (&["-Sx2r"][..], 4)] {
        let mut child = command(&binary())
            .args(options)
            .args(["-l-3", "3.688"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(5) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("search continued after exhausting {options:?}");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let out = child.wait_with_output().unwrap();
        let text = search_text(&out).unwrap();
        assert!(text.contains("Search space exhausted"), "{text}");
        assert_eq!(generated(text).unwrap(), count);
    }
}
