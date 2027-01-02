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
        ("set<i64>", "delta<set<i64>>(removed: {1,})"),
        ("set<i64>", "delta<set<i64>>()"),
        ("dict<i64, i64>", "delta<dict<i64, i64>>()"),
        ("list<i64>", "delta<list<i64>>()"),
        ("list<i64>", "delta<list<i64>>(size_modified: 0)"),
        ("list<i64>", "delta<list<i64>>(updated: {0: x})"),
        ("list<i64, 2>", "delta<list<i64, 2>>(updated: {0: x})"),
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

/// TIME-7, GEN-7q.5: reading the body again for a constant argument
/// cannot turn the generic relay into a declaration error.
#[test]
fn a_generic_relay_keeps_its_declared_input_type() {
    for relay in ["return a", "let held = a\nreturn held"] {
        assert_eq!(
            rejected(&format!(
                "fn relay<T>(a: T, const k: i64) -> T {{\n inject out\n when {{\n\
                 invalidate(out)\n {relay}\n }}\n}}\n\
                 fn call_relay(x: i64) -> i64 => relay(x, 1)\n"
            )),
            [0; 0],
            "{relay}"
        );
    }
}

/// TIME-7, TYPE-10: the size on both sides of a relay is the same
/// instance argument, even when the body is read again for a constant.
#[test]
fn a_generic_list_relay_uses_the_instance_size() {
    assert_eq!(
        rejected(
            "fn relay<const N: i64>(xs: list<i64, N>, const k: i64) -> list<i64, N> {\n\
             inject out\n when all_valid(xs) {\n invalidate(out)\n return xs\n }\n}\n\
             fn used(x: list<i64, 2>) -> list<i64, 2> => relay<2>(x, 1)\n"
        ),
        [0; 0]
    );
}

/// TIME-7, TYPE-9: an atomic result takes a whole list whatever the
/// element type. The declaration already shows the write.
#[test]
fn a_generic_list_written_to_an_atomic_result_rejects() {
    assert_eq!(
        rejected(
            "fn wrap<T>(xs: list<T, 2>, const k: i64) -> atomic<list<T, 2>> {\n\
             inject out\n when all_valid(xs) {\n invalidate(out)\n return xs\n }\n}\n\
             fn used(x: list<i64, 2>) -> atomic<list<i64, 2>> => wrap<i64>(x, 1)\n"
        ),
        [6]
    );
}

/// GEN-7q.1,5, TIME-7: rereading for a constant argument keeps the
/// declared type parameter inside a nullable input.
#[test]
fn a_nullable_generic_input_remains_a_relay_on_reread() {
    assert_eq!(
        rejected(
            "fn relay<T>(const k: i64, a: T?) -> T? {\n inject out\n when {\n\
             invalidate(out)\n return a\n }\n}\n\
             fn call_relay(x: i64?) -> i64? => relay<i64>(1, x)\n"
        ),
        [0; 0]
    );
}

/// GEN-7q.5, TIME-7, ERR-14: a generic list child keeps its declared
/// type on reread, including through an inferred binding.
#[test]
fn a_generic_list_child_remains_a_relay_on_reread() {
    for relay in ["return xs[0]", "let held = xs[0]\nreturn held"] {
        assert_eq!(
            rejected(&format!(
                "fn relay<T>(xs: list<T, 2>, const k: i64) -> T {{\n inject out\n\
                 when all_valid(xs) {{\n invalidate(out)\n {relay}\n }}\n}}\n\
                 fn call_relay(x: list<i64, 2>) -> i64 => relay(x, 1)\n"
            )),
            [0; 0],
            "{relay}"
        );
    }
}

/// TIME-7, ERR-14: taking the nullable form of a checked input or child
/// preserves its identity when it is passed on.
#[test]
fn checked_endpoints_pass_on_to_nullable_results() {
    assert_eq!(
        rejected(
            "fn relay_list(xs: list<i64>) -> list<i64>? {\n inject out\n\
             when valid(xs) {\n invalidate(out)\n return xs\n }\n}\n\
             fn relay_entry(d: dict<str, set<i64>>) -> set<i64>? {\n inject out\n\
             when all_valid(d) {\n invalidate(out)\n return d[\"a\"]\n }\n}\n"
        ),
        [0; 0]
    );
}

/// TIME-7, ERR-14: writing a type reads the whole input or child.
#[test]
fn only_an_inferred_let_passes_on_an_endpoint() {
    for (inputs, read) in [
        ("quote: Quote", "quote"),
        ("quotes: list<Quote, 2>", "quotes[0]"),
    ] {
        for (annotation, expected) in [("", vec![]), (": Quote", vec![8])] {
            let body = format!(
                "if all_valid({read}) {{\ninvalidate(out)\nlet held{annotation} = {read}\n\
                 return held\n}}"
            );
            assert_eq!(in_handler(inputs, "Quote", &body), expected, "{body}");
        }
    }
}

