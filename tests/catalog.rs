use ries_verify::{Settings, CATALOG};
use std::process::Command;

fn cli(args: &[&str], success: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_ries"))
        .arg("-p")
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?} {text} {:?}",
        out.stderr
    );
    text
}

#[test]
fn catalog_is_opt_in_and_every_entry_can_be_used() {
    let default = cli(&["-S"], true);
    let active = cli(&["--constants", "all", "-S"], true);
    let list = cli(&["--list-constants"], true);
    for (i, c) in CATALOG.iter().enumerate() {
        assert!(!Settings::valid_symbol(c.code));
        assert!(CATALOG[..i]
            .iter()
            .all(|x| x.code != c.code && x.name != c.name));
        let name = c.name.to_str().unwrap();
        let code = char::from(c.code).to_string();
        assert!(!default.contains(c.text()));
        assert!(active.contains(c.text()) && list.contains(c.text()) && list.contains(c.source));
        assert!(cli(&["--constants", name, "--eval-expression", &code], true).contains("d/dx = 0"));
    }
    assert!(!cli(&["--constants", "bstar", "--eval-expression", "D"], true).contains("d/dx = 0"));
    assert!(!cli(&["--eval-expression", "D"], true).contains("d/dx = 0"));
}

#[test]
fn verification_uses_the_decimal_input_beyond_native_precision() {
    let out = cli(
        &[
            "--constants",
            "deadline",
            "-SxD1+",
            "-n1",
            "1.37752462975164157858",
        ],
        true,
    );
    assert!(
        out.contains("x = deadline") && out.contains("T + 5.84726e-21"),
        "{out}"
    );
    let same = cli(
        &[
            "--constants",
            "deadline",
            "-SxD1+",
            "-n1",
            "1.37752462975164157858584725700187001962215",
        ],
        true,
    );
    assert!(
        same.contains("(decimal match)") && !same.contains("'exact'"),
        "{same}"
    );
}

#[test]
fn ordered_pairs_exclude_self_and_recover_the_control_both_ways() {
    let out = cli(
        &[
            "--relations",
            "--constants",
            "deadline,bstar,deadline,catalan",
            "--threads",
            "2",
        ],
        true,
    );
    assert!(
        out.contains("6 directed pairs searched, 2 numerical matches"),
        "{out}"
    );
    assert!(out.contains("[known control] deadline = 1+bstar"));
    assert!(out.contains("[known control] bstar = deadline-1"));
    assert!(!out.contains("[candidate]"));
}

#[test]
fn invalid_selection_and_ignored_constraints_are_errors() {
    for args in [
        &["--constants"][..],
        &["--constants", "bstar,unknown", "1.5"],
        &["--constants", "deadline,deadline", "--relations"],
        &["--relations", "1.5"],
        &["--relations", "-n1"],
        &["--relations", "-l99"],
    ] {
        cli(args, false);
    }
}

#[test]
fn relation_order_is_independent_of_threads_and_selection_size() {
    let run = |n| {
        cli(
            &[
                "--relations",
                "--threads",
                n,
                "--constants",
                "beta,deadline,catalan,bstar",
                "-l-1",
            ],
            true,
        )
    };
    let serial = run("1");
    assert!(serial.contains("12 directed pairs searched, 2 numerical matches"));
    for n in ["2", "3", "16"] {
        assert_eq!(run(n), serial);
    }
}

#[test]
fn discovery_names_and_digits_are_unique_and_families_resolve() {
    use ries_verify::{DISCOVERY, SLOTS};
    let mut names = std::collections::HashSet::new();
    let mut prefixes = std::collections::HashSet::new();
    for c in CATALOG.iter().chain(DISCOVERY) {
        assert!(names.insert(c.name.to_str().unwrap()));
        assert!(prefixes.insert(&c.text()[..16]));
        assert_eq!(&c.text()[1..2], ".");
        assert!(c.text().len() >= c.places as usize + 2);
        if c.code == SLOTS[0] {
            assert!(c.source.starts_with("https://oeis.org/A") && c.places >= 60);
        }
    }
    let mut assigned = std::collections::HashSet::new();
    for line in include_str!("../verify/families.txt").lines() {
        let mut fields = line.split_ascii_whitespace();
        assert!(matches!(
            fields.next(),
            Some("elementary" | "unassessed" | "lambert_w")
        ));
        for name in fields {
            assert!(names.contains(name) && assigned.insert(name), "{name}");
        }
    }
    for &slot in SLOTS {
        assert!(!Settings::valid_symbol(slot) && CATALOG.iter().all(|c| c.code != slot));
    }
}

#[test]
fn assigned_operands_use_the_selected_decimal_in_both_evaluators() {
    for (names, symbols) in [("omega,artin", "-SxN1+"), ("artin,omega", "-SxV1+")] {
        let text = cli(
            &[
                "--constants",
                names,
                symbols,
                "-n1",
                "0.37395581361920228805",
            ],
            true,
        );
        assert!(
            text.contains("x = artin") && text.contains("T + 4.72805e-21"),
            "{text}"
        );
    }
    let names = "all,omega,artin,gauss,levy,varga,paris";
    cli(&["--constants", names, "-l-2", "1.54321"], true);
    cli(
        &["--constants", names, "--constants", "plastic", "1.2"],
        false,
    );
    cli(&["--constants", "catalog", "1.2"], false);
}

#[test]
fn assigned_operands_are_distinct_even_when_they_share_a_slot() {
    let out = cli(
        &[
            "--constants",
            "inverse_omega,omega,artin,omega",
            "--relations-tsv",
            "--threads",
            "3",
        ],
        true,
    );
    assert!(
        out.contains("omega\tinverse_omega\t1/inverse_omega\txr\t25\t67\t"),
        "{out}"
    );
    assert_eq!(out.matches("known family").count(), 2);
    assert!(out.ends_with("#\t6\t2\n"), "{out}");
}
