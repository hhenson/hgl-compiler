//! The hgraph target against core's `compare_` of two values typed as one
//! abstract struct, given what the program declares for the types it reaches
//! (OPS-14, #1436). The fixtures it reads run on the SDK too.

use super::{Emitted, emit_with};

/// What the target writes for the module `name`, whose source is `text`.
#[track_caller]
fn emitted(name: &str, text: &str) -> Emitted {
    let emitted = emit_with(&[(name, text)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, [] as [&str; 0]);
    emitted
}

/// Each table of declared candidates in the files written.
fn tables(emitted: &Emitted) -> Vec<&str> {
    let files = emitted.output.files.iter();
    files
        .flat_map(|file| {
            file.text
                .split("::hglrt::declared_order declared[] = {")
                .skip(1)
        })
        .map(|rest| {
            rest.split("}; return ::hglrt::compare__S_S<")
                .next()
                .unwrap()
        })
        .collect()
}

/// OPS-14: "`compare_` of each field's type", at any depth, is the one that
/// the program declares, a generic one's instance (GEN-2) and one for a struct
/// that only an instance makes among them. A type with no order counts by its
/// `==` (OPS-2).
#[test]
fn a_comparison_of_parents_is_given_the_declared_candidates() {
    let emitted = emitted(
        "audit.parent_candidates.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/full/types/audit.parent_candidates.hgl"
        ),
    );
    let tables = tables(&emitted);
    // `<=>` in `order`, and `<` in core's `lt_` of `Leg`.
    assert_eq!(tables.len(), 2, "{tables:#?}");
    for table in tables {
        let types = |by: &str| {
            let mut types: Vec<&str> = table
                .split(by)
                .skip(1)
                .map(|rest| rest.split(">([](").next().unwrap())
                .collect();
            types.sort_unstable();
            types
                .join("\n")
                .replace("::hgl::audit_hgl::parent_candidates_hgl::m_::", "")
        };
        assert_eq!(
            types("::hglrt::ordered_by<"),
            "Crate_hgl<::hgraph::Str>\nMoney_hgl\nSide_hgl"
        );
        assert_eq!(
            types("::hglrt::equal_by<"),
            "::hglrt::dict<::hgraph::Str, Grade_hgl>\n::std::optional<Grade_hgl>"
        );
    }
}

/// OPS-14, TST-1: a candidate that a test declares is given to the comparison
/// that the module's tests run, and not to the one that others call.
#[test]
fn a_test_candidate_orders_a_part_in_the_tests_alone() {
    let emitted = emitted(
        "audit.parent_test_candidates.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/full/types/audit.parent_test_candidates.hgl"
        ),
    );
    let tables = tables(&emitted);
    assert_eq!(tables.len(), 1, "{tables:#?}");
    assert!(tables[0].contains("Lot_hgl>([]("), "{tables:#?}");
    let core = emitted.module_cpp("core");
    assert!(core.contains("Leg_hgl>(lhs_hgl, rhs_hgl)"), "{core}");
}

/// OPS-14, TST-1: a generic candidate orders a field whose type a test
/// declares in the comparison that the tests run, though no test declares a
/// candidate, and a generic `==` one with no order (OPS-2). The candidates
/// answer other than the parts' own order and `==` do. The comparison that
/// others call names no type of the test.
#[test]
fn a_type_of_a_test_keeps_its_candidate_in_the_tests_alone() {
    let emitted = emitted(
        "audit.parent_test_types.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/full/types/audit.parent_test_types.hgl"
        ),
    );
    let tables = tables(&emitted);
    let (of_tests, shared): (Vec<&str>, Vec<&str>) =
        tables.iter().partition(|table| table.contains("Side"));
    // `<` in core's `lt_` of `Leg`, and `<=>` in `order`, each for both.
    assert_eq!((of_tests.len(), shared.len()), (2, 2), "{tables:#?}");
    for table in &tables {
        assert!(table.contains("Crate_hgl<::hgraph::Int>>([]("), "{table}");
    }
    for table in of_tests {
        assert_eq!(table.matches("::hglrt::ordered_by<").count(), 2, "{table}");
        assert_eq!(table.matches("::hglrt::equal_by<").count(), 1, "{table}");
        assert!(table.contains("::eq_1_1Box_1T_1_1Box_1T_"), "{table}");
    }
}

