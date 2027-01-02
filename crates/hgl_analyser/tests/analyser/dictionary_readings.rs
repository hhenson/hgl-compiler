//! GEN-5g (R2) in the analyser: pairs in brackets, and empty brackets, that
//! one candidate takes as a dictionary and another as a list or a set
//! (EXPR-9, WRITE-7). The choice between a list and a set of values is
//! tested in `operator_literal_options`. The conditions of GEN-5g cited here
//! are those before hgl_spec#699, and go with the readings (#4064).

use crate::common::{Checked, module, selected};

/// `candidates` of an operator `name` with the generics `public`, each the
/// parameters of a value function.
fn operator(name: &str, public: &str, candidates: &[&str]) -> String {
    let declared: String = candidates
        .iter()
        .map(|parameters| format!("impl const fn {name}{parameters} -> i64 => 1\n"))
        .collect();
    format!("operator {name}{public} -> i64\n{declared}")
}

/// The one call `body` makes of `name`, in both orders of declaration: the
/// candidate selected, or the codes found, and the report.
fn call(name: &str, public: &str, candidates: [&str; 2], body: &str) -> (Vec<String>, String) {
    let [first, second] = candidates;
    let read = |candidates: [&str; 2]| {
        let checked = module(&format!(
            "{}const fn calls(d: dict<str, i64>) -> i64 => {body}\n",
            operator(name, public, &candidates)
        ));
        let found = if checked.rejected {
            codes(&checked)
        } else {
            let mut calls = selected(&checked, "calls");
            calls.retain(|call| call.starts_with(name));
            calls.extend(codes(&checked));
            calls
        };
        (found, checked.report)
    };
    let (found, report) = read([first, second]);
    assert_eq!(found, read([second, first]).0, "{report}");
    (found, report)
}

fn codes(checked: &Checked) -> Vec<String> {
    (checked.findings.iter())
        .map(|found| found.code.as_str().to_string())
        .collect()
}

const WARNING: &str = "local:warning/operator.sequence_reading";
/// EXPR-9: brackets read as a set or a dictionary (#4062).
const BRACES: &str = "local:warning/sequence.braces_expected";
const AMBIGUOUS: &str = "operator/operator.ambiguous";

/// ERR-1: a warning is no error, one of the compiler's own included, so
/// the shared assertion counts neither.
#[test]
fn a_local_warning_is_no_ambiguous_call() {
    let candidates = [
        "(values: list<tuple<str, i64>>)",
        "(values: dict<str, i64>)",
    ];
    let checked = module(&format!(
        "{}const fn calls() -> i64 => pick([\"a\": 1])\n",
        operator("pick", "<C>(values: C)", &candidates)
    ));
    assert_eq!(codes(&checked), [WARNING], "{}", checked.report);
    checked.assert_ambiguous(0);
}

