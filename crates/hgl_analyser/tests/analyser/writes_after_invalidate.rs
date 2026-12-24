//! A write after `invalidate(out)` in one evaluation, where the program
//! shows it (TIME-7, core's END-4): `out.write_after_invalidate`.

use crate::common;

use common::module;

/// The lines at which `text`, a module with no `module` line of its own,
/// is rejected for a write after an `invalidate`; any other finding fails
/// the test. The first line of `text` is line 2.
fn rejected(text: &str) -> Vec<usize> {
    let checked = module(text);
    checked
        .summary()
        .iter()
        .map(|finding| {
            let line = finding
                .strip_suffix(" phase/out.write_after_invalidate TIME-7")
                .and_then(|place| place.split(':').nth(1))
                .and_then(|line| line.parse().ok());
            line.unwrap_or_else(|| panic!("{finding}\n{}", checked.report))
        })
        .collect()
}

/// The lines rejected in a node of `result` that takes `inputs` and whose
/// handler is `body`, a statement on each line from line 5.
fn in_handler(inputs: &str, result: &str, body: &str) -> Vec<usize> {
    rejected(&format!(
        "\nfn node({inputs}) -> {result} {{ inject out\n when {{\n{body}\n}} }}\n\
         struct Quote {{\n bid: f64\n ask: f64\n}}\n"
    ))
}

/// TIME-7: "The compiler rejects an assignment or a `return` ... where it
/// and the `invalidate` stand in one handler, every path to it passes the
/// `invalidate`".
#[test]
fn a_write_that_every_path_reaches_through_an_invalidate_rejects() {
    assert_eq!(
        in_handler("step: i64", "i64", "invalidate(out)\nout = step"),
        [6]
    );
    assert_eq!(
        in_handler("step: i64", "i64", "invalidate(out)\nreturn step"),
        [6]
    );
    // Each write is an error of its own, a compound one among them.
    assert_eq!(
        in_handler(
            "step: i64",
            "i64",
            "invalidate(out)\nout = step\nout += 1\nreturn 3"
        ),
        [6, 7, 8]
    );
    // On both branches, and in each case of a `switch`.
    assert_eq!(
        in_handler(
            "step: i64, clear: bool",
            "i64",
            "if clear { invalidate(out) } else { invalidate(out) }\nout = step"
        ),
        [6]
    );
    assert_eq!(
        in_handler(
            "step: i64, clear: bool",
            "i64",
            "switch clear {\ncase true: invalidate(out)\ncase false: invalidate(out)\n}\nout = step"
        ),
        [9]
    );
    // The other path returned.
    assert_eq!(
        in_handler(
            "step: i64, clear: bool",
            "i64",
            "if !clear { return step }\ninvalidate(out)\nif step > 1 { out = step }"
        ),
        [7]
    );
}

/// TIME-7: "Any other violation fails at the write as the program runs":
/// after an `invalidate` on some paths, in a loop, or in an earlier handler.
/// A write before the `invalidate` is none.
#[test]
fn a_write_that_a_path_reaches_without_an_invalidate_is_accepted() {
    for body in [
        "if clear { invalidate(out) }\nout = step",
        "out = step\ninvalidate(out)",
        "invalidate(out)\ninvalidate(out)",
        "invalidate(out)\nreturn",
        "if clear { invalidate(out) } else { out = step }",
        "for i in 0..<step { out = i\ninvalidate(out) }",
        "for i in 0..<step { invalidate(out) }\nout = step",
        "switch step {\ncase 1: invalidate(out)\ndefault: out = 1\n}\nout = step",
    ] {
        assert_eq!(
            in_handler("step: i64, clear: bool", "i64", body),
            [0; 0],
            "{body}"
        );
    }
    assert_eq!(
        rejected(concat!(
            "fn node(step: i64, clear: bool) -> i64 {\n",
            "    inject out\n",
            "    when modified(clear) { invalidate(out) }\n",
            "    when modified(step) { out = step }\n",
            "}\n",
        )),
        [0; 0]
    );
}