/// OPS-14, OPS-2: a field with no order counts by the generic `eq_` that the
/// program declares for it, in the instance that its type makes (GEN-2).
#[test]
fn a_part_with_no_order_counts_by_its_generic_equality() {
    let emitted = emitted(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
struct Box<T> { value: T }
impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool => true
abstract struct Leg {}
struct Trade : Leg { side: Box<Side> }
const fn order(a: Leg, b: Leg) -> CmpResult => a <=> b
"#,
    );
    let tables = tables(&emitted);
    assert_eq!(tables.len(), 1, "{tables:#?}");
    assert!(tables[0].contains("::hglrt::equal_by<"), "{tables:#?}");
    assert!(
        tables[0].contains("::eq_1_1Box_1T_1_1Box_1T_"),
        "{tables:#?}"
    );
}

/// The reports of the target for a comparison of two `Leg`s, the first of
/// whose fields is a `field`, with `declared` in the program.
fn rejected(declared: &str, field: &str) -> Vec<String> {
    let text = format!(
        "module m\nenum Side {{ buy, sell }}\nstruct Pair<A, B> {{\n    a: A\n    b: B\n}}\n\
         {declared}\nabstract struct Leg {{}}\nstruct Trade : Leg {{ held: {field} }}\n\
         const fn below(a: Leg, b: Leg) -> bool => a < b\n"
    );
    emit_with(&[("m.hgl", &text)], &hgl_hgraph::runtime::provides).reported
}

/// OPS-14, GEN-5: "tied most-specific candidates are ambiguous". A part that
/// two candidates take equally, at any depth, is reported once at the
/// comparison and does not count by its `==`.
#[test]
fn a_part_that_candidates_take_equally_is_ambiguous() {
    let compared = "impl const fn compare_<A>(lhs: Pair<A, i64>, rhs: Pair<A, i64>) -> CmpResult => CmpResult.less\n\
                    impl const fn compare_<B>(lhs: Pair<i64, B>, rhs: Pair<i64, B>) -> CmpResult => CmpResult.greater";
    let equal = "impl const fn eq_<A>(lhs: Pair<A, Side>, rhs: Pair<A, Side>) -> bool => true\n\
                 impl const fn eq_<B>(lhs: Pair<Side, B>, rhs: Pair<Side, B>) -> bool => false";
    for (declared, field, part, operator) in [
        (compared, "Pair<i64, i64>", "Pair<i64, i64>", "compare_"),
        (
            compared,
            "list<Pair<i64, i64>>",
            "Pair<i64, i64>",
            "compare_",
        ),
        (equal, "Pair<Side, Side>", "Pair<Side, Side>", "=="),
        (equal, "list<Pair<Side, Side>>", "Pair<Side, Side>", "=="),
    ] {
        let reported = rejected(declared, field);
        assert_eq!(reported.len(), 1, "{field}: {reported:#?}");
        let wanted = format!(
            "`compare_` of `Leg` compares a part of type `{part}` by `{operator}`, which 2 candidates take equally"
        );
        assert!(reported[0].contains(&wanted), "{field}: {reported:#?}");
    }
    // One candidate of the two takes the part.
    assert_eq!(rejected(compared, "Pair<Side, i64>"), [] as [&str; 0]);
}

/// Two generic `compare_` that take a `Pair<i64, i64>` equally.
const TIED: &str = "struct Pair<A, B> {
    a: A
    b: B
}
impl const fn compare_<A>(lhs: Pair<A, i64>, rhs: Pair<A, i64>) -> CmpResult => CmpResult.less
impl const fn compare_<B>(lhs: Pair<i64, B>, rhs: Pair<i64, B>) -> CmpResult => CmpResult.greater
";

