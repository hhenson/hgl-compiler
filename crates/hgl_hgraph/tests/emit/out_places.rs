//! An assignment to a part of `out` in a node that also invalidates a part of
//! it (TIME-7, END-11), and one of a delta that the target does not write
//! (TYPE-16). The programs run on the SDK in `hgl_cli`'s
//! `write_after_invalidate`.

use std::collections::VecDeque;

use hgl_analyser::hir::{NodeMut, Stmt, walk_statement_nodes_mut};

use super::{analysed, emit_with};
use hgl_hgraph::{CALLABLE_LIMITS, runtime::provides, transpile_for};

/// The C++ of the module `m`, whose text is `source`.
#[track_caller]
fn unit(source: &str) -> String {
    let emitted = emit_with(&[("m.hgl", source)], &provides);
    assert_eq!(emitted.reported, [""; 0]);
    let files = &emitted.output.files;
    let unit = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    unit.expect("the module's unit").text.clone()
}

/// The body `body` of a node of the result `result`, which may read `i`.
fn node(result: &str, body: &str) -> String {
    format!(
        "module m\n\
         struct Quote {{ bid: f64\n    ask: f64 }}\n\
         struct Wide {{ rows: list<i64>\n    ask: i64\n    book: dict<str, i64>\n    \
         books: list<dict<str, i64>, 2> }}\n\
         struct RowBooks {{ rows: list<dict<str, i64>>\n    ask: i64 }}\n\
         const LAST: i64 = -1\n\
         fn f(i: i64) -> {result} {{\n    inject out\n    when {{\n{body}\n    }}\n}}\n"
    )
}

/// TIME-7. Read the bid before the ask has ever been written.
#[test]
fn a_read_between_field_writes_uses_the_output_child() {
    let cpp = unit(&node("Quote", "out.bid = 1.0\nout.ask = out.bid + 1.0"));
    assert!(
        cpp.contains("::hglrt::checked_whole(::hglrt::child<0>(out_))"),
        "{cpp}"
    );
    assert!(!cpp.contains("checked_whole(out_)"), "{cpp}");
}

/// TIME-7, END-11: a write is held against what was invalidated by its own
/// path, a fixed-list position known here among it: one written out, by a
/// constant's name, or from the end (EXPR-7).
#[test]
fn a_known_position_is_admitted_at_its_path() {
    for (result, taken, place, value, path) in [
        ("list<i64, 2>", "out[0]", "out[1]", "5", "1"),
        ("list<i64, 2>", "out[0]", "out[-1]", "5", "1"),
        ("list<i64, 2>", "out[0]", "out[LAST]", "5", "1"),
        ("list<Quote, 2>", "out[0].ask", "out[1].ask", "5.0", "1, 1"),
        (
            "tuple<i64, list<i64, 2>>",
            "out[0]",
            "out[1][0]",
            "5",
            "1, 0",
        ),
    ] {
        let body = format!("        invalidate({taken})\n        {place} = {value}");
        let unit = unit(&node(result, &body));
        let admitted = format!("invalidated_.admit<{path}>(place_");
        assert_eq!(unit.matches(&admitted).count(), 1, "{place}:\n{unit}");
        assert!(!unit.contains("invalidated_.admit(place_"), "{unit}");
        assert!(!unit.contains("invalidated_.lend("), "{unit}");
    }
}

/// TIME-7, END-11: a known position through a growing list checks
/// `Invalidation::admit` with a non-mutating `child` view before `out_position`
/// can extend the list, so a refused write never resizes `out` (#3183).
#[test]
fn a_growing_known_position_is_admitted_before_resizing() {
    for (result, taken, place, value, path, positions) in [
        ("list<i64>", "out[0]", "out[3]", "5", "3", 1),
        ("Wide", "out.ask", "out.rows[0]", "5", "0, 0", 1),
        ("Wide", "out.rows", "out.rows[2]", "5", "0, 2", 1),
        ("list<Quote>", "out[0].ask", "out[2].bid", "5.0", "2, 0", 1),
        ("list<list<i64>>", "out", "out[2][3]", "5", "2, 3", 2),
        ("list<list<i64, 2>>", "out", "out[2][-1]", "5", "2, 1", 2),
        ("list<list<i64>, 2>", "out", "out[0][2]", "5", "0, 2", 2),
    ] {
        let body =
            format!("        if i == 1 {{ invalidate({taken}) }}\n        {place} = {value}");
        let unit = unit(&node(result, &body));
        let admitted = unit.find(&format!("invalidated_.admit<{path}>(::hglrt::child"));
        let resized = unit.find("::hglrt::out_position(");
        assert!(admitted.is_some() && admitted < resized, "{place}:\n{unit}");
        assert_eq!(
            unit.matches("::hglrt::out_position(").count(),
            positions,
            "{place}:\n{unit}"
        );
        assert_eq!(unit.matches("invalidated_.admit").count(), 1, "{unit}");
        assert!(!unit.contains("invalidated_.lend("), "{unit}");
    }
}