/// TIME-7: a write to a part of `out` gives a value to a part of what
/// `invalidate(out)` cleared, whatever its index is.
#[test]
fn a_write_of_a_part_of_an_invalidated_result_rejects() {
    assert_eq!(
        in_handler("step: f64", "Quote", "invalidate(out)\nout.bid = step"),
        [6]
    );
    assert_eq!(
        in_handler(
            "at: i64, step: f64",
            "list<f64, 2>",
            "invalidate(out)\nout[at] = step"
        ),
        [6]
    );
}

/// TIME-7: "a delta written out ... where no entry that is no constant and
/// no entry's value that may be null decides it, and no held delta".
#[test]
fn a_delta_written_out_rejects_where_it_gives_a_value() {
    let after = |inputs: &str, result: &str, value: &str| {
        !in_handler(inputs, result, &format!("invalidate(out)\nout = {value}")).is_empty()
    };
    // One that names no change makes a collection valid and empty.
    for (result, value) in [
        ("set<i64>", "delta<set<i64>>(removed: [1])"),
        ("set<i64>", "delta<set<i64>>()"),
        ("dict<i64, i64>", "delta<dict<i64, i64>>()"),
        ("list<i64>", "delta<list<i64>>()"),
        ("list<i64>", "delta<list<i64>>(size_modified: 0)"),
        ("list<i64>", "delta<list<i64>>(updated: [0: x])"),
        ("list<i64, 2>", "delta<list<i64, 2>>(updated: [0: x])"),
        ("i64?", "delta<i64?>()"),
        ("i64?", "null"),
        ("tuple<f64, i64>", "(null, x)"),
        ("tuple<f64, i64>", "(1.0, x)"),
    ] {
        assert!(after("x: i64", result, value), "{result} = {value}");
    }
    // One that leaves every part, or every position, without a value.
    for (result, value) in [
        ("Quote", "delta<Quote>()"),
        ("list<i64, 2>", "delta<list<i64, 2>>()"),
        ("list<i64>", "delta<list<i64>>(size_modified: 2)"),
        ("tuple<f64, i64>", "(null, null)"),
    ] {
        assert!(!after("x: i64", result, value), "{result} = {value}");
    }
    assert!(after("x: f64", "Quote", "delta<Quote>(bid: x)"));
    // Null leaves the field as it was, and a held delta may name nothing.
    assert!(!after("x: f64?", "Quote", "delta<Quote>(bid: x)"));
    assert!(!after("x: Quote", "Quote", "delta_value(x)"));
    // A branch that gives nothing.
    assert!(!after(
        "x: f64",
        "Quote",
        "if x > 0.0 { delta<Quote>(bid: x) } else { delta<Quote>() }"
    ));
}

/// TIME-7: "An input passed on writes the delta it received, and none
/// where it received none", which only the run says. One that publishes
/// whole is a value, and so is what a function gives.
#[test]
fn an_input_passed_on_is_left_to_the_run() {
    for body in [
        "invalidate(out)\nreturn quote",
        "invalidate(out)\nlet held = quote\nreturn held",
    ] {
        assert_eq!(
            in_handler("quote: set<i64>", "set<i64>", body),
            [0; 0],
            "{body}"
        );
    }
    assert_eq!(
        in_handler(
            "bid: f64",
            "Quote",
            "invalidate(out)\nreturn Quote(bid: bid, ask: 2.0)"
        ),
        [6]
    );
}

/// TIME-7, FN-16: "A designation always gives the whole `ref` result a
/// value for this check, so only the handler and the paths to the write
/// decide".
#[test]
fn a_designation_after_an_invalidate_rejects() {
    let node = |body: &str| in_handler("flag: bool, a: f64, ref low: f64", "ref f64", body);
    assert_eq!(node("invalidate(out)\nreturn a"), [6]);
    assert_eq!(node("invalidate(out)\nreturn low"), [6]);
    assert_eq!(node("invalidate(out)\nout = low"), [6]);
    assert_eq!(node("if flag { invalidate(out) }\nreturn low"), [0; 0]);
    assert_eq!(node("out = a\ninvalidate(out)"), [0; 0]);
}
