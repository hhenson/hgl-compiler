//! What the comparison of two records finds, and what it refuses to read.

use super::*;

const RECORD: &str = "target hgraph\n\
    test demo::a\neval 7\ncell 0 1\ncell 2 3\nended\npassed\n\
    test demo::b\neval 12\ncell 0 0.5\nbroke units.none\neval 14\nended\npassed\n\
    test demo::c\nfailed 20\n";

/// What two records are found to differ in, with `accepted` and no case
/// pending but `demo::pending` on hgl-rust.
fn compared(left: &str, right: &str, accepted: &str) -> Comparison {
    let accepted = parse_accepted(accepted).unwrap();
    compare(
        &parse(left).unwrap(),
        &parse(right).unwrap(),
        &accepted,
        |target| {
            let listed = (target == CoreTarget::HglRust).then(|| "demo::pending".to_string());
            Ok(listed.into_iter().collect())
        },
    )
    .unwrap()
}

/// The one difference of `RECORD` from itself with `from` made `to`.
fn difference(from: &str, to: &str) -> String {
    assert_eq!(RECORD.matches(from).count(), 1, "{from}");
    let found = compared(RECORD, &RECORD.replace(from, to), "");
    assert_eq!((found.compared, found.different), (3, 1), "{found:?}");
    let [problem] = found.problems.as_slice() else {
        panic!("{found:?}");
    };
    problem.clone()
}

#[test]
fn equal_records_have_no_difference() {
    let found = compared(RECORD, RECORD, "");
    assert_eq!(
        found,
        Comparison {
            compared: 3,
            ..Comparison::default()
        }
    );
    assert_eq!(
        found.counts(),
        "tests: 3 compared, 0 different, 0 only on the left, 0 only on the right, \
         0 accepted, 0 pending"
    );
}

#[test]
fn the_first_difference_of_a_test_is_named() {
    assert_eq!(
        difference("cell 2 3", "cell 2 4"),
        "demo::a: line 7, at 2us\n    left:  cell 2 3\n    right: cell 2 4"
    );
    // A cell too many at the end, and one too few.
    assert_eq!(
        difference("cell 2 3\n", "cell 2 3\ncell 5 9\n"),
        "demo::a: line 7, at 5us\n    left:  ended\n    right: cell 5 9"
    );
    assert_eq!(
        difference("cell 2 3\n", ""),
        "demo::a: line 7, at 2us\n    left:  cell 2 3\n    right: ended"
    );
    // Another time: the earlier of the two is where they part.
    assert_eq!(
        difference("cell 2 3", "cell 1 3"),
        "demo::a: line 7, at 1us\n    left:  cell 2 3\n    right: cell 1 3"
    );
    assert_eq!(
        difference("broke units.none", "ended"),
        "demo::b: line 12\n    left:  broke units.none\n    right: ended"
    );
    // A run on one side alone, and another outcome.
    assert_eq!(
        difference("eval 14\nended\n", ""),
        "demo::b: line 14\n    left:  eval 14\n    right: passed"
    );
    assert_eq!(
        difference("failed 20", "stopped"),
        "demo::c: line 20\n    left:  failed 20\n    right: stopped"
    );
}

/// The record of the program that the SDK test runs, with one cell changed by
/// hand (#3001).
#[test]
fn a_wrong_cell_of_a_real_record_is_named_with_its_test_line_and_time() {
    let record = include_str!("../../../hgl_cli/tests/fixtures/demo.recorded.txt");
    assert!(compared(record, record, "").problems.is_empty());
    let cell = r#"cell 1 delta<dict<str, i64>>(updated: ["c": 3], removed: ["b"])"#;
    assert_eq!(record.matches(cell).count(), 1);
    let found = compared(record, &record.replace(cell, &cell.replace('3', "4")), "");
    let [problem] = found.problems.as_slice() else {
        panic!("{found:?}");
    };
    assert!(
        problem.starts_with(&format!(
            "demo.recorded::a_lost_key: line 43, at 1us\n    left:  {cell}"
        )),
        "{problem}"
    );
}