/// TIME-7, TYPE-16, CTRL-10: a nullable delta slot is always supplied
/// when every arm reaching the write gives a non-null value.
#[test]
fn delta_slots_follow_the_arms_that_reach_the_write() {
    for (other, rejects) in [("2.0", true), ("null", false)] {
        let slot = format!("if c {{ 1.0 }} else {{ {other} }}");
        for place in ["out", "out.bid"] {
            let body = format!("invalidate({place})\nreturn delta<Quote>(bid: {slot})");
            let expected = if rejects { vec![6] } else { vec![] };
            assert_eq!(in_handler("c: bool", "Quote", &body), expected, "{body}");
        }
        let tuple = "tuple<f64, f64>";
        let write = format!("delta<{tuple}>(updated: ({slot}, null))");
        assert_eq!(after("c: bool", tuple, "", &write), rejects, "{write}");
    }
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

/// CTRL-9, TIME-3: a handler's condition runs before its body, and stands in
/// the handler. The body runs only where the condition is true, so it follows
/// what stands after an `&&`.
#[test]
fn an_invalidate_in_the_condition_precedes_the_body() {
    let node = |condition: &str| {
        rejected(&format!(
            "fn node(step: i64, clear: bool) -> i64 {{\n inject out\n when ({condition}) {{\n\
             return step\n}} }}\n"
        ))
    };
    for condition in [
        "if clear { invalidate(out)\n true } else { invalidate(out)\n step > 0 }",
        "clear && { invalidate(out)\n true }",
        "!(clear || { invalidate(out)\n false })",
    ] {
        let line = 5 + condition.matches('\n').count();
        assert_eq!(node(condition), [line], "{condition}");
    }
    for condition in [
        "if clear { invalidate(out)\n true } else { step > 0 }",
        "clear || { invalidate(out)\n true }",
    ] {
        assert_eq!(node(condition), [0; 0], "{condition}");
    }
}

/// Whether `value`, assigned after `before` and in a node that takes
/// `inputs`, rejects.
fn after(inputs: &str, result: &str, before: &str, value: &str) -> bool {
    let body = format!("invalidate(out)\n{before}\nout = {value}");
    let last = 7 + before.matches('\n').count();
    match in_handler(inputs, result, &body).as_slice() {
        [] => false,
        [line] if *line == last => true,
        other => panic!("{other:?}: {body}"),
    }
}

/// TYPE-16e: what a list's delta leaves follows from the size the list has,
/// which an earlier write of the evaluation may have moved.
#[test]
fn a_list_delta_is_read_with_the_size_an_earlier_write_leaves() {
    let list = |before: &str, value: &str| after("clear: bool", "list<i64>", before, value);
    let sized = "out = delta<list<i64>>(size_modified: 2)";
    assert!(list("", "delta<list<i64>>()"));
    assert!(list("", "delta<list<i64>>(size_modified: -1)"));
    assert!(!list(sized, "delta<list<i64>>()"));
    assert!(!list(sized, "delta<list<i64>>(size_modified: -1)"));
    assert!(!list(
        &format!("if clear {{ {sized} }}"),
        "delta<list<i64>>()"
    ));
    // Left with none whatever it had, and invalidated again.
    assert!(list(sized, "delta<list<i64>>(size_modified: 0)"));
    assert!(list(
        &format!("{sized}\ninvalidate(out)"),
        "delta<list<i64>>()"
    ));
    // A list in a list, and a write that moves no list's size.
    let nested = |before: &str, value: &str| after("x: i64", "list<list<i64>>", before, value);
    let empty = "delta<list<list<i64>>>(updated: {0: delta<list<i64>>()})";
    assert!(nested("", empty));
    assert!(!nested(
        "out = delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: 2)})",
        empty
    ));
    assert!(after(
        "x: i64",
        "tuple<Quote, list<i64>>",
        "out = (delta<Quote>(), null)",
        "(null, delta<list<i64>>())"
    ));
}

/// TIME-7, TYPE-16e/h: an empty or out-of-range removal leaves a nested
/// list's size alone.
#[test]
fn ignored_list_removals_keep_child_sizes() {
    for removed in ["{,}", "{1,}"] {
        let before = format!(
            "out = delta<list<list<i64>>>(updated: {{0: delta<list<i64>>(size_modified: 2)}})\n\
             out = delta<list<list<i64>>>(removed: {removed})"
        );
        assert!(after(
            "x: i64",
            "list<list<i64>>",
            &before,
            "delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: -2)})"
        ));
    }
}

/// TYPE-16h.6, TIME-7: an in-range removal of an unset child preserves its
/// slots, so a later reduction can leave one slot and give it a value.
#[test]
fn removing_an_unset_list_keeps_its_slots() {
    assert!(after(
        "x: i64",
        "list<list<i64>>",
        "out = delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: 2)})\n\
         out = delta<list<list<i64>>>(removed: {0,})",
        "delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: -1, updated: {0: 7})})"
    ));
}

/// TIME-9, TYPE-16h.6, TIME-7: a fixed list whose only child has unset
/// slots is itself unset, so removing it preserves the child's slots.
#[test]
fn removing_an_unset_fixed_list_keeps_its_child_slots() {
    let fixed = "list<list<i64>, 1>";
    let result = format!("list<{fixed}>");
    for removed in ["", "(removed: {0,})"] {
        let mut before = format!(
            "out = delta<{result}>(updated: {{0: delta<{fixed}>(updated: \
             {{0: delta<list<i64>>(size_modified: 2)}})}})"
        );
        if !removed.is_empty() {
            before.push_str(&format!("\nout = delta<{result}>{removed}"));
        }
        let write = format!(
            "delta<{result}>(updated: {{0: delta<{fixed}>(updated: \
             {{0: delta<list<i64>>(size_modified: -1, updated: {{0: 7}})}})}})"
        );
        assert!(after("x: i64", &result, &before, &write), "{removed}");
    }
}

/// TIME-9, TYPE-16h.6: a set child makes the fixed list removable.
/// The first write gives a value. After removal the reduced size no
/// longer guarantees that position zero exists (TIME-7, TYPE-16f).
#[test]
fn removing_a_valid_fixed_list_can_clear_its_child_slots() {
    let fixed = "list<list<i64>, 1>";
    let result = format!("list<{fixed}>");
    let body = format!(
        "invalidate(out)\n\
         out = delta<{result}>(updated: {{0: delta<{fixed}>(updated: \
         {{0: delta<list<i64>>(size_modified: 2, updated: {{0: 3}})}})}})\n\
         out = delta<{result}>(removed: {{0,}})\n\
         out = delta<{result}>(updated: {{0: delta<{fixed}>(updated: \
         {{0: delta<list<i64>>(size_modified: -1, updated: {{0: 7}})}})}})"
    );
    assert_eq!(in_handler("x: i64", &result, &body), [6]);
}

/// TIME-7: a write through a dictionary key leaves its siblings alone.
#[test]
fn a_dictionary_write_keeps_sibling_list_sizes() {
    assert!(after(
        "xs: list<i64>",
        "tuple<dict<i64, list<i64>>, list<i64>>",
        "out[0][0] = xs",
        "(null, delta<list<i64>>())"
    ));
}

/// TIME-7, TYPE-16e: a reduction can empty a list on every path even
/// when the paths disagree on its size.
#[test]
fn a_reduction_uses_the_upper_size_across_branches() {
    let before = "if flag { out = delta<list<i64>>(size_modified: 1) } \
                  else { out = delta<list<i64>>(size_modified: 2) }";
    for (count, rejects) in [(-1, false), (-2, true)] {
        assert_eq!(
            after(
                "flag: bool",
                "list<i64>",
                before,
                &format!("delta<list<i64>>(size_modified: {count})")
            ),
            rejects
        );
    }
}

/// TIME-7, TYPE-16e: the size each list has is its own, and what the writes
/// before it leave it with.
#[test]
fn each_list_has_the_size_the_writes_of_its_own_place_leave() {
    let pair =
        |before: &str, value: &str| after("x: i64", "tuple<list<i64>, list<i64>>", before, value);
    let first = "out = (delta<list<i64>>(size_modified: 2), null)";
    assert!(pair(first, "(null, delta<list<i64>>())"));
    assert!(!pair(first, "(delta<list<i64>>(), null)"));
    // An input passed on to a place, by a literal and by a constant
    // (EXPR-7), is left to the run, and to that place alone.
    for index in ["1", "2 - 1"] {
        let input = |value: &str| {
            after(
                "xs: list<i64>",
                "tuple<list<i64>, list<i64>>",
                &format!("out[{index}] = xs"),
                value,
            )
        };
        assert!(input("(delta<list<i64>>(), null)"), "{index}");
        assert!(!input("(null, delta<list<i64>>())"), "{index}");
    }

    // A size that is known shrinks to one that is.
    let list = |before: &str, value: &str| after("x: i64", "list<i64>", before, value);
    let two = "out = delta<list<i64>>(size_modified: 2)";
    assert!(list(two, "delta<list<i64>>(size_modified: -2)"));
    assert!(list(two, "delta<list<i64>>(size_modified: -3)"));
    assert!(!list(two, "delta<list<i64>>(size_modified: -1)"));
    assert!(list(
        &format!("{two}\nout = delta<list<i64>>(size_modified: -1)"),
        "delta<list<i64>>(size_modified: -1)"
    ));
    assert!(!list(
        "out = delta<list<i64>>(size_modified: x)",
        "delta<list<i64>>(size_modified: -2)"
    ));

    // A position that a list drops comes back empty.
    let nested = |before: &str, value: &str| after("x: i64", "list<list<i64>>", before, value);
    let sized = "delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: 2)})";
    let empty = |at: &str| format!("delta<list<list<i64>>>(updated: {{{at}: delta<list<i64>>()}})");
    assert!(nested(&format!("out = {sized}"), &empty("1")));
    assert!(!nested(&format!("out = {sized}"), &empty("0")));
    assert!(!nested(&format!("out = {sized}"), &empty("x")));
    let dropped = "out = delta<list<list<i64>>>(updated: {0: delta<list<i64>>(size_modified: 2), \
                   1: delta<list<i64>>(size_modified: 2)})\n\
                   out = delta<list<list<i64>>>(size_modified: -1)";
    assert!(nested(dropped, &empty("1")));
    assert!(!nested(dropped, &empty("0")));
}

/// TIME-7: a pass of a loop finds the lists as the passes before it left
/// them, and one that no pass moves is as it was before the loop.
#[test]
fn a_loop_reads_a_list_as_an_earlier_pass_leaves_it() {
    let body = |body: &str| {
        in_handler(
            "step: i64",
            "list<i64>",
            &format!("invalidate(out)\n{body}"),
        )
    };
    let empty = "out = delta<list<i64>>()";
    let two = "out = delta<list<i64>>(size_modified: 2)";
    // Two positions with no value, in each pass that reaches the empty one.
    assert_eq!(
        body(&format!(
            "for i in 0..<step {{\nif i > 0 {{\n{empty}\n}}\n{two}\n}}"
        )),
        [0; 0]
    );
    assert_eq!(
        body(&format!(
            "var i = 0\nwhile i < step {{\nif i > 0 {{\n{empty}\n}}\n{two}\ni += 1\n}}"
        )),
        [0; 0]
    );
    // The loop may leave them to what follows it, or not have run.
    assert_eq!(
        body(&format!("for i in 0..<step {{\n{two}\n}}\n{empty}")),
        [0; 0]
    );
    // One that grows with each pass has no size the program shows.
    assert_eq!(
        body("for i in 0..<step {\nout = delta<list<i64>>(size_modified: -1)\nout[i] = 1\n}").len(),
        1
    );
    // No pass moves it before the empty one, or each clears it again.
    assert_eq!(body(&format!("for i in 0..<step {{\n{empty}\n}}")).len(), 1);
    assert_eq!(
        body(&format!(
            "for i in 0..<step {{\ninvalidate(out)\n{empty}\n{two}\n}}"
        ))
        .len(),
        1
    );
}

/// TYPE-16f: "An `updated` entry at or past the size that a `size_modified`
/// ... gives contradicts it: ... the write that publishes it fails", so it
/// gives no value and stays `value.index_out_of_range`.
#[test]
fn an_update_outside_the_size_its_delta_gives_is_left_to_the_run() {
    let quotes = |updated: &str, size: &str| {
        format!("delta<list<Quote>>(updated: {{{updated}}}, size_modified: {size})")
    };
    let two = "out = delta<list<Quote>>(size_modified: 2)";
    let cleared = format!("if clear {{ {two} }}");
    let (gives, empty) = ("delta<Quote>(bid: 1.0)", "delta<Quote>()");
    // The result, the write before, the write and whether it rejects.
    let mut rows = Vec::new();
    let mut quote = |before: &str, updated: String, size: &str, rejects: bool| {
        rows.push((
            "list<Quote>",
            before.to_string(),
            quotes(&updated, size),
            rejects,
        ));
    };
    for entry in [gives, empty] {
        for key in ["0", "x"] {
            quote(two, format!("{key}: {entry}"), "-2", false);
            quote("", format!("{key}: {entry}"), "-1", false);
        }
        quote(two, format!("1: {entry}"), "-1", false);
    }
    // One that fits gives its value, and so does a size of none alone.
    quote(two, format!("0: {gives}"), "-1", true);
    quote("", format!("1: {gives}"), "2", true);
    quote(two, format!("0: {gives}, 1: {gives}"), "-1", false);
    quote(two, ":".to_string(), "-2", true);
    // Only the run says whether it fits.
    quote("", format!("0: {gives}"), "x", false);
    quote(&cleared, format!("0: {gives}"), "-1", false);
    // A list in a list, and a fixed one that has no position.
    let inner = "delta<list<i64>>(updated: {0: 1}, size_modified: -1)";
    rows.push((
        "list<list<i64>>",
        String::new(),
        format!("delta<list<list<i64>>>(updated: {{0: {inner}}})"),
        false,
    ));
    rows.push((
        "list<i64, 0>",
        String::new(),
        "delta<list<i64, 0>>(updated: {x: 1})".to_string(),
        false,
    ));

    // One module holds a node for each row, seven lines long.
    let nodes: String = (0..)
        .zip(&rows)
        .map(|(at, (result, before, value, _)): (usize, _)| {
            format!(
                "fn node{at}(x: i64, clear: bool) -> {result} {{\ninject out\nwhen {{\n\
                 invalidate(out)\n{before}\nout = {value}\n}} }}\n"
            )
        })
        .collect();
    let lines = rejected(&format!("{nodes}struct Quote {{ bid: f64 }}\n"));
    for (at, (_, before, value, rejects)) in rows.iter().enumerate() {
        assert_eq!(
            lines.contains(&(2 + 7 * at + 5)),
            *rejects,
            "{before}: {value}"
        );
    }
    assert_eq!(lines.len(), rows.iter().filter(|row| row.3).count());
}

/// TIME-7: a loop forgets what its passes move, however many readings that
/// takes, and nothing else.
#[test]
fn a_loop_keeps_what_no_pass_moves() {
    let (one, two, three) = ("list<i64>", "list<list<i64>>", "list<list<list<i64>>>");
    let sized = |of: &str, size: &str| format!("delta<{of}>(size_modified: {size})");
    let part = |of: &str, at: &str, entry: &str| format!("delta<{of}>(updated: {{{at}: {entry}}})");
    let first = |delta: &str| format!("out = ({delta}, null)");
    let start = [
        "invalidate(out)".to_string(),
        format!("out = ({}, {})", sized(three, "2"), sized(one, "2")),
        first(&part(three, "0", &sized(two, "2"))),
    ]
    .join("\n");
    // Each reading moves the lists one deeper than the reading before it:
    // where a list has no known size, a count dropped may drop its first
    // position, and what that holds.
    let body = [
        first(&part(three, "0", &part(two, "0", &sized(one, "2")))),
        first(&part(three, "0", &sized(two, "-1"))),
        first(&part(three, "0", &part(two, "1", &sized(one, "2")))),
        first(&part(three, "0", &part(two, "0", &sized(one, "-2")))),
        first(&sized(three, "-1")),
        first(&part(three, "2", &sized(two, "2"))),
    ]
    .join("\n");
    // The inner reduction drops at most two positions and always empties
    // its list. The sibling that no pass moves also empties after the loop.
    let last = format!("out = (null, {})", sized(one, "-2"));
    assert_eq!(
        in_handler(
            "step: i64",
            &format!("tuple<{three}, {one}>"),
            &format!("{start}\nfor i in 0..<step {{\n{body}\n}}\n{last}")
        ),
        [12, 16]
    );
}

/// Runs `work` on the stack the compiler gives the analyser, which deep
/// nesting needs (`hgl_analyser::stack_size`).
fn on_analyser_stack(work: fn()) {
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(work)
        .expect("a thread starts")
        .join()
        .expect("the work passes");
}

/// How deep the lists and the loops of the tests below are nested. Work that
/// doubles with each level does not end at this depth.
const DEEP: usize = 30;

/// TYPE-16e: where two paths meet, each list is read once, however deep.
#[test]
fn lists_nested_deep_are_read_once_where_paths_meet() {
    on_analyser_stack(|| {
        let ty = |depth: usize| format!("{}i64{}", "list<".repeat(depth), ">".repeat(depth));
        let nested = |inner: &str| {
            (2..=DEEP).fold(inner.to_string(), |entry, depth| {
                format!("delta<{}>(updated: {{0: {entry}}})", ty(depth))
            })
        };
        let before = format!(
            "out = {}\nif clear {{ var kept = 1 }}",
            nested("delta<list<i64>>(size_modified: 2)")
        );
        let deep = |inner: &str| after("clear: bool", &ty(DEEP), &before, &nested(inner));
        assert!(!deep("delta<list<i64>>()"));
        assert!(deep("delta<list<i64>>(size_modified: -2)"));
    });
}

/// TIME-7: a loop is read again in each reading of the loop around it, and
/// starts from what it came to there.
#[test]
fn loops_nested_deep_are_read_from_what_they_came_to() {
    on_analyser_stack(|| {
        let two = "delta<list<i64>>(size_modified: 2)";
        let loops = |inner: &str, before: &str, after: &dyn Fn(usize) -> String| {
            (0..DEEP).rev().fold(inner.to_string(), |inner, depth| {
                format!(
                    "{before}for i{depth} in 0..<step {{\n{inner}\n{}\n}}",
                    after(depth)
                )
            })
        };
        // Each loop starts from an empty list.
        let cleared = loops(
            "invalidate(out)\nout = delta<list<i64>>()",
            "invalidate(out)\n",
            &|_| format!("out = {two}"),
        );
        // Two lines for each loop, and the innermost `invalidate`.
        assert_eq!(
            in_handler("step: i64", "list<i64>", &cleared),
            [5 + 2 * DEEP + 1]
        );
        // Each moves a list of its own, so each finds other lists moved.
        let lists = |at: usize, delta: &str| {
            let mut lists = ["null"; DEEP];
            lists[at] = delta;
            format!("out = ({})", lists.join(", "))
        };
        let moved = loops(&lists(0, "delta<list<i64>>()"), "", &|depth| {
            lists(depth, two)
        });
        assert_eq!(
            in_handler(
                "step: i64",
                &format!("tuple<{}>", ["list<i64>"; DEEP].join(", ")),
                &format!("invalidate(out)\n{moved}")
            ),
            [0; 0]
        );
    });
}

/// UNIT-13: a size is read as the constant it is, and null is as a size left
/// out (TYPE-16).
#[test]
fn a_constant_size_is_read_as_a_literal_is() {
    let node = |size: &str| {
        rejected(&format!(
            "const zero: i64 = 0\nconst two: i64 = 2\n\
             const none: i64? = null\n\
             fn node(step: i64) -> list<i64> {{\n inject out\n when {{\n invalidate(out)\n\
             return delta<list<i64>>(size_modified: {size})\n}} }}\n"
        ))
    };
    for size in ["zero", "(zero)", "two - 2", "null", "none", "(none)"] {
        assert_eq!(node(size), [9], "{size}");
    }
    for size in ["two", "step"] {
        assert_eq!(node(size), [0; 0], "{size}");
    }
}

/// TYPE-16d: each entry of a delta is read as what the part it names takes,
/// at every depth.
#[test]
fn a_delta_inside_a_delta_is_read_with_the_part_it_names() {
    let part = |inputs: &str, result: &str, value: &str| after(inputs, result, "", value);
    let list = "list<tuple<i64, i64>, 1>";
    let entry = |value: &str| format!("delta<{list}>(updated: {{0: {value}}})");
    assert!(!part("x: i64", list, &entry("(null, null)")));
    assert!(part("x: i64", list, &entry("(null, x)")));
    let held = "tuple<tuple<i64, i64>, i64>";
    assert!(!part("x: i64", held, "((null, null), null)"));
    assert!(part("x: i64", held, "((x, null), null)"));
    // Every position of the result is a `T?`: a value of it is whole, and
    // its delta held is one that the run reads.
    let nullable = "tuple<i64?, i64?>";
    assert!(part("x: i64", nullable, "(null, null)"));
    assert!(!part("x: tuple<i64?, i64?>", nullable, "delta_value(x)"));
}

/// EXPR-9: the last entry of a key is the one that counts.
#[test]
fn an_entry_that_a_later_one_may_replace_does_not_decide() {
    let list = |entries: &str| {
        after(
            "i: i64",
            "list<Quote, 2>",
            "",
            &format!("delta<list<Quote, 2>>(updated: {{{entries}}})"),
        )
    };
    let (gives, empty) = ("delta<Quote>(bid: 1.0)", "delta<Quote>()");
    assert!(!list(&format!("0: {gives}, i: {empty}")));
    assert!(!list(&format!("i: {gives}, 0: {empty}")));
    assert!(list(&format!("0: {gives}, 1: {empty}")));
    assert!(list(&format!("0: {empty}, i: {gives}")));
    assert!(list(&format!("0: {gives}, i: {gives}")));
}

/// EXPR-1, UNIT-13: a key in parentheses is the constant it holds.
#[test]
fn a_grouped_constant_key_is_told_from_another() {
    for (key, lines) in [
        ("one", vec![8]),
        ("(one)", vec![8]),
        ("((one))", vec![8]),
        ("(step)", vec![]),
    ] {
        assert_eq!(
            rejected(&format!(
                "const one: i64 = 1\nstruct Quote {{ bid: f64 }}\n\
                 fn node(step: i64) -> list<Quote, 2> {{\n inject out\n when {{\n invalidate(out)\n\
                 return delta<list<Quote, 2>>(updated: {{0: delta<Quote>(bid: 1.0), {key}: delta<Quote>()}})\n}} }}\n"
            )),
            lines,
            "{key}"
        );
    }
}

/// FN-19, TIME-3: an entry of a temporal pack is an input.
#[test]
fn an_entry_of_a_pack_passed_on_is_left_to_the_run() {
    let node = |inputs: &str, body: &str| {
        rejected(&format!(
            "fn node({inputs}) -> set<i64> {{\n inject out\n when {{\n invalidate(out)\n{body}\n}} }}\n\
             fn used(a: set<i64>, b: set<i64>) -> set<i64> => node(a, b)\n"
        ))
    };
    assert_eq!(node("xs: ...set<i64>", "return xs[0]"), [0; 0]);
    assert_eq!(
        node("xs: ...set<i64>", "let held = xs[0]\nreturn held"),
        [0; 0]
    );
    // FN-19, GEN-7q.5: a homogeneous pack keeps its declared element type.
    assert_eq!(
        rejected(
            "fn first<T>(xs: ...T) -> T {\n inject out\n when {\n\
             invalidate(out)\n return xs[0]\n }\n}\n\
             fn used(x: i64) -> i64 => first(x)\n"
        ),
        [0; 0]
    );
}

/// TIME-7: "Every other `return` and assignment writes a value": of a hook's
/// `var`, of an input whose type is not the place's, and of what an `if`
/// comes to.
#[test]
fn an_input_that_is_not_passed_on_rejects() {
    for (inputs, result, body, line) in [
        ("xs: set<i64>", "set<i64>", "var held = xs\nreturn held", 7),
        (
            "reading: i64",
            "rolling_window<i64, 3>",
            "return reading",
            6,
        ),
        ("quote: atomic<Quote>", "Quote", "return quote", 6),
        (
            "quote: Quote",
            "atomic<Quote>",
            "if all_valid(quote) { return quote }",
            6,
        ),
        (
            "a: set<i64>, b: set<i64>, first: bool",
            "set<i64>",
            "return if first { a } else { b }",
            6,
        ),
    ] {
        assert_eq!(
            in_handler(inputs, result, &format!("invalidate(out)\n{body}")),
            [line],
            "{body}"
        );
    }
    // Each read of these is guarded, for the check of a whole read (TIME-1).
    for (inputs, result, value, input) in [
        ("quote: Quote", "Quote?", "quote", "quote"),
        ("quotes: list<Quote, 2>", "Quote", "quotes[0]", "quotes[0]"),
        (
            "prices: rolling_window<i64, 3>",
            "rolling_window<i64, 3>",
            "prices",
            "prices",
        ),
    ] {
        let body = format!("invalidate(out)\nif all_valid({input}) {{ return {value} }}");
        assert_eq!(in_handler(inputs, result, &body), [0; 0], "{value}");
    }
}

/// CTRL-10: an arm that leaves the handler writes nothing.
#[test]
fn an_arm_that_returns_does_not_decide() {
    let node = |value: &str| after("skip: bool", "i64", "", value);
    assert!(node("if skip { return } else { 7 }"));
    assert!(node("if skip { 7 } else { return }"));
    assert!(!after(
        "skip: bool",
        "Quote",
        "",
        "if skip { return } else { delta<Quote>() }"
    ));
}

/// TYPE-16b: "as a temporal value it publishes whole, so its own delta is
/// itself".
#[test]
fn a_result_that_is_a_delta_is_given_a_whole_value() {
    assert!(after("x: i64", "delta<Quote>", "", "delta<Quote>()"));
    assert!(after("x: delta<Quote>", "delta<Quote>", "", "x"));
}

/// TYPE-9, TYPE-16g: the delta of a nullable struct that sets no field gives
/// it no value, and the nullable's own delta with none publishes a null.
#[test]
fn a_nullable_struct_is_given_a_value_by_a_field_or_a_null() {
    let quote = |value: &str| after("x: f64", "Quote?", "", value);
    assert!(!quote("delta<Quote>()"));
    assert!(!quote("delta<Quote?>(value: delta<Quote>())"));
    assert!(quote("delta<Quote>(bid: x)"));
    assert!(quote("delta<Quote?>()"));
}

/// END-4: "after `invalidate(out.b)`, `out.b = 2` ... `out = Pair(a: 1, b: 2)`,
/// `out = delta<Pair>(b: 2)`" reject, and `out.a = 1` does not (#2024).
#[test]
fn a_write_that_gives_an_invalidated_part_a_value_rejects() {
    let after = |result: &str, part: &str, write: &str| {
        let body = format!("invalidate({part})\n{write}");
        in_handler("step: f64, at: i64, held: Quote", result, &body) == [6]
    };
    for write in [
        "out.ask = step",
        "out.ask += step",
        "out = Quote(bid: 1.0, ask: 2.0)",
        "return Quote(bid: 1.0, ask: 2.0)",
        "out = delta<Quote>(ask: 2.0)",
        "out = delta<Quote>(bid: 1.0, ask: 2.0)",
        "out = if at > 1 { Quote(bid: 1.0, ask: 2.0) } else { Quote(bid: 3.0, ask: 4.0) }",
    ] {
        assert!(after("Quote", "out.ask", write), "{write}");
    }
    for write in [
        "out.bid = step",
        "out = delta<Quote>()",
        "out = delta<Quote>(bid: 1.0)",
        "out = delta<Quote>(removed: {\"ask\",})",
        // An input passed on is left to the run, as after `invalidate(out)`.
        "if all_valid(held) { out = held }",
    ] {
        assert!(!after("Quote", "out.ask", write), "{write}");
    }
    for (write, rejects) in [
        ("out[1] = at", true),
        ("out = (1, 2)", true),
        ("out = (null, 2)", true),
        ("out = delta<tuple<i64, i64>>(updated: (null, 2))", true),
        ("out[0] = at", false),
        ("out = (1, null)", false),
        (
            "out = delta<tuple<i64, i64>>(updated: (1, null), removed: {1,})",
            false,
        ),
    ] {
        assert_eq!(
            after("tuple<i64, i64>", "out[1]", write),
            rejects,
            "{write}"
        );
    }
    for (write, rejects) in [
        ("out = [1, 2]", true),
        ("out = delta<list<i64, 2>>(updated: {1: 5})", true),
        ("out = delta<list<i64, 2>>(updated: {0: 5})", false),
        // Which position it writes, only the run says.
        ("out = delta<list<i64, 2>>(updated: {at: 5})", false),
    ] {
        assert_eq!(after("list<i64, 2>", "out[1]", write), rejects, "{write}");
    }
}

/// END-4, TYPE-9 (#1605): a part of a nullable result is a part of its V. A
/// null gives none of them a value.
#[test]
fn a_write_that_gives_a_part_of_a_nullable_a_value_rejects() {
    let after = |result: &str, part: &str, write: &str| {
        let body = format!("invalidate({part})\n{write}");
        in_handler("step: f64, at: i64, held: Quote?", result, &body) == [6]
    };
    for (write, rejects) in [
        ("out.ask = step", true),
        ("out = Quote(bid: 1.0, ask: 2.0)", true),
        ("return Quote(bid: 1.0, ask: 2.0)", true),
        ("out = delta<Quote>(ask: 2.0)", true),
        ("out = delta<Quote?>(value: delta<Quote>(ask: 2.0))", true),
        ("out.bid = step", false),
        ("out = null", false),
        ("out = delta<Quote?>()", false),
        ("out = delta<Quote>(bid: 1.0)", false),
        ("out = delta<Quote?>(value: delta<Quote>(bid: 1.0))", false),
        (
            "out = if at > 1 { Quote(bid: 1.0, ask: 2.0) } else { null }",
            false,
        ),
        // An input passed on is left to the run.
        ("if all_valid(held) { out = held }", false),
    ] {
        assert_eq!(after("Quote?", "out.ask", write), rejects, "{write}");
    }
    for (write, rejects) in [
        ("out[1] = at", true),
        ("out = (1, 2)", true),
        ("out = delta<tuple<i64, i64>>(updated: (null, 2))", true),
        ("out[0] = at", false),
        ("out = null", false),
        ("out = delta<tuple<i64, i64>>(updated: (1, null))", false),
    ] {
        assert_eq!(
            after("tuple<i64, i64>?", "out[1]", write),
            rejects,
            "{write}"
        );
    }
    // A nullable part on the way may hold a null, which leaves its parts out.
    for (part, rejects) in [("out[0]", true), ("out[0].ask", false)] {
        let write = "out = (Quote(bid: 1.0, ask: 2.0), 1)";
        assert_eq!(after("tuple<Quote?, i64>", part, write), rejects, "{part}");
    }
}

/// TIME-7: a complete value gives one "to each part its type always has ... and not
/// to what a ... `list<V>` ... may leave out". One written out for a list that grows is
/// left to the run, whatever it holds, and a delta that names the position is not.
#[test]
fn a_whole_list_that_grows_is_left_to_the_run() {
    for (result, part, write, rejects) in [
        ("list<i64>", "out[0]", "out = [7]", false),
        ("list<i64>", "out[0]", "return [7]", false),
        ("list<i64>", "out", "out = [7]", true),
        (
            "list<i64>",
            "out[0]",
            "out = delta<list<i64>>(updated: {0: 7})",
            true,
        ),
        ("list<i64, 1>", "out[0]", "out = [7]", true),
        ("list<list<i64>, 1>", "out[0]", "out = [[7]]", true),
        ("list<list<i64>, 1>", "out[0][0]", "out = [[7]]", false),
        ("list<list<i64, 1>>", "out[0][0]", "out = [[7]]", false),
        (
            "tuple<list<i64>, i64>",
            "out[0][0]",
            "out = ([7], 1)",
            false,
        ),
        ("tuple<list<i64>, i64>", "out[0]", "out = ([7], 1)", true),
    ] {
        let body = format!("invalidate({part})\n{write}");
        assert_eq!(
            in_handler("step: i64", result, &body) == [6],
            rejects,
            "{result}: {body}"
        );
    }
}

/// EXPR-7: an index from the end names the position it is, in the `invalidate`
/// and in the write, where the type says how many there are.
#[test]
fn an_index_from_the_end_names_an_invalidated_position() {
    let after = |part: &str, write: &str| {
        let body = format!("invalidate({part})\n{write}");
        in_handler("at: i64", "list<i64, 2>", &body) == [6]
    };
    for (part, write, rejects) in [
        (
            "out[-1]",
            "out = delta<list<i64, 2>>(updated: {1: 7})",
            true,
        ),
        (
            "out[-1]",
            "out = delta<list<i64, 2>>(updated: {0: 7})",
            false,
        ),
        ("out[-1]", "out[1] = at", true),
        ("out[-1]", "out[0] = at", false),
        ("out[1]", "out[-1] = at", true),
        ("out[1]", "out[-2] = at", false),
    ] {
        assert_eq!(after(part, write), rejects, "{part}: {write}");
    }
}

/// END-4: the place may be a part of a part, and what holds it, or is in it,
/// is written too.
#[test]
fn an_invalidated_part_of_a_part_is_held_apart_from_its_siblings() {
    let after = |part: &str, write: &str| {
        !rejected(&format!(
            "\nfn node(step: f64) -> Book {{ inject out\n when {{\ninvalidate({part})\n{write}\n}} }}\n\
             struct Quote {{\n bid: f64\n ask: f64\n}}\n\
             struct Book {{\n top: Quote\n low: Quote\n}}\n"
        ))
        .is_empty()
    };
    for (part, write, rejects) in [
        ("out.top.ask", "out.top.ask = step", true),
        ("out.top.ask", "out.top = Quote(bid: 1.0, ask: 2.0)", true),
        (
            "out.top.ask",
            "out = delta<Book>(top: delta<Quote>(ask: 2.0))",
            true,
        ),
        (
            "out.top.ask",
            "out = delta<Book>(top: delta<Quote>(bid: 2.0))",
            false,
        ),
        (
            "out.top.ask",
            "out = delta<Book>(low: delta<Quote>(ask: 2.0))",
            false,
        ),
        ("out.top.ask", "out.top.bid = step", false),
        ("out.top.ask", "out.low.ask = step", false),
        // A write inside a place that was invalidated gives it a value.
        ("out.top", "out.top.ask = step", true),
        ("out.top", "out.low.ask = step", false),
    ] {
        assert_eq!(after(part, write), rejects, "{part}: {write}");
    }
}

/// TIME-7: a part invalidated on some paths alone, in an earlier handler, or at
/// an index that only the run knows is left to the run.
#[test]
fn a_part_that_the_program_does_not_show_invalidated_is_left_to_the_run() {
    for (result, body) in [
        ("Quote", "if at > 1 { invalidate(out.ask) }\nout.ask = step"),
        ("Quote", "out.ask = step\ninvalidate(out.ask)"),
        ("list<f64, 2>", "invalidate(out[at])\nout = [1.0, 2.0]"),
        // The program does not say how long the list is, nor so which is last.
        (
            "list<f64>",
            "invalidate(out[-1])\nout = delta<list<f64>>(updated: {1: 2.0})",
        ),
    ] {
        assert_eq!(
            in_handler("step: f64, at: i64", result, body),
            [0; 0],
            "{body}"
        );
    }
    assert_eq!(
        in_handler(
            "step: f64, at: i64",
            "Quote",
            "if at > 1 { invalidate(out.ask) } else { invalidate(out) }\nout.ask = step"
        ),
        [6]
    );
}

/// CTRL-6, TIME-7: check the default itself, but merge only possible exits.
#[test]
fn an_unreachable_default_cannot_clear_an_invalidation() {
    for (other, expected) in [("case false: return", vec![10]), ("", vec![])] {
        let body =
            format!("switch b {{\ncase true: invalidate(out)\n{other}\ndefault: {{}}\n}}\nout = 1");
        assert_eq!(in_handler("b: bool", "i64", &body), expected);
    }
    assert_eq!(
        in_handler(
            "b: bool",
            "i64",
            "switch b {\ncase true: return\ncase false: return\ndefault: invalidate(out)\nout = 1\n}"
        ),
        [9]
    );
}

/// TIME-7, END-4, END-11: a constant key identifies the same entry in
/// a direct write and in an explicit update. EXPR-9 keeps the last entry.
#[test]
fn a_constant_dictionary_key_identifies_the_invalidated_entry() {
    let check = |body: &str| in_handler("x: i64", "dict<i64, i64>", body);
    assert_eq!(check("invalidate(out[0])\nout[0] = x"), [6]);
    assert_eq!(
        check("invalidate(out[-1])\nreturn delta<dict<i64, i64>>(updated: {(0 - 1): x})"),
        [6]
    );
    assert_eq!(
        in_handler(
            "x: i64",
            "dict<str, i64>",
            "invalidate(out[\"a\"])\nout = delta<dict<str, i64>>(updated: {\"a\": x})"
        ),
        [6]
    );
    // Different duration spellings denote one collection key.
    assert_eq!(
        in_handler(
            "x: i64",
            "dict<duration, i64>",
            "invalidate(out[60s])\nout[1m] = x"
        ),
        [6]
    );
    assert_eq!(
        in_handler(
            "x: f64",
            "dict<i64, Quote>",
            "invalidate(out[0].bid)\nreturn delta<dict<i64, Quote>>(updated: {0: delta<Quote>(bid: x)})"
        ),
        [6]
    );
    for write in [
        "out[1] = x",
        "out[x] = x",
        "return {1: x}",
        "return delta<dict<i64, i64>>(updated: {x: x})",
        "return delta<dict<i64, i64>>(removed: {0,})",
    ] {
        assert!(
            check(&format!("invalidate(out[0])\n{write}")).is_empty(),
            "{write}"
        );
    }
    assert!(check("invalidate(out[x])\nout[0] = x").is_empty());
}

/// END-11, TIME-7, TYPE-16e: an empty delta gives a cleared list a
/// value unless a resize has left it with unset positions.
#[test]
fn a_dictionary_entry_keeps_its_list_size() {
    let result = "dict<i64, list<i64>>";
    let write = |direct: bool, change: &str| {
        let delta = format!("delta<list<i64>>({change})");
        if direct {
            format!("out[0] = {delta}")
        } else {
            format!("out = delta<{result}>(updated: {{0: {delta}}})")
        }
    };
    for direct in [true, false] {
        let check =
            |body: &str| in_handler("x: i64", result, &format!("invalidate(out[0])\n{body}"));
        let empty = write(direct, "");
        assert_eq!(check(&empty), [6]);
        let resize = write(!direct, "size_modified: 2");
        assert!(check(&format!("{resize}\n{empty}")).is_empty());
        let reduce = write(direct, "size_modified: -2");
        assert_eq!(check(&format!("{resize}\n{reduce}")), [7]);
        assert_eq!(
            check(&format!(
                "out[1] = delta<list<i64>>(size_modified: 2)\n{empty}"
            )),
            [7]
        );
    }
}

/// EXPR-9, TIME-7: a possible replacement matters only when it can
/// leave the invalidated place without a value.
#[test]
fn a_dynamic_key_may_replace_a_known_update() {
    let check = |result: &str, entries: &str| {
        in_handler(
            "k: i64",
            result,
            &format!("invalidate(out[0])\nreturn delta<{result}>(updated: {{{entries}}})"),
        )
    };
    for entries in ["0: 1, k: 2", "k: 2, 0: 1"] {
        assert_eq!(check("dict<i64, i64>", entries), [6]);
    }
    let result = "dict<i64, list<i64>>";
    let gives = "0: delta<list<i64>>()";
    let unset = "k: delta<list<i64>>(size_modified: 2)";
    assert!(check(result, &format!("{gives}, {unset}")).is_empty());
    assert_eq!(check(result, &format!("{unset}, {gives}")), [6]);
}

/// TYPE-14, TIME-7: a null leaves a field of `V?` out where V is no ordinary
/// value type, and so gives it no value. A value that may be null is left to
/// the run. A null of a scalar field is a value.
#[test]
fn a_null_gives_a_left_out_field_no_value() {
    let check = |field: &str, value: &str| {
        rejected(&format!(
            "\nfn node(v: list<i64>?) -> Trade {{ inject out\n when {{\n\
             invalidate(out.{field})\nout.{field} = {value}\n}} }}\n\
             struct Box<T> {{ value: T }}\n\
             struct Trade {{\n tags: atomic<list<i64>>?\n note: str?\n \
             box: Box<atomic<list<i64>>>?\n}}\n"
        ))
    };
    assert!(check("tags", "null").is_empty());
    assert!(check("tags", "v").is_empty());
    assert_eq!(check("tags", "[1]"), [6]);
    assert_eq!(check("note", "null"), [6]);
    // TYPE-12: the field of the named type says that its `?` marks omission.
    assert!(check("box", "null").is_empty());
}

/// TIME-7, CTRL-16: the name of a pack loop is another constant in each pass,
/// so only the passes, or the writes of one pass, that name one key meet.
#[test]
fn a_pack_key_names_the_entry_of_its_own_pass() {
    let check = |body: &str, call: &str| {
        rejected(&format!(
            "fn f<...Ps>(x: i64, args: ...{{Ps}}) -> dict<str, i64> {{\n\
             inject out\nwhen valid(x) {{\n{body}\n}}\n}}\n\
             fn g(x: i64, s: str) -> dict<str, i64> => {call}\n"
        ))
    };
    for (body, call) in [
        (
            "for k in arg_keys(Ps) { if Ps[k] is str { invalidate(out[k]) } else { out[k] = x } }",
            "f(x, a: s, b: x)",
        ),
        (
            "for k in arg_keys(Ps) { if k == \"a\" { out[k] = x } else { invalidate(out[k]) } }",
            "f(x, b: x, a: x)",
        ),
        (
            "for k in arg_keys(Ps) {\nout[k] = x\ninvalidate(out[k])\n}",
            "f(x, a: x, b: x)",
        ),
    ] {
        assert!(check(body, call).is_empty(), "{body}");
    }
    // In one pass, and in two loops over the same keys, the entries meet.
    for body in [
        "for k in arg_keys(Ps) {\ninvalidate(out[k])\nout[k] = x\n}",
        "for k in arg_keys(Ps) { invalidate(out[k]) }\nfor j in arg_keys(Ps) { out[j] = x }",
        "for k in arg_keys(Ps) { invalidate(out[k]) }\nout[\"a\"] = x",
    ] {
        assert!(!check(body, "f(x, a: x)").is_empty(), "{body}");
    }
}

/// TIME-7, TYPE-16, CTRL-16: a projected key is made from the key of its own
/// pass, given as a field or worked out for one.
#[test]
fn a_projected_pack_key_names_the_entry_of_its_own_pass() {
    let check = |body: &str, call: &str| {
        rejected(&format!(
            "struct Key {{ id: str }}\n\
             fn f<...Ps>(x: i64, args: ...{{Ps}}) -> dict<Key with key {{.id}}, i64> {{\n\
             inject out\nwhen valid(x) {{\n{body}\n}}\n}}\n\
             fn g(x: i64) -> dict<Key with key {{.id}}, i64> => {call}\n"
        ))
    };
    for id in ["k", "k + \"x\""] {
        let same = format!(
            "for k in arg_keys(Ps) {{\ninvalidate(out[Key(id: {id})])\nout[Key(id: {id})] = x\n}}"
        );
        assert!(!check(&same, "f(x, a: x)").is_empty(), "{same}");
        // The write of one pass is not of the entry that another clears.
        let apart = format!(
            "for k in arg_keys(Ps) {{\nif k == \"a\" {{ invalidate(out[Key(id: {id})]) }} \
             else {{ out[Key(id: {id})] = x }}\n}}"
        );
        assert!(check(&apart, "f(x, a: x, b: x)").is_empty(), "{apart}");
    }
    let fixed = "for k in arg_keys(Ps) { invalidate(out[Key(id: k)]) }\nout[Key(id: \"a\")] = x";
    assert!(!check(fixed, "f(x, a: x)").is_empty());
    assert!(check(fixed, "f(x, b: x)").is_empty());
}
