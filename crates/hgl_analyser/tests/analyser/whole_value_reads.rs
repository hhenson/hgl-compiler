//! The analyser against the whole read of a struct, a tuple and a fixed
//! list (TIME-1, TIME-4, TIME-5, TIME-9): admitted where its `all_valid`
//! holds, and rejected (`payload.unguarded`) where the read is seen when
//! the program is compiled and nothing admits it. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, check};
use hgl_analyser::hir::{ExprKind, Node, Stmt, walk_statement_nodes, walk_statements};

/// No lines.
const NONE: [&str; 0] = [];

/// A core that declares the endpoint operations as TIME-9 has core
/// declare them, with the operators the tests' symbols need.
const CORE: &str = concat!(
    "module core\n",
    "export native const fn valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn all_valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn modified<T>(input: endpoint<T>) -> bool\n",
    "export operator add_<L, R, O>(lhs: L, rhs: R) -> O\n",
    "native impl const fn add_(lhs: i64, rhs: i64) -> i64\n",
    "export operator gt_<L, R, O>(lhs: L, rhs: R) -> O\n",
    "native impl const fn gt_(lhs: i64, rhs: i64) -> bool\n",
);

/// Checks the core above with one file, `m.hgl`, of module `m`. The
/// `module` line is added, so the text given starts on line 2.
fn module(text: &str) -> Checked {
    check(&[("core.hgl", CORE), ("m.hgl", &format!("module m\n{text}"))])
}

/// TIME-1, TIME-4, TIME-7: returning a matching input passes on its
/// delta. The input needs ordinary admission even when only one field ticks.
#[test]
fn a_composite_input_passes_on_its_delta() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn relayed(quote: Quote) -> Quote {\n",
        "    when { return quote }\n",
        "}\n",
        "fn selected(quote: Quote) -> Quote {\n",
        "    when valid(quote) { return quote }\n",
        "}\n",
        "fn admitted(quote: Quote) -> Quote {\n",
        "    when all_valid(quote) { return quote }\n",
        "}\n",
        "fn pair_of(pair: tuple<i64, i64>) -> tuple<i64, i64> {\n",
        "    when { return pair }\n",
        "}\n",
        "fn slots(values: list<i64, 2>) -> list<i64, 2> {\n",
        "    when { return values }\n",
        "}\n",
        "fn pair_admitted(pair: tuple<i64, i64>, values: list<i64, 2>) -> list<i64, 2> {\n",
        "    when all_valid(pair) && all_valid(values) {\n",
        "        let held = pair\n",
        "        return values\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-1, TIME-7: a Quote can pass its delta to a nullable field.
/// TYPE-9: an atomic field takes the whole Quote instead.
#[test]
fn output_fields_pass_on_matching_inputs() {
    let checked = module(
        "struct Quote { bid: i64\n ask: i64 }
struct Book { quote: Quote? }
struct Snapshot { quote: atomic<Quote> }
fn forward(q: Quote) -> Book {
    inject out
    when { out.quote = q }
}
fn snapshot(q: Quote) -> Snapshot {
    inject out
    when { out.quote = q }
}",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:24 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );
}

/// TIME-1: "A dictionary and an unsized list hold what they hold: a read
/// of one whole requires its `valid` and no more." TIME-9: "`atomic<V>`
/// stops expansion", so an atomic struct is no collection.
#[test]
fn a_dictionary_an_unsized_list_and_an_atomic_are_read_whole_where_valid() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn book(prices: dict<str, i64>) -> dict<str, i64> {\n",
        "    when { return prices }\n",
        "}\n",
        "fn readings(values: list<i64>) -> list<i64> {\n",
        "    when { return values }\n",
        "}\n",
        "fn snapshot(quote: atomic<Quote>) -> atomic<Quote> {\n",
        "    when { return quote }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-1 and ERR-14: admission of the endpoint's whole does not
/// check the contents. The read can take the result or nullable form.
#[test]
fn admitted_whole_reads_take_the_requested_failure_form() {
    let checked = module(
        "fn inspect(book: dict<str, tuple<i64, i64>>, values: list<i64>) {
    when valid(book) && valid(values) {
        let checked: result<dict<str, tuple<i64, i64>>, error> = book
        let nullable: list<i64>? = values
    }
}",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut reads = Vec::new();
    walk_statement_nodes(&body(&checked, "inspect").statements, &mut |node| {
        if let Node::Statement(Stmt::Declare {
            value: Some(value), ..
        }) = node
        {
            reads.push(&value.kind);
        }
    });
    assert!(matches!(
        reads.as_slice(),
        [ExprKind::CheckedWhole(_), ExprKind::OrNull { result, .. }]
            if matches!(result.kind, ExprKind::CheckedWhole(_))
    ));
}

/// TIME-4: "The guard of a whole read of a struct, a tuple or a fixed
/// list ... is a test of `all_valid` of what it reads ... A `when`
/// header that has the test alone or as a top-level conjunct guards its
/// body". A guard "holds where the read stands: in the branch it holds
/// for, in the right operand of the `&&` it guards, and after a branch
/// that returns".
#[test]
fn a_test_of_all_valid_guards_a_whole_read() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "const fn spread(quote: Quote) -> i64 => quote.ask + quote.bid\n",
        "fn branch(quote: Quote) -> i64 {\n",
        "    when valid([]) {\n",
        "        if all_valid(quote) { return spread(quote) }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn after(quote: Quote) -> i64 {\n",
        "    when {\n",
        "        if !all_valid(quote) { return 0 }\n",
        "        return spread(quote)\n",
        "    }\n",
        "}\n",
        "fn operand(quote: Quote) -> bool {\n",
        "    when { return all_valid(quote) && spread(quote) > 0 }\n",
        "}\n",
        "fn conjunct(probe: bool, quote: Quote) -> i64 {\n",
        "    when modified(probe) && all_valid(quote) { return spread(quote) }\n",
        "}\n",
        "fn header(quote: Quote) -> bool {\n",
        "    when all_valid(quote) && spread(quote) > 0 { return true }\n",
        "}\n",
        "fn unguarded(quote: Quote) -> i64 {\n",
        "    when valid([]) {\n",
        "        if valid(quote) { return spread(quote) }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn saved(quote: Quote) -> i64 {\n",
        "    when {\n",
        "        let ready = all_valid(quote)\n",
        "        if ready { return spread(quote) }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn other(quote: Quote, second: Quote) -> i64 {\n",
        "    when all_valid(quote) { return spread(quote) + spread(second) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:28:41 phase/payload.unguarded TIME-1",
            // TIME-4: "A saved bool proves nothing."
            "m.hgl:35:34 phase/payload.unguarded TIME-1",
            "m.hgl:40:59 phase/payload.unguarded TIME-1",
        ]
    );
}

