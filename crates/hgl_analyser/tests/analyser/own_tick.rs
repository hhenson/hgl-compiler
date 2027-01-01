//! A node does not read the tick of its own result (TIME-9, core's END-3):
//! `out.tick_read`.

use crate::common;

use common::module;

/// What each statement of `body`, from line 5, reports in the `when` of a node
/// of `result`; `ref low` is an input of it.
fn in_handler(result: &str, body: &str) -> Vec<String> {
    module(&format!(
        "\nfn node(step: i64, at: i64, ref low: Quote) -> {result} {{ inject out\n \
         when modified(step) {{\n{body}\n}} }}\n\
         struct PlainQuote {{ bid: i64 }}\nstruct Quote {{\n bid: i64\n sizes: list<i64>\n prices: rolling_window<i64, 2>\n}}\n"
    ))
    .summary()
}

/// TIME-9: "`delta_value` and `modified` reject for `out` and for a place in
/// it (`out.tick_read`), in a handler's condition, in its body and in
/// `stop`".
#[test]
fn the_tick_of_a_nodes_own_result_is_not_read() {
    for (result, read, column) in [
        ("i64", "modified(out)", 18),
        ("i64", "delta_value(out)", 21),
        ("i64", "modified((out))", 19),
        ("dict<i64, i64>", "delta_value(out)", 21),
        ("dict<i64, i64>", "modified(out[at])", 18),
        ("dict<i64, i64>", "delta_value(out[1])", 21),
        ("Quote", "modified(out.bid)", 18),
        // TYPE-14: only an ordinary struct can be a nullable result.
        ("PlainQuote?", "modified(out.bid)", 18),
        ("Quote", "modified(getattr_(out, \"bid\"))", 18),
        ("Quote", "delta_value(out.bid)", 21),
        ("Quote", "modified(out.sizes[at])", 18),
        ("Quote", "delta_value(out.prices)", 21),
        ("rolling_window<i64, 2>", "delta_value(out)", 21),
        // A window of a duration, whose plain delta TYPE-11 rejects too.
        ("rolling_window<i64, 3s>", "delta_value(out)", 21),
    ] {
        assert_eq!(
            in_handler(result, &format!("let x = {read}")),
            [format!("m.hgl:5:{column} phase/out.tick_read TIME-9")],
            "{read} of {result}"
        );
    }
    assert_eq!(
        in_handler("i64", "let n: i64 = modified(out)"),
        ["m.hgl:5:23 phase/out.tick_read TIME-9"]
    );
    let checked = module(concat!(
        "fn node(step: i64) -> i64 {\n",
        "    inject out\n",
        "    when modified(out) { out = step }\n",
        "    when modified(step) && delta_value(out) > 2 { out = step }\n",
        "    when modified(step, out) { out = step }\n",
        "    stop { let last = modified(out) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:19 phase/out.tick_read TIME-9",
            "m.hgl:5:40 phase/out.tick_read TIME-9",
            "m.hgl:6:25 phase/out.tick_read TIME-9",
            "m.hgl:7:32 phase/out.tick_read TIME-9",
        ]
    );
}

/// TIME-9: "`removed_value` of a window that is `out` or a place in it rejects
/// with them. A read rejected with `out.tick_read` has that code alone,
/// whatever its guard or place."
#[test]
fn what_left_a_nodes_own_window_is_not_read() {
    for place in ["i64", "result<i64, error>"] {
        assert_eq!(
            in_handler(
                "rolling_window<i64, 2>",
                &format!("let x: {place} = removed_value(out)")
            ),
            [format!(
                "m.hgl:5:{} phase/out.tick_read TIME-9",
                25 + place.len()
            )]
        );
        assert_eq!(
            in_handler(
                "Quote",
                &format!("let x: {place} = removed_value(out.prices)")
            ),
            [format!(
                "m.hgl:5:{} phase/out.tick_read TIME-9",
                25 + place.len()
            )]
        );
    }
}

/// TIME-9: "`last_modified(out)` is not moved by the writes of the evaluation
/// that reads it. `out`, a part of it, `valid(out)` and `all_valid(out)` read
/// what the writes so far have made."
#[test]
fn the_other_reads_of_a_nodes_own_result_are_taken() {
    for read in [
        "last_modified(out)",
        "valid(out)",
        "all_valid(out)",
        "if valid(out.bid) { out.bid } else { 0 }",
    ] {
        let found = in_handler("Quote", &format!("let x = {read}"));
        assert!(
            found.iter().all(|finding| !finding.contains("tick_read")),
            "{read}: {found:?}"
        );
    }
    assert_eq!(in_handler("Quote", "let x = last_modified(out)"), [""; 0]);
}

