//! Runs the hidden `hgl dump-lowered`, the printed form of what lowering
//! gives a target (#1949).

mod common;

use common::{argument, hgl, scratch, text, write};

/// Two runs over one program print the same text, which holds each
/// instance lowering makes with its suffix and signature (GEN-2, GEN-8),
/// and then the reader variants.
#[test]
fn the_dump_is_deterministic_and_names_each_instance() {
    let root = scratch("lowered");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn twice<T>(value: T) -> T => value\n",
            "const fn four() -> i64 => twice(2) + twice(2)\n",
            "instantiate twice<str>\n",
        ),
    );
    let first = hgl(&["dump-lowered", &argument(&root)]);
    let second = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&first.stderr), "");
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let dump = text(&first.stdout);
    assert!(dump.starts_with("=== instances "), "{dump}");
    // In suffix order: the call's instance, then `instantiate`'s.
    let i64_at = dump.find("    \"i64\"\n").expect("the i64 instance");
    let str_at = dump.find("    \"str\"\n").expect("the str instance");
    assert!(i64_at < str_at, "{dump}");
    assert!(dump.contains(" `twice` @"), "{dump}");
    assert!(dump.contains("\n=== readers\n"), "{dump}");
    let (_, graphs) = dump.split_once("\n=== graphs ").expect("graphs");
    assert!(graphs.contains("\n=== nodes "), "{dump}");
}

/// FN-11, FN-12: a list of pairs is admitted with an invalid position, so
/// its check is not named `all_valid`. A scalar input has no such check.
#[test]
fn a_lifted_input_names_its_recursive_admission() {
    let root = scratch("lowered-admission");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn first(pairs: list<tuple<i64, i64>>) -> i64 => pairs[0][0]\n",
            "const fn same(value: i64) -> i64 => value\n",
            "fn firsts(pairs: list<tuple<i64, i64>>) -> i64 => first(pairs)\n",
            "fn plain(value: i64) -> i64 => same(value)\n",
        ),
    );
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&dumped.stderr), "");
    let dump = text(&dumped.stdout);
    assert_eq!(dump.matches(" recursive_admission").count(), 1, "{dump}");
    assert!(!dump.contains(" all_valid"), "{dump}");
}

/// A program with errors is not lowered: the dump is empty and the
/// command exits as `hgl check` does.
#[test]
fn a_rejected_program_is_not_lowered() {
    let root = scratch("lowered-rejected");
    write(
        &root,
        "app.hgl",
        "module app\nconst fn bad() -> i64 => \"no\"\n",
    );
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&dumped.stdout), "");
    assert_ne!(dumped.status.code(), Some(0));
}

/// GEN-7, GEN-8, OPS-2: the checks alone reject the instance that an
/// `instantiate` or a structural `==` asks for, where it is asked for.
#[test]
fn the_checks_reject_a_requested_and_a_compared_instance() {
    let shared = concat!(
        "module m\n",
        "struct Money { cents: i64 }\n",
        "struct Total { cents: i64 }\n",
        "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
    );
    let requested = concat!(
        "const fn summed<T>(value: T, zero: T) -> T\n",
        "    requires add_(T, T)\n",
        "=> {\n",
        "    let s = value + zero == value\n",
        "    value\n",
        "}\n",
        "instantiate summed<Money>\n",
    );
    let compared = concat!(
        "struct Held<T> { value: T }\n",
        "impl const fn eq_<T>(lhs: Held<T>, rhs: Held<T>) -> bool\n",
        "    requires add_(T, T)\n",
        "=> {\n",
        "    let s = lhs.value + rhs.value == lhs.value\n",
        "    true\n",
        "}\n",
        "struct Pair { held: Held<Money> }\n",
        "test compares_it {\n",
        "    let pair = Pair(held: Held<Money>(value: Money(cents: 1)))\n",
        "    assert pair == pair\n",
        "}\n",
    );
    for (name, body, at) in [
        ("requested-instance", requested, "m.hgl:11:13"),
        ("compared-instance", compared, "m.hgl:15:12"),
    ] {
        let root = scratch(name);
        write(&root, "m.hgl", &format!("{shared}{body}"));
        for command in ["check", "dump-typed-bodies"] {
            let checked = hgl(&[command, &argument(&root)]);
            let errors = text(&checked.stderr);
            assert!(
                errors.contains("operator/operator.no_candidate"),
                "{errors}"
            );
            assert!(errors.contains(at), "{errors}");
            assert_ne!(checked.status.code(), Some(0));
        }
    }
}

/// GEN-7: a program the analyser accepts and lowering rejects, for an
/// instance only the target's pass finds faulty, prints nothing. Here a
/// generic body's `==` is core's structural one for a `Pair`, which calls the
/// program's `==` of its field (OPS-2).
#[test]
fn a_program_lowering_rejects_prints_nothing() {
    let root = scratch("lowered-instance-rejected");
    write(
        &root,
        "m.hgl",
        concat!(
            "module m\n",
            "struct Money { cents: i64 }\n",
            "struct Total { cents: i64 }\n",
            "impl const fn add_(lhs: Money, rhs: Money) -> Total => Total(cents: lhs.cents + rhs.cents)\n",
            "struct Held<T> { value: T }\n",
            "impl const fn eq_<T>(lhs: Held<T>, rhs: Held<T>) -> bool\n",
            "    requires add_(T, T)\n",
            "=> {\n",
            "    let s = lhs.value + rhs.value == lhs.value\n",
            "    true\n",
            "}\n",
            "struct Pair { held: Held<Money> }\n",
            "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) => a == b\n",
            "const fn compares_it(pair: Pair) -> bool => same(pair, pair)\n",
        ),
    );
    // The analyser accepts it, as `hgl check` and the typed dump do.
    let typed = hgl(&["dump-typed-bodies", &argument(&root)]);
    assert_eq!(text(&typed.stderr), "");
    assert_eq!(typed.status.code(), Some(0));
    // Lowering makes `eq_<Money>`, whose body rejects (GEN-7, OPS-2).
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    let errors = text(&dumped.stderr);
    assert!(
        errors.contains("operator/operator.no_candidate"),
        "{errors}"
    );
    assert!(
        errors.contains("the instance's body rejects here"),
        "{errors}"
    );
    assert_eq!(text(&dumped.stdout), "");
    assert_ne!(dumped.status.code(), Some(0));
}