#[test]
fn a_test_of_one_side_differs_unless_the_other_target_is_not_to_run_it() {
    let less = RECORD.replace("test demo::c\nfailed 20\n", "");
    let found = compared(RECORD, &less, "");
    assert_eq!(
        (found.compared, found.only_left, found.only_right),
        (2, 1, 0)
    );
    assert_eq!(found.problems, ["demo::c: only on the left"]);
    // One the target did not run is not on its side.
    let not_run = RECORD.replace("failed 20", "not run");
    let found = compared(&not_run, RECORD, "");
    assert_eq!(
        (found.compared, found.only_left, found.only_right),
        (2, 0, 1)
    );
    assert_eq!(found.problems, ["demo::c: only on the right"]);

    // #3047: keep the skipped test in the comparison even though the right
    // record omits it and the two other tests agree.
    let found = compared(&not_run, &less, "");
    assert_eq!(found.compared, 2);
    assert_eq!(
        found.problems,
        [
            "demo::c: did not run on the left, and hgraph does not list it as not run yet",
            "demo::c: did not run on the right, and hgraph does not list it as not run yet",
        ]
    );

    let more = format!("{RECORD}test demo::pending\npassed\n");
    let rust = on_rust(RECORD);
    let not_run = format!("{rust}test demo::pending\nnot run\n");
    for (left, right) in [
        (&more, &rust),
        (&rust, &more),
        (&more, &not_run),
        (&not_run, &more),
    ] {
        let found = compared(left, right, "");
        assert_eq!((found.pending, found.problems.len()), (1, 0), "{found:?}");
    }
    // The list is that of the side that lacks the test, not of the other.
    let found = compared(RECORD, &on_rust(&more), "");
    assert_eq!((found.pending, found.only_right), (0, 1), "{found:?}");
}

#[test]
fn absent_pending_cases_fail_only_for_modules_in_the_records() {
    let rust = on_rust(RECORD);
    for (left, right, side) in [
        (RECORD, rust.as_str(), "right"),
        (rust.as_str(), RECORD, "left"),
    ] {
        let found = compared(left, right, "");
        assert_eq!(
            found.problems,
            [format!(
                "demo::pending: listed as not run yet by hgl-rust on the {side}, \
                 and absent from both records: take it off the list"
            )]
        );
    }
    let other = RECORD.replace("demo::", "other::");
    assert!(compared(&other, &on_rust(&other), "").problems.is_empty());
}

/// The checked-in baseline covers the whole Rust list, including modules
/// that may disappear entirely between revisions.
#[test]
fn rust_pending_cases_are_in_the_baseline_record() -> Result<()> {
    let baseline = parse(include_str!(
        "../../../../runtime/rust/tests/baseline/hgraph.txt"
    ))?;
    for name in pending_cases(CoreTarget::HglRust)? {
        assert!(
            baseline.tests.contains_key(name.as_str()),
            "{name} is absent from the baseline"
        );
    }
    Ok(())
}

/// #3047: an explicit skip does not hide an unlisted omission on either side.
#[test]
fn a_test_that_neither_target_ran_needs_both_lists() {
    let skipped = format!("{RECORD}test demo::pending\nnot run\n");
    for left in [RECORD, &skipped] {
        let found = compared(left, &on_rust(&skipped), "");
        assert_eq!(found.compared, 3);
        assert_eq!(
            found.problems,
            ["demo::pending: did not run on the left, and hgraph does not list it as not run yet"]
        );
    }
    let unlisted = skipped.replace("demo::pending", "demo::unlisted");
    let found = compared(&unlisted, &on_rust(&unlisted), "");
    assert_eq!(
        found.problems,
        [
            "demo::unlisted: did not run on the left, and hgraph does not list it as not run yet",
            "demo::unlisted: did not run on the right, and hgl-rust does not list it as not run yet",
            "demo::pending: listed as not run yet by hgl-rust on the right, \
             and absent from both records: take it off the list",
        ]
    );
    let rust = on_rust(&skipped);
    let found = compared(&rust, &rust, "");
    assert_eq!((found.compared, found.pending), (3, 1));
    assert!(found.problems.is_empty());
}

/// #3047: gaps can excuse missing individual tests, but zero comparisons
/// cannot establish agreement.
#[test]
fn a_comparison_requires_a_test_that_both_targets_ran() {
    let left = "target hgraph\ntest demo::pending\npassed\n";
    let right = "target hgl-rust\ntest demo::pending\nnot run\n";
    let found = compared(left, right, "");
    assert_eq!((found.compared, found.pending), (0, 1));
    assert_eq!(found.problems, ["no tests ran on both sides"]);
}

/// The same record, written by hgl-rust.
fn on_rust(record: &str) -> String {
    record.replace("target hgraph\n", "target hgl-rust\n")
}

/// A test on the list of a target that did run it is a difference, on either
/// side, whether or not the other side ran it and is equal, and no accepted
/// difference excuses it (#3041).
#[test]
fn a_listed_test_that_ran_is_to_be_taken_off_the_list() {
    let more = format!("{RECORD}test demo::pending\npassed\n");
    let rust = on_rust(&more);
    let problem = |side| {
        format!(
            "demo::pending: ran on the {side}, and hgl-rust lists it as not run yet: \
             take it off the list"
        )
    };
    assert_eq!(compared(&rust, &more, "").problems, [problem("left")]);
    assert_eq!(compared(&more, &rust, "").problems, [problem("right")]);
    assert_eq!(
        compared(&rust, &rust, "").problems,
        [problem("left"), problem("right")]
    );
    let found = compared(RECORD, &rust, "");
    assert_eq!(
        found.problems,
        [problem("right"), "demo::pending: only on the right".into()]
    );
    let other = rust.replace("test demo::pending\npassed", "test demo::pending\nstopped");
    let found = compared(&more, &other, &entry("demo::pending"));
    assert_eq!(
        (found.accepted, found.problems),
        (1, vec![problem("right")])
    );
}