/// EXPR-3, END-7, TIME-7, END-11: an entry makes its dictionary valid whatever
/// it is given, so the write is held against the dictionary before the entry is
/// added and before any list on the path is extended; `out_position` is never
/// evaluated twice (#3183).
#[test]
fn an_entry_is_admitted_at_its_dictionary_before_it_is_added() {
    for (result, place, value, path, positions) in [
        ("Wide", "out.book[\"a\"]", "5", "2", 0),
        ("Wide", "out.books[1][\"a\"]", "5", "3, 1", 1),
        ("RowBooks", "out.rows[2][\"a\"]", "5", "0, 2", 1),
        ("list<dict<str, i64>>", "out[2][\"a\"]", "5", "2", 1),
        (
            "list<dict<str, dict<str, i64>>>",
            "out[2][\"a\"][\"b\"]",
            "5",
            "2",
            1,
        ),
        (
            "list<list<dict<str, i64>>>",
            "out[1][2][\"a\"]",
            "5",
            "1, 2",
            2,
        ),
        ("dict<str, dict<str, i64>>", "out[\"a\"][\"b\"]", "5", "", 0),
        ("dict<str, list<i64>>", "out[\"a\"][i]", "5", "", 1),
    ] {
        let taken = if matches!(result, "Wide" | "RowBooks") {
            "out.ask"
        } else {
            "out"
        };
        let body =
            format!("        if i == 1 {{ invalidate({taken}) }}\n        {place} = {value}");
        let unit = unit(&node(result, &body));
        let admitted = unit.find(&format!("invalidated_.admit<{path}>("));
        let added = unit.find("::hglrt::out_entry(");
        assert!(admitted.is_some() && admitted < added, "{place}:\n{unit}");
        assert_eq!(
            unit.matches("::hglrt::out_position(").count(),
            positions,
            "{place}:\n{unit}"
        );
        if positions > 0 {
            let resized = unit.find("::hglrt::out_position(");
            assert!(admitted < resized, "{place}:\n{unit}");
        }
        assert_eq!(unit.matches("invalidated_.admit").count(), 1, "{unit}");
        assert!(!unit.contains("invalidated_.lend("), "{unit}");
    }
}

/// TIME-7, END-11: a position that only the run gives, an index from the end of
/// a list that grows among them, is looked at before the write, so a refused one
/// publishes nothing and extends no list (#3160).
#[test]
fn a_position_of_the_run_is_admitted_before_the_write() {
    // The number of positions that the run gives, and what follows the last.
    for (result, taken, place, value, run, rest) in [
        ("list<i64, 2>", "out[0]", "out[i]", "5", 1, "}"),
        ("list<i64>", "out[0]", "out[i]", "5", 1, "}"),
        ("list<i64>", "out[0]", "out[-1]", "5", 1, "}"),
        (
            "list<Quote, 2>",
            "out[0].ask",
            "out[i].ask",
            "5.0",
            1,
            ", 1}",
        ),
        ("list<list<i64>>", "out[0]", "out[i][-1]", "5", 2, "}"),
        ("Wide", "out.ask", "out.rows[i]", "5", 1, "}"),
        // An entry is held against its dictionary.
        ("Wide", "out.ask", "out.books[i][\"a\"]", "5", 1, "}"),
    ] {
        let body = format!("        invalidate({taken})\n        {place} = {value}");
        let unit = unit(&node(result, &body));
        let admitted = unit.find("invalidated_.admit(::hglrt::child");
        let placed = unit.find("auto place_");
        assert!(admitted.is_some() && admitted < placed, "{place}:\n{unit}");
        // The whole check, which a location may spread over several lines.
        let check = &unit[admitted.expect("the check")..placed.expect("the place")];
        assert_eq!(check.matches("::hglrt::list_place(").count(), run, "{unit}");
        let end = format!("){rest}, given_");
        assert!(check.contains(&end), "{place}:\n{unit}");
        assert!(!check.contains("out_position("), "{place}:\n{unit}");
        assert_eq!(unit.matches("invalidated_.admit").count(), 1, "{unit}");
        assert!(!unit.contains("invalidated_.lend("), "{unit}");
    }
}