/// OPS-14, GEN-5: a struct with a field that has no order counts by its `==`,
/// whichever field is first, so a tie of `compare_` for another is not its
/// fault. With no such field its order is what the tie leaves open.
#[test]
fn the_order_of_fields_does_not_decide_what_compares_a_part() {
    let read = |fields: &str| {
        let text = format!(
            "module m\n{TIED}enum Side {{ buy, sell }}\nstruct Lot {{\n{fields}\n}}\n\
             impl const fn eq_(lhs: Lot, rhs: Lot) -> bool => true\n\
             abstract struct Leg {{}}\nstruct Trade : Leg {{ lot: Lot }}\n\
             const fn order(a: Leg, b: Leg) -> CmpResult => a <=> b\n"
        );
        emit_with(&[("m.hgl", &text)], &hgl_hgraph::runtime::provides)
    };
    for fields in [
        "side: Side\npair: Pair<i64, i64>",
        "pair: Pair<i64, i64>\nside: Side",
    ] {
        let emitted = read(fields);
        assert_eq!(emitted.reported, [] as [&str; 0], "{fields}");
        let tables = tables(&emitted);
        assert_eq!(tables.len(), 1, "{fields}: {tables:#?}");
        assert!(tables[0].contains("equal_by<"), "{fields}: {tables:#?}");
        assert!(!tables[0].contains("ordered_by<"), "{fields}: {tables:#?}");
    }
    for fields in [
        "count: i64\npair: Pair<i64, i64>",
        "pair: Pair<i64, i64>\ncount: i64",
    ] {
        let reported = read(fields).reported;
        assert_eq!(reported.len(), 1, "{fields}: {reported:#?}");
        assert!(
            reported[0].contains("a part of type `Pair<i64, i64>` by `compare_`"),
            "{fields}: {reported:#?}"
        );
    }
}

/// Two applications, `p` and `q`, that each compare two values of the `Leg` of
/// one module, and declare the types that `private` gives for each.
fn applications(private: impl Fn(&str) -> &'static str) -> Emitted {
    applications_comparing(&["p", "q"], private)
}

/// [`applications`] of which only `comparing` compare two values.
fn applications_comparing(comparing: &[&str], private: impl Fn(&str) -> &'static str) -> Emitted {
    let library = format!(
        "module lib\nexport {}export struct Crate<T> {{ value: T }}\n\
         impl const fn compare_<T>(lhs: Crate<T>, rhs: Crate<T>) -> CmpResult => CmpResult.less\n\
         export abstract struct Leg {{}}\n\
         export const fn order(a: Leg, b: Leg) -> CmpResult => a <=> b\n",
        TIED
    );
    let application = |name: &str| {
        let compared = if comparing.contains(&name) {
            "order(made(), made())"
        } else {
            "CmpResult.less"
        };
        format!(
            "application {name}\nuse lib::{{Crate, Leg, Pair, order}}\n{}\n\
             const fn same() -> CmpResult => {compared}\n\
             fn run_it() -> CmpResult => same()\neval run_it()\n",
            private(name)
        )
    };
    emit_with(
        &[
            ("lib.hgl", &library),
            ("p.hgl", &application("p")),
            ("q.hgl", &application("q")),
        ],
        &hgl_hgraph::runtime::provides,
    )
}

/// UNIT-14, OPS-14: an application's declarations are private, so what it
/// compares names no type of another, though neither declares a candidate.
#[test]
fn a_comparison_names_no_type_of_another_application() {
    let emitted = applications(|name| match name {
        "p" => {
            "enum Red { a, b }\nstruct Own : Leg { held: Crate<Red> }\n\
             const fn made() -> Leg => Own(held: Crate<Red>(value: Red.a))"
        }
        _ => {
            "enum Blue { a, b }\nstruct Own : Leg { held: Crate<Blue> }\n\
             const fn made() -> Leg => Own(held: Crate<Blue>(value: Blue.a))"
        }
    });
    assert_eq!(emitted.reported, [] as [&str; 0]);
    let tables = tables(&emitted);
    for (own, other) in [("Red", "Blue"), ("Blue", "Red")] {
        assert!(
            tables
                .iter()
                .any(|table| table.contains(own) && !table.contains(other)),
            "{own}: {tables:#?}"
        );
    }
    assert!(
        !tables
            .iter()
            .any(|table| table.contains("Red") && table.contains("Blue")),
        "{tables:#?}"
    );
}

