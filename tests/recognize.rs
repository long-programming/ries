use ries::recognize::{algebraic, linear, Number};
fn number(s: &str) -> Number {
    Number::parse(s).unwrap()
}

#[test]
fn polynomials() {
    for (name, c) in [
        ("sqrt2", vec![-2, 0, 1]),
        ("phi", vec![-1, -1, 1]),
        ("plastic", vec![-1, -1, 0, 1]),
        ("tribonacci", vec![-1, -1, -1, 1]),
        ("heptanacci", vec![-1, -1, -1, -1, -1, -1, -1, 1]),
        ("calabi", vec![2, -3, -2, 2]),
    ] {
        let result = algebraic(&number(name), 8, 100).unwrap();
        assert_eq!(result.map(|r| r.coefficients), Some(c), "{name}");
    }
}
#[test]
fn simultaneous() {
    for (names, row) in [
        ("deadline,bstar,1", vec![-1, 1, 1]),
        ("euler_1_4,euler_gamma,pi,ln2", vec![-8, 2, 1, 2]),
        ("euler_1_2,euler_gamma,ln2", vec![-2, 1, 1]),
    ] {
        let ns: Vec<_> = names.split(',').map(number).collect();
        let hit = linear(&ns.iter().collect::<Vec<_>>(), 100).unwrap();
        assert_eq!(hit.map(|r| r.coefficients), Some(row), "{names}");
    }
}

#[test]
fn holdout_is_not_used_for_search_but_can_veto_a_hit() {
    for x in [
        "1.41421356237309504880168872420969807856967187537694",
        "-1.41421356237309504880168872420969807856967187537695",
    ] {
        assert_eq!(
            algebraic(&number(x), 2, 2).unwrap().unwrap().coefficients,
            [-2, 0, 1]
        );
    }
    let almost = number("1.41421356237309504880168872420969807856967187537994");
    assert!(algebraic(&almost, 8, 100).unwrap().is_none());
    let almost = number("1.37752462975164157858584725700187001967215");
    assert!(linear(&[&almost, &number("bstar"), &number("1")], 100)
        .unwrap()
        .is_none());
}

#[test]
fn bounds_duplicates_and_unrelated_subsets() {
    for s in [
        "0",
        "1.2",
        "not_a_constant",
        "0.000000000000000000000000000000",
        "NaN",
        "10000.000000000000000000000000000000",
    ] {
        assert!(Number::parse(s).is_err(), "{s}");
    }
    let pi = number("pi");
    assert!(linear(&[&pi, &pi], 2).is_err());
    assert!(linear(
        &[&pi, &number("deadline"), &number("bstar"), &number("1")],
        64
    )
    .unwrap()
    .is_none());
    assert!(algebraic(&pi, 9, 100).is_err());
    assert!(algebraic(&pi, 8, 100).unwrap().is_none());
    assert!(algebraic(&number("sqrt2"), 2, 1).unwrap().is_none());
    assert!(algebraic(&number("plastic"), 2, 100).unwrap().is_none());
}

#[test]
fn indexed_search_rejects_rational_multiples_and_recovers_a_real_triple() {
    use ries::recognize::triples;
    let inputs = [
        "lemniscate",
        "double_lemniscate",
        "lemniscate_a",
        "neg_madelung_zns",
        "neg_madelung_cscl",
        "neg_madelung_caf2",
    ]
    .map(number);
    let hits = triples(&inputs, 12).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, [3, 4, 5]);
    assert_eq!(hits[0].1.coefficients, [-2, -1, 1]);
}

#[test]
fn nonlinear_terms_use_source_accuracy() {
    for (names, row) in [
        (
            "du_bois_reymond_4,du_bois_reymond_2^2,du_bois_reymond_2,1",
            vec![2, -1, -5, 1],
        ),
        ("catalan/pi,dimer", vec![-1, 1]),
        ("ln(dimer_growth),dimer", vec![-1, 1]),
        ("exp2inv(ln2),e", vec![-1, 1]),
        ("W(neg_madelung_c4),ln2", vec![-1, 2]),
        (
            "gamma(0.5000000000000000000000000000000000000000),sqrt(pi)",
            vec![-1, 1],
        ),
    ] {
        let ns: Vec<_> = names.split(',').map(number).collect();
        let hit = linear(&ns.iter().collect::<Vec<_>>(), 100).unwrap();
        assert_eq!(hit.map(|r| r.coefficients), Some(row), "{names}");
    }
    let near = number("gamma(0.5000000000000000000000000000000000090000)");
    assert!(linear(&[&near, &number("sqrt(pi)")], 100)
        .unwrap()
        .is_none());
    let d = number("exp2inv(deadline)");
    assert!(d.provenance().1 <= 40);
    assert_eq!(d.operands().collect::<Vec<_>>(), ["deadline"]);
}

#[test]
fn nonlinear_grammar_and_aliases() {
    for s in [
        "pi*pi",
        "1*e",
        "ln(1)",
        "pi/ln(2)",
        "exp(pi^2)",
        "a**b",
        "ln(-1.000000000000000000000000000000)",
    ] {
        assert!(Number::parse(s).is_err(), "{s}");
    }
    for (x, y) in [("pi^2", "pi2"), ("pi*ln2", "pi_ln2"), ("pi*e", "e*pi")] {
        assert!(linear(&[&number(x), &number(y)], 10).is_err());
    }
    for name in ["1", "unknown", "pi^2"] {
        assert!(ries::recognize::nonlinear(Some(name), 10, 2, |_, _, _| unreachable!()).is_err());
    }
}

#[test]
fn deadline_geometry() {
    use ries::recognize::{geometry, GEOMETRY};
    let inputs = geometry(&number("deadline")).unwrap();
    assert_eq!(inputs.len(), GEOMETRY.len());
    for v in &inputs {
        assert_eq!(v.operands().collect::<Vec<_>>(), ["deadline"]);
        assert!(v.provenance().1 <= 40);
    }
    let m = number("cross(deadline)");
    assert!(m.provenance().0.starts_with("5.27037745816598009437"));
    assert!(number("Epi(deadline)")
        .provenance()
        .0
        .starts_with("4.2554969536270854413"));
    // At slope 3/2 the outer extent U solves (U-1)^2 U = 4.
    let u = number("extent(1.500000000000000000000000000000)");
    assert_eq!(
        algebraic(&u, 3, 4).unwrap().unwrap().coefficients,
        [-4, 1, -2, 1]
    );
    for name in [
        "cross(1)",
        "extent(bstar)",
        "Kpi(pi)",
        "tau(ln(deadline))",
        "alpha(2.000000000000000000000000000000)",
    ] {
        assert!(Number::parse(name).is_err(), "{name}");
    }
}