/// TIME-7: a node that invalidates nothing writes the part alone.
#[test]
fn a_node_that_invalidates_nothing_asks_nothing() {
    for (result, place) in [
        ("list<i64, 2>", "out[0]"),
        ("list<i64>", "out[i]"),
        ("Wide", "out.book[\"a\"]"),
        ("Wide", "out.ask"),
    ] {
        let unit = unit(&node(result, &format!("        {place} = 5")));
        assert!(!unit.contains("invalidated_"), "{place}:\n{unit}");
    }
}

/// TIME-7, TYPE-16i, TYPE-16c (#1605): a delta that takes a field from a nullable
/// struct, or gives some positions of a nullable tuple, is written where a part
/// of `out` is given it, as where all of `out` is.
///
/// The analyser takes no delta at such a place yet (EXPR-5), so the program
/// gives each place a whole value, and the test exchanges it for the delta that
/// the node before it returns.
#[test]
fn a_delta_of_a_nullable_is_written_at_a_part_of_out() {
    let source = "module m\n\
        struct Pair { a: i64 = 1\n    b: i64 = 2 }\n\
        struct Own { note: Pair?\n    plain: Pair }\n\
        fn lost(x: i64) -> Pair? { when { return delta<Pair>(removed: {\"a\",}) } }\n\
        fn field(x: i64) -> Own { inject out\n    when { out.note = Pair() } }\n\
        fn inside(x: i64) -> Own { when { return delta<Own>(note: delta<Pair>(removed: {\"b\",})) } }\n\
        fn index(x: i64) -> list<Own, 1> { inject out\n    when { out[0] = Own(note: null, plain: Pair()) } }\n\
        fn again(x: i64) -> Own { when { return delta<Own>(note: delta<Pair>(removed: {\"b\",})) } }\n\
        fn key(x: i64) -> dict<str, Own> { inject out\n    when { out[\"k\"] = Own(note: null, plain: Pair()) } }\n\
        fn some(x: i64) -> tuple<i64, i64>? { when { return delta<tuple<i64, i64>>(updated: (1, null)) } }\n\
        fn position(x: i64) -> tuple<tuple<i64, i64>?, i64> { inject out\n    when { out[0] = (1, 2) } }\n\
        fn kept(x: i64) -> Pair { when { return delta<Pair>(removed: {\"a\",}) } }\n\
        fn own(x: i64) -> Own { inject out\n    when { out.plain = Pair() } }\n";
    let (sources, mut program, mut diagnostics) = analysed(&[("m.hgl", source)]);
    let module = program.modules.iter_mut().find(|module| module.path == "m");
    let bodies = &mut module.expect("the module").bodies;
    let (mut deltas, mut wholes) = (VecDeque::new(), VecDeque::new());
    // Take each delta and give it to the place in the node after, then give the
    // whole value that stood there to the node that returned the delta.
    for body in bodies.iter_mut().flatten() {
        walk_statement_nodes_mut(&mut body.statements, &mut |node| match node {
            NodeMut::Statement(Stmt::Return {
                value: Some(value), ..
            }) => deltas.push_back(value.clone()),
            NodeMut::Statement(Stmt::AssignPlace { value, .. }) => {
                let delta = deltas.pop_front().expect("a node that returns a delta");
                wholes.push_back(std::mem::replace(value, delta));
            }
            _ => {}
        });
    }
    assert_eq!((deltas.len(), wholes.len()), (0, 5));
    for body in bodies.iter_mut().flatten() {
        walk_statement_nodes_mut(&mut body.statements, &mut |node| {
            if let NodeMut::Statement(Stmt::Return {
                value: Some(value), ..
            }) = node
            {
                *value = wholes.pop_front().expect("a whole value for each delta");
            }
        });
    }
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    transpile_for(&lowered, &provides, None, &mut diagnostics);
    // A delta keeps the place that it was written at.
    let reported: Vec<String> = diagnostics
        .as_slice()
        .iter()
        .map(|diagnostic| {
            let source = sources.file(diagnostic.primary.file);
            let line = source.line_col(diagnostic.primary.span.start).line;
            format!("{line} {}", diagnostic.message)
        })
        .collect();
    assert!(reported.is_empty(), "{reported:?}");
}