/// An entry of a list of accepted differences.
fn entry(test: &str) -> String {
    format!(
        "[[difference]]\ntest = \"{test}\"\nkind = \"failure-order\"\n\
         reason = \"two nodes fail in one cycle\"\nissue = \"hgl-compiler#1\"\n"
    )
}

#[test]
fn an_accepted_difference_is_none_and_one_not_needed_is() {
    let other = RECORD.replace("units.none", "units.other");
    let found = compared(RECORD, &other, &entry("demo::b"));
    assert_eq!((found.different, found.accepted), (1, 1));
    assert!(found.problems.is_empty());

    for (right, test) in [(RECORD, "demo::b"), (RECORD, "demo::gone")] {
        let found = compared(RECORD, right, &entry(test));
        assert_eq!(
            found.problems,
            [format!(
                "{test}: accepted as a difference, and is none: take it off the list"
            )]
        );
    }
    // The records of another suite do not judge it.
    assert!(
        compared(RECORD, RECORD, &entry("elsewhere::b"))
            .problems
            .is_empty()
    );
}

/// #3047: an accepted difference requires two runs.
#[test]
fn an_accepted_difference_cannot_excuse_a_missing_run() {
    let absent = RECORD.replace("test demo::c\nfailed 20\n", "");
    let skipped = RECORD.replace("failed 20", "not run");
    let accepted = entry("demo::c");
    for other in [&absent, &skipped] {
        for (left, right, side) in [(RECORD, other.as_str(), "left"), (other, RECORD, "right")] {
            let found = compared(left, right, &accepted);
            assert_eq!((found.compared, found.different, found.accepted), (2, 0, 0));
            assert!(
                found
                    .problems
                    .contains(&format!("demo::c: only on the {side}"))
            );
        }
    }
}

#[test]
fn a_list_of_accepted_differences_gives_each_a_reason_and_an_issue() {
    let whole = entry("demo::b");
    assert!(parse_accepted(&whole).is_ok());
    for (from, to) in [
        ("two nodes fail in one cycle", " "),
        ("hgl-compiler#1", "later"),
        ("failure-order", "other"),
        ("issue = \"hgl-compiler#1\"\n", ""),
        ("[[difference]]", "[[differences]]"),
    ] {
        assert!(parse_accepted(&whole.replace(from, to)).is_err(), "{from}");
    }
    assert!(parse_accepted(&format!("{whole}{whole}")).is_err());
    // The repository's own list.
    let list = include_str!("../../../hgl_hgraph/ci/accepted_differences.toml");
    parse_accepted(list).unwrap();
}

#[test]
fn what_is_no_record_is_refused() {
    for text in [
        "",
        "target hgraph\n",
        "target hgl-rust\n",
        "test demo::a\npassed\n",
        "target elsewhere\n",
        "target hgraph\ntest demo::a\n",
        "target hgraph\ntest demo::a\neval 7\ncell 0 1\n",
        "target hgraph\ntest demo::a\ncell 0 1\npassed\n",
        "target hgraph\ntest demo::a\neval 7\npassed\n",
        "target hgraph\ntest demo::a\neval 7\ncell soon 1\nended\npassed\n",
        "target hgraph\ntest demo::a\neval 7\nended 0\npassed\n",
        "target hgraph\ntest demo::a\neval 7\nended \npassed\n",
        "target hgraph\ntest demo::a\neval 7\nbroke\npassed\n",
        "target hgraph\ntest demo::a\neval 7\nbroke \npassed\n",
        "target hgraph\ntest demo::a\npassed 1\n",
        "target hgraph\ntest demo::a\nstopped 7\n",
        "target hgraph\ntest demo::a\neval 7\nstopped 7\n",
        "target hgraph\npassed\n",
        "target hgraph\ntest demo::a\npassed\ntest demo::a\npassed\n",
    ] {
        assert!(parse(text).is_err(), "{text:?}");
    }
    // A run its process or its limit cut short is left open.
    for outcome in ["stopped", "failed 0"] {
        let text = format!("target hgraph\ntest demo::a\neval 7\ncell 0 1\n{outcome}\n");
        assert!(parse(&text).is_ok(), "{outcome}");
    }
}
