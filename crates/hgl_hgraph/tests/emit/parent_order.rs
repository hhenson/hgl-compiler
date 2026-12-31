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

/// TST-1: a production comparison names no type that a test declares, which
/// an application has not, though a generic candidate takes it.
#[test]
fn a_shared_comparison_names_no_type_of_a_test() {
    let emitted = emitted(
        "m.hgl",
        r#"module m
struct Crate<T> { value: T }
impl const fn compare_<T>(lhs: Crate<T>, rhs: Crate<T>) -> CmpResult => CmpResult.equivalent
abstract struct Leg {}
struct Fee : Leg { count: Crate<i64> }
const fn below(a: Leg, b: Leg) -> bool => a < b
test named {
    enum Side { buy, sell }
    struct Trade : Leg { side: Crate<Side> }
    let trade = Trade(side: Crate<Side>(value: Side.buy))
    assert !below(trade, trade)
}
"#,
    );
    let tables = tables(&emitted);
    assert_eq!(tables.len(), 1, "{tables:#?}");
    assert!(
        tables[0].contains("Crate_hgl<::hgraph::Int>"),
        "{tables:#?}"
    );
    assert!(!tables[0].contains("Side"), "{tables:#?}");
}