/// TIME-1, TIME-7: passing on a child requires its own admission or
/// all_valid of its parent. Copying the child still reads it whole.
#[test]
fn a_forwarded_child_needs_delta_admission() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "struct Outer { inner: Quote\n tag: i64 }\n",
        "fn first(rows: list<Quote, 2>) -> Quote {\n",
        "    when all_valid(rows) { return rows[0] }\n",
        "}\n",
        "fn first_valid(rows: list<Quote, 2>) -> Quote {\n",
        "    when valid(rows[0]) { return rows[0] }\n",
        "}\n",
        "fn first_admitted(rows: list<Quote, 2>) -> Quote {\n",
        "    when all_valid(rows[0]) { return rows[0] }\n",
        "}\n",
        "fn at(rows: list<Quote, 2>, slot: i64) -> Quote {\n",
        "    when { return rows[slot] }\n",
        "}\n",
        "fn inner(outer: Outer) -> Quote {\n",
        "    when all_valid(outer) { return outer.inner }\n",
        "}\n",
        "fn inner_admitted(outer: Outer) -> Quote {\n",
        "    when all_valid(outer.inner) { return outer.inner }\n",
        "}\n",
        "fn inner_field(outer: Outer) -> i64 {\n",
        "    when all_valid(outer.inner) { return outer.inner.bid + outer.tag }\n",
        "}\n",
        "fn grid(cells: list<list<i64, 2>, 2>) -> list<i64, 2> {\n",
        "    when all_valid(cells) { return cells[1] }\n",
        "}\n",
        "fn grid_admitted(cells: list<list<i64, 2>, 2>) -> list<i64, 2> {\n",
        "    when all_valid(cells[1]) { return cells[1] }\n",
        "}\n",
        "fn pair(parts: tuple<i64, tuple<i64, i64>>) -> tuple<i64, i64> {\n",
        "    when all_valid(parts) { return parts[1] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        // `outer.tag` is not admitted by `all_valid(outer.inner)`.
        ["m.hgl:25:60 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-7: only a direct publication passes on a delta.
#[test]
fn copying_a_composite_still_reads_it_whole() {
    let checked = module(
        "struct Quote { bid: i64 }
fn copy(q: Quote) -> Quote {
    when { var held = q
        return held }
}
fn first(rows: list<Quote, 2>) -> Quote {
    when all_valid(rows) { var held = rows[0]
        return held }
}
fn unguarded(q: Quote) -> Quote {
    when valid([]) { return q }
}
fn selected(quote: Quote) -> Quote {
    when valid(quote) { var held = quote }
}",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:23 phase/payload.unguarded TIME-1",
            "m.hgl:8:39 phase/payload.unguarded TIME-1",
            // TIME-4: forwarding still requires ordinary input admission.
            "m.hgl:12:29 phase/payload.unguarded TIME-4",
            // TIME-1: valid alone cannot admit a whole copy.
            "m.hgl:15:36 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// TIME-5: "`stop` reads a temporal input under manual admission, as a
/// `when` under `valid([])` does: no header stands over it, so each
/// payload read is dominated by a guard (TIME-4)", the guard of a whole
/// read being `all_valid` of what it reads.
#[test]
fn stop_reads_a_struct_whole_under_all_valid() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn last_seen(quote: Quote) -> i64 {\n",
        "    state last: Quote = Quote(bid: 0, ask: 0)\n",
        "    when all_valid(quote) { return quote.bid }\n",
        "    stop {\n",
        "        if valid(quote) { last = quote }\n",
        "        if all_valid(quote) { last = quote }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:34 phase/payload.unguarded TIME-1"]
    );
}

/// TIME-9: an optional child "is not asked", and TIME-1: "In the value
/// it reads, an optional child (TIME-9) that is not valid is null". The
/// language's `labelled` and `noted`: `all_valid(order)` admits the
/// order whole; `when { return label(order) }` rejects.
#[test]
fn a_struct_with_an_optional_field_is_read_whole_under_all_valid() {
    let checked = module(concat!(
        "struct Order { price: i64\n note: str? }\n",
        "const fn label(order: Order) -> str {\n",
        "    let note = order.note\n",
        "    if note == null { return \"plain\" }\n",
        "    return note\n",
        "}\n",
        "fn labelled(order: Order) -> str {\n",
        "    when all_valid(order) { return label(order) }\n",
        "}\n",
        "fn unlabelled(order: Order) -> str {\n",
        "    when { return label(order) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:25 phase/payload.unguarded TIME-1"]
    );
}

/// TYPE-9, TYPE-14, GEN-7: an unresolved atomic that can become a scalar
/// does not remove the enclosing list's nullable type. A list of concrete
/// atomic structs and an atomic known by membership to hold a struct use
/// the suffix for omission (GEN-7d).
#[test]
fn an_atomic_element_only_marks_omission_when_it_stays_atomic() {
    let checked = common::module(concat!(
        "struct Quote { bid: i64 }\n",
        "fn leave<T>(xs: list<atomic<T>>?) -> bool requires T in {i64, f64} {\n",
        "    when valid(xs) {\n",
        "        var held = xs\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "fn ints(xs: list<i64>) -> bool => leave<i64>(xs)\n",
        "fn reals(xs: list<f64>) -> bool => leave<f64>(xs)\n",
        "fn leave_atoms(xs: list<atomic<Quote>>?) -> bool {\n",
        "    when valid(xs) {\n",
        "        var held = xs\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "struct Trade { size: i64 }\n",
        "fn leave_struct<T>(x: atomic<T>?) -> bool requires T in {Quote, Trade} {\n",
        "    when valid(x) {\n",
        "        var held = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:16 type/type.mismatch TYPE-14",
            "m.hgl:23:16 type/type.mismatch TYPE-14",
        ],
        "{}",
        checked.report
    );
    for name in ["ints", "reals"] {
        let mut widened = None;
        walk_statements(&body(&checked, name).statements, &mut |value| {
            if let ExprKind::Call { arguments, .. } = &value.kind {
                widened = Some(arguments[0].value.widened);
            }
        });
        assert_eq!(widened, Some(true), "{name}");
    }
}

/// TYPE-9, TYPE-14, GEN-3a, GEN-3b, GEN-3e, GEN-7d: a hook's inferred
/// local takes null only if every admitted held value permits it.
#[test]
fn a_hook_assignment_of_null_requires_a_nullable_value_in_every_instance() {
    let checked = common::module(concat!(
        "abstract struct Shape {}\n",
        "struct Quote: Shape { bid: i64 }\n",
        "fn category<T>(x: atomic<T>?) -> bool requires T in struct {\n",
        "    when valid(x) {\n",
        "        var held = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "fn bounded<T>(x: atomic<T>?) -> bool requires T is Shape {\n",
        "    when valid(x) {\n",
        "        var held = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "fn mixed<T>(x: atomic<T>?) -> bool requires T in {Quote, i64} {\n",
        "    when valid(x) {\n",
        "        var held = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "fn excluded<T>(x: atomic<T>?) -> bool requires T in {Quote, i64} && T != Quote {\n",
        "    when valid(x) {\n",
        "        var held = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
        "fn annotated<T>(x: atomic<T>?) -> bool requires T in {Quote, i64} {\n",
        "    when valid(x) {\n",
        "        var held: T? = x\n",
        "        held = null\n",
        "        return true\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:16 type/type.mismatch TYPE-14",
            "m.hgl:14:16 type/type.mismatch TYPE-14",
            "m.hgl:21:16 type/type.mismatch TYPE-14",
        ],
        "{}",
        checked.report
    );
}

/// TIME-1b, TIME-9b.5 (#5937): a child whose type is the nullable of a
/// struct, a tuple or a fixed list is read whole under its own `all_valid`,
/// and not under its parent's, wherever it stands and whatever reads it.
/// TIME-9b.6: an optional child of a plain type is read under its parent's.
/// TIME-1b.6, TIME-7: so is a child that `return` passes on. ERR-12: and so
/// is one compared with a written null, which reads no part of it.
#[test]
fn a_nullable_composite_child_is_read_whole_under_its_own_all_valid() {
    // The type of the input, the parent the guard names, and the child.
    let places = [
        ("list<P?, 2>", "x", "x[0]"),
        ("list<P?>", "x", "x[0]"),
        ("dict<str, P?>", "x", "x[\"a\"]"),
        ("tuple<P?, i64>", "x", "x[0]"),
        ("Desk", "x", "x.one"),
        ("Desk", "x.rows", "x.rows[0]"),
        ("list<Desk, 2>", "x[1]", "x[1].one"),
    ];
    // Asks whether the child `C` holds a null, and reads none of it whole.
    let null_test = "return C == null";
    // The other ways of reading `C` read it whole.
    let reads = [
        "var held: P? = C\nreturn held == null",
        "var held = C\nreturn held == null",
        "let held: P? = C\nreturn held == null",
        "let named = C\nvar held: P? = named\nreturn held == null",
        "let other: P? = null\nreturn C == other",
        "return absent(C)",
        null_test,
    ];
    for (payload, composite) in [
        ("Quote", true),
        ("tuple<f64, f64>", true),
        ("list<f64, 2>", true),
        ("f64", false),
    ] {
        let mut text = String::from(
            "struct Quote { bid: f64\n ask: f64 }\n\
             struct Desk { one: P?\n rows: list<P?, 2> }\n\
             const fn absent(value: P?) -> bool => value == null\n",
        );
        let mut rejected = Vec::new();
        let mut count = 0;
        for (input, parent, child) in places {
            for read in reads {
                // A scalar has no `all_valid` of its own (TIME-9d).
                for guard in [Some(parent), composite.then_some(child)]
                    .into_iter()
                    .flatten()
                {
                    text += &format!(
                        "fn read_{count}(x: {input}) -> bool {{\nwhen all_valid({guard}) {{\n"
                    );
                    count += 1;
                    if composite && guard == parent && read != null_test {
                        // ERR-14: `let named = C` reads nothing, and the use
                        // of `named` does. The `module` line is the first.
                        let before = read
                            .lines()
                            .position(|line| {
                                !line.contains("let named") && !line.contains("other:")
                            })
                            .expect("each form reads the child");
                        rejected.push(text.lines().count() + 2 + before);
                    }
                    text += &format!("{}\n}}\n}}\n", read.replace('C', child));
                }
            }
            text += &format!(
                "fn read_{count}(x: {input}) -> P? {{\nwhen all_valid({parent}) {{ return {child} }}\n}}\n"
            );
            count += 1;
        }
        let checked = common::module(&text.replace("P?", &format!("{payload}?")));
        let summary = checked.summary();
        assert_eq!(
            summary.len(),
            rejected.len(),
            "{payload}:\n{}",
            checked.report
        );
        for (finding, line) in summary.iter().zip(rejected) {
            assert!(
                finding.starts_with(&format!("m.hgl:{line}:"))
                    && finding.ends_with("phase/payload.unguarded TIME-1"),
                "{payload}, line {line}: {finding}\n{}",
                checked.report
            );
        }
    }
}