/// TIME-7g (#5881): a delta for an entry, or for a part of one, is asked whether it
/// gives the entry anything before the key is added. A whole value always does, and so
/// does a write of a position that extends a list.
#[test]
fn a_delta_for_an_entry_is_asked_before_the_key_is_added() {
    for (result, place, value, asked) in [
        ("dict<str, Row>", "out[id]", "q", true),
        ("dict<str, dict<str, Row>>", "out[id][id]", "q", true),
        ("dict<str, Desk>", "out[id].row", "q", true),
        ("dict<str, list<Row, 2>>", "out[id][1]", "q", true),
        ("dict<str, list<Row>>", "out[id][5]", "q", false),
        ("list<Row, 2>", "out[1]", "q", false),
        ("dict<str, Row>", "out[id]", "Row(a: 1, b: 2)", false),
        ("dict<str, i64>", "out[id]", "5", false),
    ] {
        let unit = unit(&format!(
            "module m\n\
             struct Row {{ a: i64\n    b: i64 }}\n\
             struct Desk {{ row: Row\n    n: i64 }}\n\
             export fn f(id: str, q: Row) -> {result} {{\n    inject out\n    \
             when {{ {place} = {value} }}\n}}\n"
        ));
        let guard = unit.find("if (::hglrt::entry_takes<decltype(");
        assert_eq!(guard.is_some(), asked, "{place} = {value}:\n{unit}");
        if asked {
            assert!(guard < unit.find("auto place_"), "{place}:\n{unit}");
        }
    }
}

/// EXPR-3 (#5881): a position of a fixed list in an entry is checked before the entry is
/// asked, as a write that gives nothing does not look it up. One that the program shows
/// to be there needs no check.
#[test]
fn a_position_in_an_entry_is_checked_before_the_entry_is_asked() {
    for (result, place, checks) in [
        ("dict<str, list<Row, 2>>", "out[id][n]", 1),
        ("dict<str, list<list<Row, 2>, 3>>", "out[id][n][n]", 2),
        ("dict<str, list<Row, 2>>", "out[id][1]", 0),
        ("dict<str, list<Row, 2>>", "out[id][-1]", 0),
        ("dict<str, Row>", "out[id]", 0),
    ] {
        let unit = unit(&format!(
            "module m\n\
             struct Row {{ a: i64\n    b: i64 }}\n\
             export fn f(id: str, n: i64, q: Row) -> {result} {{\n    inject out\n    \
             when {{ {place} = q }}\n}}\n"
        ));
        let check = "::hglrt::check_position<decltype(";
        assert_eq!(unit.matches(check).count(), checks, "{place}:\n{unit}");
        if checks > 0 {
            let guard = unit.find("if (::hglrt::entry_takes<decltype(");
            assert!(unit.rfind(check) < guard, "{place}:\n{unit}");
        }
    }
}

/// TYPE-14, TIME-7 (#5278): a null for a field whose `?` only marks omission
/// takes the field's value, by its path from `out` or from a dictionary's
/// entry. A nullable scalar field publishes its null.
#[test]
fn a_null_leaves_an_optional_atomic_field_out() {
    for (result, place, value, from) in [
        ("Trade", "out.tags", "v", Some("out_, {1}")),
        ("Trade", "out.tags", "null", Some("out_, {1}")),
        ("list<Trade>", "out[2].tags", "v", Some("out_, {2, 1}")),
        (
            "dict<i64, Trade>",
            "out[7].tags",
            "v",
            Some("::hglrt::out_entry(out_, 7), {1}"),
        ),
        ("Trade", "out.note", "null", None),
    ] {
        let unit = unit(&format!(
            "module m\n\
             struct Trade {{ id: i64\n    tags: atomic<list<i64>>?\n    note: str? }}\n\
             fn f(v: list<i64>?) -> {result} {{\n    inject out\n    \
             when {{ {place} = {value} }}\n}}\n"
        ));
        assert_eq!(
            unit.contains("::hglrt::give_or_withdraw("),
            from.is_some(),
            "{place} = {value}:\n{unit}"
        );
        if let Some(from) = from {
            let withdrawn = format!("::hglrt::withdraw_part({from}, ");
            assert!(unit.contains(&withdrawn), "{place} = {value}:\n{unit}");
            // END-4: only a field with a value is reached.
            assert!(
                unit.contains("[&] { if (::hglrt::fn_valid("),
                "{place} = {value}:\n{unit}"
            );
        }
    }
}