/// UNIT-14, GEN-5: a tie for a field of one application's struct rejects no
/// comparison of the other application, whichever of them is first.
#[test]
fn a_tie_in_one_application_does_not_reject_another() {
    for tied in ["p", "q"] {
        let reported = applications(|name| {
            if name == tied {
                "struct Own : Leg { held: Pair<i64, i64> }\n\
                 const fn made() -> Leg => Own(held: Pair<i64, i64>(a: 1, b: 2))"
            } else {
                "struct Own : Leg { held: i64 }\nconst fn made() -> Leg => Own(held: 1)"
            }
        })
        .reported;
        // Each call that reaches the comparison is told (GEN-7), and the
        // module that both share is not.
        assert!(!reported.is_empty(), "{tied}");
        for report in &reported {
            assert!(report.contains("`Pair<i64, i64>`"), "{tied}: {reported:#?}");
            assert!(
                report.starts_with(&format!("{tied}.hgl:")),
                "{tied}: {reported:#?}"
            );
        }
    }
}

/// UNIT-14: an application that compares nothing rejects no comparison of a
/// module by a struct of its own, whichever application is first.
#[test]
fn a_private_struct_does_not_reject_a_shared_definition() {
    for (tied, comparing) in [("p", "q"), ("q", "p")] {
        let emitted = applications_comparing(&[comparing], |name| {
            if name == tied {
                "struct Own : Leg { held: Pair<i64, i64> }\n\
                 const fn made() -> Leg => Own(held: Pair<i64, i64>(a: 1, b: 2))"
            } else {
                "struct Own : Leg { held: i64 }\nconst fn made() -> Leg => Own(held: 1)"
            }
        });
        assert_eq!(emitted.reported, [] as [&str; 0], "{tied}");
    }
}

/// GEN-5, GEN-7: each comparison that a tie leaves open is reported, at each
/// call outside every instance that makes the instance it is written in.
#[test]
fn each_comparison_of_a_tied_part_is_reported() {
    let text = format!(
        "module m\n{TIED}abstract struct Leg {{}}\n\
         struct Trade : Leg {{ held: Pair<i64, i64> }}\n\
         const fn first<T>(a: Leg, b: Leg, by: T) -> CmpResult => a <=> b\n\
         const fn second<T>(a: Leg, b: Leg, by: T) -> CmpResult => a <=> b\n\
         const fn one(a: Leg, b: Leg) -> CmpResult => first(a, b, 1)\n\
         const fn two(a: Leg, b: Leg) -> CmpResult => second(a, b, 1)\n\
         const fn own(a: Leg, b: Leg) -> CmpResult => a <=> b\n"
    );
    let reported = emit_with(&[("m.hgl", &text)], &hgl_hgraph::runtime::provides).reported;
    let mut lines: Vec<&str> = reported
        .iter()
        .map(|report| report.split(':').nth(1).unwrap())
        .collect();
    lines.sort_unstable();
    assert_eq!(lines, ["12", "13", "14"], "{reported:#?}");
}

/// GEN-7, OPS-14: what a field's candidate rejects is reported at each
/// comparison that calls it, though they share what orders their parts.
#[test]
fn each_comparison_is_told_what_a_field_candidate_rejects() {
    let text = format!(
        "module m\n{TIED}abstract struct Arm {{}}\n\
         struct Bent : Arm {{ held: Pair<i64, i64> }}\n\
         struct Crate<T> {{\n    value: T\n    arm: Arm\n}}\n\
         impl const fn compare_<T>(lhs: Crate<T>, rhs: Crate<T>) -> CmpResult => lhs.arm <=> rhs.arm\n\
         abstract struct Leg {{}}\nstruct Trade : Leg {{ held: Crate<i64> }}\n\
         const fn first<T>(a: Leg, b: Leg, by: T) -> CmpResult => a <=> b\n\
         const fn second<T>(a: Leg, b: Leg, by: T) -> CmpResult => a <=> b\n\
         const fn one(a: Leg, b: Leg) -> CmpResult => first(a, b, 1)\n\
         const fn two(a: Leg, b: Leg) -> CmpResult => second(a, b, 1)\n\
         const fn own(a: Leg, b: Leg) -> CmpResult => a <=> b\n"
    );
    let reported = emit_with(&[("m.hgl", &text)], &hgl_hgraph::runtime::provides).reported;
    let mut lines: Vec<usize> = reported
        .iter()
        .map(|report| report.split(':').nth(1).unwrap().parse().unwrap())
        .collect();
    lines.sort_unstable();
    let written = |name: &str| {
        let starts = |line: &str| line.starts_with(&format!("const fn {name}("));
        text.lines().position(starts).unwrap() + 1
    };
    assert_eq!(
        lines,
        [written("one"), written("two"), written("own")],
        "{reported:#?}"
    );
}

