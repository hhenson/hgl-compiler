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