/// FN-16: of a `ref` result, `modified` alone is `out.tick_read`; the others
/// are `ref.read`. An index in the place is read as any value is.
#[test]
fn a_ref_results_delta_is_ref_read() {
    let node = |body: &str| in_handler("ref Quote", body);
    assert_eq!(
        node("let x = modified(out)"),
        ["m.hgl:5:18 phase/out.tick_read TIME-9"]
    );
    assert_eq!(
        node("let x = modified(out.bid)"),
        ["m.hgl:5:18 phase/out.tick_read TIME-9"]
    );
    assert_eq!(
        node("let x = delta_value(out)"),
        ["m.hgl:5:9 phase/ref.read FN-16"]
    );
    assert_eq!(
        node("let x = delta_value(out.bid)"),
        ["m.hgl:5:21 phase/ref.read FN-16"]
    );
    assert_eq!(
        in_handler("ref list<i64, 2>", "let x = delta_value(out[0])"),
        ["m.hgl:5:21 phase/ref.read FN-16"]
    );
    assert_eq!(
        node("let x: i64 = removed_value(out.prices)"),
        ["m.hgl:5:28 phase/ref.read FN-16"]
    );
    assert_eq!(
        node("let x = valid(out)\nlet y = last_modified(out)"),
        [""; 0]
    );
    assert_eq!(
        in_handler("list<i64>", "let x = modified(out[nowhere])"),
        [
            "m.hgl:5:18 phase/out.tick_read TIME-9",
            "m.hgl:5:22 name/name.unknown UNIT-10",
        ]
    );
}

/// TIME-5, TIME-7: in `start` a read of `out` or of an input has the lifecycle
/// code alone.
#[test]
fn a_tick_read_in_start_is_the_lifecycle_error_alone() {
    let in_start = |result: &str, binding: &str| {
        module(&format!(
            "\nfn node(step: i64, ref low: Quote) -> {result} {{ inject out\n start {{\n\
             {binding}\n}}\n when {{ return low }} }}\n\
             struct Quote {{\n bid: i64\n prices: rolling_window<i64, 3s>\n}}\n"
        ))
        .summary()
    };
    for read in [
        "modified(out)",
        "delta_value(out)",
        "modified(out.bid)",
        "delta_value(out.bid)",
        "removed_value(out.prices)",
    ] {
        let found = in_start("ref Quote", &format!("let x = {read}"));
        assert!(
            matches!(found.as_slice(), [only] if only.ends_with("phase/out.lifecycle TIME-7")),
            "{read}: {found:?}"
        );
    }
    let typed = in_start("ref Quote", "let n: i64 = modified(out)");
    assert!(
        matches!(typed.as_slice(), [only] if only.ends_with("phase/out.lifecycle TIME-7")),
        "{typed:?}"
    );
    let checked = module(concat!(
        "fn node(step: i64) -> rolling_window<i64, 3s> {\n",
        "    inject out\n",
        "    start { let x = delta_value(out) }\n",
        "    when { return step }\n",
        "}\n",
    ));
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "phase/out.lifecycle");
    for read in [
        "delta_value(low)",
        "delta_value(low.prices)",
        "delta_value(low.bid)",
        "removed_value(low.prices)",
    ] {
        let found = in_start("ref Quote", &format!("let x = {read}"));
        assert!(
            matches!(found.as_slice(), [only] if only.ends_with("phase/input.lifecycle TIME-5")),
            "{read}: {found:?}"
        );
    }
}

/// FN-16, TYPE-11: a ref child has no readable delta, including duration windows.
#[test]
fn a_ref_window_child_delta_reports_only_the_ref_read() {
    let checked = module(concat!(
        "struct Quote { prices: rolling_window<i64, 3s> }\n",
        "fn node(ref low: Quote) -> ref Quote {\n",
        "    when {\n",
        "        let d = delta_value(low.prices)\n",
        "        return low\n",
        "    }\n",
        "}\n",
    ));
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "phase/ref.read");
    assert_eq!(finding.primary, "low.prices");
}

/// TIME-9, TYPE-9: what an atomic or a window holds is no endpoint, of an
/// input or of `out`.
#[test]
fn a_part_of_a_value_is_no_place_of_its_own() {
    for (result, read) in [
        ("atomic<Quote>", "modified(out.bid)"),
        ("rolling_window<i64, 2>", "modified(out[0])"),
        ("Quote", "removed_value(out.bid)"),
    ] {
        let found = in_handler(result, &format!("let x: bool = {read}"));
        assert!(
            found
                .iter()
                .any(|finding| finding.contains("phase/endpoint.argument"))
                && found.iter().all(|finding| !finding.contains("tick_read")),
            "{read}: {found:?}"
        );
    }
}

/// FN-16: reading a child's tick after assigning a ref result still
/// reports the reference read alone.
#[test]
fn reads_of_a_designated_result_child_report_once() {
    for (ty, read, primary) in [
        ("Quote", "delta_value(out.bid)", "out.bid"),
        ("list<i64, 2>", "delta_value(out[0])", "out[0]"),
        ("Quote", "removed_value(out.prices)", "out.prices"),
    ] {
        let checked = module(&format!(
            "struct Quote {{ bid: i64\n prices: rolling_window<i64, 2> }}\n\
             fn node(ref input: {ty}) -> ref {ty} {{\n\
                 inject out\n\
                 when modified(input) {{\n\
                     out = input\n\
                     let value = {read}\n\
                 }}\n\
             }}"
        ));
        let [finding] = checked.findings.as_slice() else {
            panic!("{}", checked.report);
        };
        assert_eq!(finding.code, "phase/ref.read");
        assert_eq!(finding.primary, primary);
    }
}