/// OPS-2, OPS-12, OPS-14: the tuple comparison alone must request the
/// parent's default equality and the order of its held fields (#4630).
#[test]
fn a_tuple_requests_the_parent_order_without_a_direct_comparison() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/types/audit.parent_equality.hgl");
    let paired = source.split_once("const fn same(").unwrap().0;
    for (text, has_list) in [(paired, false), (source, true)] {
        let output = emitted("audit.parent_equality.hgl", text);
        let orders = tables(&output);
        assert!(
            orders.iter().any(|table| table.contains("Money_hgl>([](")),
            "{orders:#?}"
        );
        // OPS-12, OPS-14: core's tuple compare_ reads each position (EXPR-7).
        output.writes(&[
            "::hglrt::tuple_position<0>(lhs_hgl)",
            "::hglrt::tuple_position<0>(rhs_hgl)",
        ]);
        if has_list {
            // GEN-2: the list also needs the field's generic equality.
            assert!(
                orders
                    .iter()
                    .any(|table| table.contains("::eq_1_1Label_1T_1_1Label_1T_")),
                "{orders:#?}"
            );
        }
    }
}

/// OPS-2, OPS-14, TYPE-6: requesting core's equality for the payload of
/// Chain? does not by itself require a helper for the recursive Link.
#[test]
fn a_cycle_of_core_equalities_needs_no_declared_order() {
    let output = emitted(
        "m.hgl",
        r#"module m
abstract struct Chain { next: Chain? = null }
struct Ended : Chain {}
struct Link {
    tail: Link? = null
    chain: Chain
}
const fn same(a: Link, b: Link) -> bool => a == b
test recursive_links {
    let link = Link(chain: Ended())
    assert same(link, link)
}
"#,
    );
    assert_eq!(output.blocked("recursive_links"), None);
    assert!(tables(&output).is_empty());
    assert!(!output.module_cpp("m").contains("const auto equal_0 ="));
}

/// OPS-2, OPS-14: a nullable field can be the only path to another
/// parent whose held value does need a declared comparison.
#[test]
fn a_nullable_parent_field_propagates_its_held_candidate() {
    let output = emitted(
        "m.hgl",
        r#"module m
struct Money { amount: i64 }
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => lhs.amount <=> rhs.amount
abstract struct Leg { cost: Money }
struct Fee : Leg {}
abstract struct Entry { leg: Leg? }
struct Line : Entry {}
const fn paired(a: Entry, b: Entry) -> bool => (a, 1) == (b, 1)
"#,
    );
    let orders = tables(&output);
    assert!(
        orders.iter().any(|table| table.contains("Money_hgl>([](")),
        "{orders:#?}"
    );
    assert!(
        orders
            .iter()
            .any(|table| table.contains("::hglrt::equal_by<") && table.contains("Leg_hgl")),
        "{orders:#?}"
    );
}

/// OPS-14, COLL-1 to COLL-5: only core's `compare_` receives `declared_order`,
/// not other 1-type-argument native candidates such as `len`, `has`, or `remove`.
#[test]
fn non_comparison_native_candidates_skip_parent_order() {
    let output = emitted(
        "m.hgl",
        r#"module m
struct Grade { rank: i64 }
impl const fn compare_(a: Grade, b: Grade) -> CmpResult => a.rank <=> b.rank
abstract struct Shape { id: i64 }
struct Leaf : Shape { g: Grade }
const fn count_if_same(a: Shape, b: Shape, xs: list<Shape>, s: set<Shape>) -> i64 {
    var copy = s
    if has(copy, a) {
        remove(copy, a)
    }
    return if a == b { len(xs) + len(copy) } else { 0 }
}
"#,
    );
    let orders = tables(&output);
    assert!(
        orders.iter().any(|table| table.contains("Grade_hgl")),
        "{orders:#?}"
    );
    let unit = output.module_cpp("m");
    for native in [
        "::hglrt::len_list_T_<",
        "::hglrt::len_set_T_<",
        "::hglrt::has_set_T__T<",
        "::hglrt::remove_set_T__T<",
    ] {
        assert!(unit.contains(native), "`{native}` in {unit}");
        assert!(
            !unit
                .lines()
                .any(|line| line.contains(native) && line.contains(", declared)")),
            "`{native}` wrapped in parent_order in {unit}"
        );
    }
}