/// GEN-5g, conditions 1, 2 and 5: the list of pairs is preferred, and the
/// warning at the literal shows the binding that selects the dictionary.
#[test]
fn pairs_are_read_as_a_list_before_a_dictionary() {
    let candidates = [
        "(values: list<tuple<str, i64>>)",
        "(values: dict<str, i64>)",
    ];
    let (found, report) = call("pick", "<C>(values: C)", candidates, r#"pick(["a": 1])"#);
    assert_eq!(found, ["pick(list<tuple<str, i64>>)", WARNING], "{report}");
    assert!(
        report.contains(
            "read as a list (`list<tuple<str, i64>>`) and a dictionary reading also fits"
        ),
        "{report}"
    );
    assert!(
        report.contains(r#"bind `let entries: dict<str, i64> = {"a": 1}` and pass `entries`"#),
        "{report}"
    );
    // Condition 6: a dictionary its type supplies is no choice.
    let chosen = "pick(dict<str, i64>)";
    for (body, expected) in [
        ("pick(d)", &[chosen][..]),
        (r#"pick<dict<str, i64>>(["a": 1])"#, &[chosen, BRACES]),
    ] {
        let (found, report) = call("pick", "<C>(values: C)", candidates, body);
        assert_eq!(found, expected, "{report}");
    }
    // Braces name their kind (EXPR-9).
    let (found, report) = call("pick", "<C>(values: C)", candidates, r#"pick({"a": 1})"#);
    assert_eq!(found, ["pick(dict<str, i64>)"], "{report}");
}

/// GEN-5g, conditions 1, 2 and 7: a dictionary counts where a set does, at
/// any depth, and pairs are never a set of pairs.
#[test]
fn dictionary_readings_are_compared_with_the_others_of_the_call() {
    let public = "<C, D>(a: C, b: D)";
    // Each takes a list where the other does not.
    let crossed = [
        "(a: list<i64>, b: dict<str, i64>)",
        "(a: set<i64>, b: list<tuple<str, i64>>)",
    ];
    let (found, report) = call("both", public, crossed, r#"both([1, 2], ["a": 1])"#);
    assert_eq!(found, [AMBIGUOUS], "{report}");
    // The first takes both as a list, and the call warns at each.
    let lists = [
        "(a: list<i64>, b: list<tuple<str, i64>>)",
        "(a: set<i64>, b: dict<str, i64>)",
    ];
    let (found, report) = call("both", public, lists, r#"both([1, 2], ["a": 1])"#);
    let chosen = "both(list<i64>, list<tuple<str, i64>>)";
    assert_eq!(found, [chosen, WARNING, WARNING], "{report}");

    let pairs = ["(values: set<tuple<str, i64>>)", "(values: dict<str, i64>)"];
    let (found, report) = call("pick", "<C>(values: C)", pairs, r#"pick(["a": 1])"#);
    assert_eq!(found, ["pick(dict<str, i64>)", BRACES], "{report}");

    let nested = [
        "(values: list<list<tuple<str, i64>>>)",
        "(values: list<dict<str, i64>>)",
    ];
    let (found, report) = call("pick", "<C>(values: C)", nested, r#"pick([["a": 1]])"#);
    let chosen = "pick(list<list<tuple<str, i64>>>)";
    assert_eq!(found, [chosen, WARNING], "{report}");
}

/// GEN-5g, conditions 3 and 7: empty brackets are any of the three, and
/// nothing orders a set and a dictionary, whatever R3 would make of them.
#[test]
fn empty_brackets_do_not_order_a_set_and_a_dictionary() {
    let public = "<A, C>(a: A, items: C)";
    let neither = [
        "(a: i64, items: set<i64>)",
        "(a: f64, items: dict<str, i64>)",
    ];
    let (found, report) = call("empty", public, neither, "empty(1, [])");
    assert_eq!(found, [AMBIGUOUS], "{report}");
    let listed = [
        "(a: f64, items: list<i64>)",
        "(a: i64, items: dict<str, i64>)",
    ];
    let (found, report) = call("empty", public, listed, "empty(1, [])");
    assert_eq!(found, ["empty(f64, list<i64>)", WARNING], "{report}");

    // Condition 2: a set beside a dictionary is no advantage to either, and
    // the list at the other literal decides.
    let public = "<A, B>(a: A, b: B)";
    let ahead = [
        "(a: list<i64>, b: set<i64>)",
        "(a: set<i64>, b: dict<str, i64>)",
    ];
    let (found, report) = call("both", public, ahead, "both([1], [])");
    assert_eq!(
        found,
        ["both(list<i64>, set<i64>)", WARNING, BRACES],
        "{report}"
    );

    // A list beside both others: one warning, with each binding.
    let checked = module(&format!(
        "{}const fn calls() -> i64 => pick([])\n",
        operator(
            "pick",
            "<C>(values: C)",
            &[
                "(values: set<i64>)",
                "(values: dict<str, i64>)",
                "(values: list<i64>)"
            ]
        )
    ));
    assert_eq!(codes(&checked), [WARNING], "{}", checked.report);
    assert!(
        checked
            .report
            .contains("a set or a dictionary reading also fits")
            && checked.report.contains("`let members: set<i64> = {,}`")
            && checked
                .report
                .contains("`let entries: dict<str, i64> = {:}`"),
        "{}",
        checked.report
    );
}

/// GEN-5g, condition 8: an `any` expects no collection, so pairs given to it
/// are the list they make.
#[test]
fn pairs_given_to_an_any_are_a_list_reading() {
    let candidates = ["(values: any)", "(values: dict<str, i64>)"];
    let (found, report) = call("pick", "<C>(values: C)", candidates, r#"pick(["a": 1])"#);
    assert_eq!(found, ["pick(any)", WARNING], "{report}");
    let (found, report) = call("pick", "<C>(values: C)", candidates, "pick(d)");
    assert_eq!(found, ["pick(dict<str, i64>)"], "{report}");
}
