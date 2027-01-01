//! TST-16: the C++ and refusals for trace bindings, including the
//! statements the value writer transforms before emitting them.

use super::{analysed, module};
use hgl_hgraph::{CALLABLE_LIMITS, RETURNING_PASSES, runtime, transpile_for};

fn source(test: &str) -> String {
    format!("module m\nfn pass(x: i64) -> i64 => x\n{test}\n")
}

fn written(test: &str) -> String {
    module(&source(test))
}

/// CTRL-12, TYPE-18, TST-4, TST-16: both the replay and the expected
/// cells, as well as the trace bindings, belong to the current field.
#[test]
fn field_passes_use_their_own_traces() {
    let cpp = written(
        "struct Pair {
    a: i64
    b: i64
}
test fields {
    let pair = Pair(a: 1, b: 2)
    for name, val in pair {
        let seen = eval pass([val])
        let copy = seen
        assert copy == [val]
    }
}",
    );
    let (_, fields) = cpp.split_once("void fields_hgl()").unwrap();
    let (first, second) = fields.split_once("name_hgl_l6_").unwrap();
    for (pass, value, seen, copy) in [(first, 3, 4, 5), (second, 7, 8, 9)] {
        assert_eq!(
            pass.matches(&format!("{{val_hgl_l{value}_}}")).count(),
            2,
            "{pass}"
        );
        assert!(
            pass.contains(&format!("const auto seen_hgl_l{seen}_ = ")),
            "{pass}"
        );
        assert!(
            pass.contains(&format!("copy_hgl_l{copy}_ = seen_hgl_l{seen}_;")),
            "{pass}"
        );
        assert!(pass.contains(&format!(" = copy_hgl_l{copy}_;")), "{pass}");
    }
}

/// CTRL-12, TYPE-18, TST-4, TST-5: a block-wrapped eval in a value
/// comparison must use the result type of the current field's pass.
#[test]
fn field_passes_use_their_own_delta_result_in_value_comparisons() {
    let cpp = module(
        "module m
fn echo<T>(value: T) -> T {
    when { return value }
}
struct Changes {
    numbers: delta<list<i64>>
    words: delta<list<str>>
}
test fields {
    let changes = Changes(
        numbers: delta<list<i64>>(updated: {0: 1}),
        words: delta<list<str>>(updated: {0: \"one\"}),
    )
    for name, val in changes {
        let same = { eval echo([val]) } == [val]
        assert same
    }
}",
    );
    let (_, fields) = cpp.split_once("void fields_hgl()").unwrap();
    for scalar in ["Int", "Str"] {
        let delta = format!("::hglrt::list_delta<::hglrt::list<::hgraph::{scalar}>>");
        let recording = format!("testing::evaluate<{delta}>(");
        let expectation = format!("testing::Dense<{delta}>{{");
        assert!(fields.contains(&recording), "{fields}");
        assert!(
            fields
                .lines()
                .any(|line| line.contains("const auto right_") && line.contains(&expectation)),
            "{fields}"
        );
    }
    assert_eq!(fields.matches("testing::same(").count(), 2, "{fields}");
}

/// UNIT-12, TST-3: only storage precedes the switch. Its case
/// evaluates the trace exactly once, after the argument is bound.
#[test]
fn hoisted_trace_runs_only_in_its_case() {
    let cpp = written(
        "test switched {
    switch true {
        default:
            let n = 1
            let seen = eval pass([n])
            let saved = seen
    }
    assert saved == seen
}",
    );
    let (before, case) = cpp.split_once("n_hgl = 1;").unwrap();
    assert!(
        before.contains("Recording<::hgraph::Int> seen_hgl{};"),
        "{before}"
    );
    assert!(
        before.contains("Recording<::hgraph::Int> saved_hgl{};"),
        "{before}"
    );
    assert!(case.contains("saved_hgl = seen_hgl;"), "{case}");
    assert_eq!(cpp.matches("::testing::evaluate<").count(), 1);
    assert!(
        case.contains("seen_hgl = ::hglrt::testing::evaluate<"),
        "{case}"
    );
    assert!(case.contains("::testing::expect_same("));
}

/// TST-14, TST-16: inspect raw diagnostics, including repeated reports
/// of the same unsupported type at different places.
#[track_caller]
fn refused_once(test: &str, initializer: &str) {
    let (sources, program, mut diagnostics) = analysed(&[("m.hgl", &source(test))]);
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        RETURNING_PASSES,
        &mut diagnostics,
    );
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let mut reports = hgl_diagnostics::Diagnostics::new();
    let output = transpile_for(&lowered, &runtime::provides, None, &mut reports);
    let blocked = output.tests[0]
        .blocked
        .as_ref()
        .expect("the test is blocked");
    let at = blocked.primary;
    let file = sources.file(at.file);
    assert_eq!(file.slice(at.span), initializer, "{reports:?}");
    // The target can also refuse the window in maker's declaration.
    let start = file.text().find("test ").unwrap();
    let in_test: Vec<_> = reports
        .as_slice()
        .iter()
        .filter(|d| d.primary.file == at.file && d.primary.span.start as usize >= start)
        .collect();
    assert_eq!(in_test, [blocked], "{reports:?}");
}

const CONDITIONAL: &str = "if true { eval pass([1]) } else { eval pass([2]) }";

/// UNIT-12, TST-14: neither the hoisted trace nor its alias adds a refusal.
#[test]
fn hoisted_traces_are_refused_once_at_the_origin() {
    refused_once(
        "fn maker(x: i64) -> rolling_window<list<i64>?, 3> { when { return [x] } }
test switched {
    switch true {
        default:
            let seen = eval maker([1])
            let saved = seen
    }
    assert saved == seen
}",
        "eval maker([1])",
    );
}

/// CTRL-10, TST-4, TST-16: both arms record the same type. A switch
/// hoists storage for the choice and its alias (UNIT-12).
#[test]
fn conditional_traces_can_be_bound_and_hoisted() {
    let plain = written(&format!(
        "test plain {{
    let seen = {CONDITIONAL}
    assert seen == [1]
}}"
    ));
    let switched = written(&format!(
        "test switched {{
    switch true {{
        default:
            let seen = {CONDITIONAL}
            let saved = seen
    }}
    assert saved == seen
}}"
    ));
    for cpp in [&plain, &switched] {
        assert_eq!(cpp.matches("::testing::evaluate<").count(), 2, "{cpp}");
        assert!(cpp.contains("::testing::expect_same("), "{cpp}");
    }
    assert!(plain.contains("const auto seen_hgl = "), "{plain}");
    assert!(
        switched.contains("Recording<::hgraph::Int> seen_hgl{};"),
        "{switched}"
    );
    assert!(switched.contains("saved_hgl = seen_hgl;"), "{switched}");
}

/// CTRL-10, TST-16, ERR-12: a missing arm leaves a nullable recording.
/// Its checked read must happen before the call extracts publications.
#[test]
fn an_optional_recording_is_read_before_listing_publications() {
    let cpp = written(
        "const fn accept(x: any) -> bool => true
test optional_binding {
    let seen = eval pass([1])
    let saved = if true { seen }
    assert accept(saved)
}",
    );
    assert!(
        cpp.contains("::std::optional<::hglrt::testing::Recording<"),
        "{cpp}"
    );
    assert!(
        cpp.contains("::testing::publications(::hglrt::require_non_null(saved_hgl,"),
        "{cpp}"
    );
}

/// CTRL-10, TST-16, TYPE-9, TYPE-16: the optional and the run use
/// identical recording arguments even when the cell loses a wrapper.
#[test]
fn optional_recordings_keep_atomic_and_delta_results() {
    let cpp = written(
        "fn batch(v: i64) -> atomic<list<i64>> { when { return [v, 9] } }
fn changed(xs: list<i64>) -> delta<list<i64>> {
    when modified(xs) { return delta_value(xs) }
}
const fn accept(x: any) -> bool => true
test collections {
    let seen = eval batch([1])
    let saved = if true { seen }
    let alias = saved
    assert accept(alias)
    let changes = if true { eval changed([[1]]) }
    assert accept(changes)
}",
    );
    for wrapper in ["atomic_trace", "list_delta"] {
        let result = format!("::hglrt::{wrapper}<::hglrt::list<::hgraph::Int>>");
        let optional = format!("::std::optional<::hglrt::testing::Recording<{result}>>");
        assert!(
            cpp.contains(&format!("testing::evaluate<{result}>(")),
            "{cpp}"
        );
        assert!(cpp.contains(&optional), "{cpp}");
    }
    assert!(!cpp.contains("testing::Recording<::hglrt::list<"), "{cpp}");
}

/// CTRL-10, TYPE-11, TST-16: a window records the same arrival type
/// as a scalar even though their run results differ.
#[test]
fn optional_window_and_scalar_share_recording_storage() {
    let cpp = written(
        "fn keep(price: i64) -> rolling_window<i64, 3, 1> { when { return price } }
const fn accept(x: any) -> bool => true
test mixed {
    let a = if true { eval keep([1]) }
    let b = if true { eval pass([2]) }
    let picked = if true { a } else { b }
    assert accept(picked)
}",
    );
    let storage = "::std::optional<::hglrt::testing::Recording<::hgraph::Int>>";
    assert!(cpp.contains(&format!("{storage} picked_hgl = ")), "{cpp}");
}

/// CTRL-10, TYPE-16, TST-14, TST-16: a list and a list delta both
/// publish list deltas, but their recordings store different whole values.
#[test]
fn incompatible_optional_recordings_are_refused_at_the_choice() {
    refused_once(
        "fn same(xs: list<i64>) -> list<i64> => xs
fn changed(xs: list<i64>) -> delta<list<i64>> {
    when modified(xs) { return delta_value(xs) }
}
test incompatible {
    let a = if true { eval same([[1]]) }
    let b = if true { eval changed([[1]]) }
    let picked = if true { a } else { b }
}",
        "if true { a } else { b }",
    );
}

/// CTRL-10, TST-4, TST-16: a block with just a tail preserves the
/// trace binding and the harness's first-mismatch report.
#[test]
fn empty_blocks_preserve_trace_bindings_and_comparisons() {
    let cpp = written(
        "test wrapped {
    let seen = { eval pass([1]) }
    let saved = { seen }
    assert { saved } == eval pass([1])
}",
    );
    assert!(cpp.contains("const auto saved_hgl = seen_hgl;"));
    assert!(cpp.contains("::testing::expect_same("));
}

/// TST-4, CTRL-10: a failing conditional trace assertion uses the
/// harness's first-mismatch reporting path.
#[test]
fn conditional_trace_assertions_report_the_trace_difference() {
    let cpp = written(
        "test chosen {
    let first = true
    let seen = eval pass([1])
    let other = eval pass([2])
    assert (if first { seen } else { other }) == [2]
}",
    );
    assert!(cpp.contains("::testing::expect_same("), "{cpp}");
    assert!(!cpp.contains("::testing::check("), "{cpp}");
}

/// CTRL-12, TST-4, TST-10, TST-11: both copies of the assertion have the
/// same place, but each checks its own local inside the expected failure.
#[test]
fn field_passes_check_their_own_values_inside_raises() {
    let cpp = written(
        r#"struct Pair {
    a: bool
    b: bool
}
test fields {
    let pair = Pair(a: true, b: true)
    for name, val in pair {
        assert raises("numeric.division_by_zero") {
            assert val
            let zero = 0
            1 // zero
        }
    }
    assert true
}"#,
    );
    let (_, fields) = cpp.split_once("void fields_hgl()").unwrap();
    let blocks: Vec<_> = fields.split("::testing::raises(").skip(1).collect();
    assert_eq!(blocks.len(), 2, "{fields}");
    for (block, local) in blocks.iter().zip([3, 6]) {
        let (inside, _) = block.split_once("});").unwrap();
        assert!(inside.contains("numeric.division_by_zero"), "{inside}");
        assert!(
            inside.contains(&format!("::testing::check(val_hgl_l{local}_);")),
            "{inside}"
        );
    }
    assert_eq!(fields.matches("::testing::check(").count(), 3, "{fields}");
}

/// TST-3, EXPR-3, FN-13, FN-15: the test plan's copy analysis covers
/// ordinary bindings too. Only the binding before the mutation needs a copy.
#[test]
fn a_test_keeps_a_snapshot_across_a_mutation() {
    let cpp = written(
        "test snapshot {
    var items = [1]
    let saved = items
    append(items, 2)
    let view = items
    assert eval pass([saved[0]]) == [view[0]]
}",
    );
    assert!(cpp.contains("> saved_hgl = items_hgl;"), "{cpp}");
    assert!(cpp.contains(">& view_hgl = items_hgl;"), "{cpp}");
}

/// TYPE-14, TST-5: widen the recorded publications at the replay boundary.
#[test]
fn a_recorded_trace_replays_at_a_nullable_input() {
    let cpp = written(
        "fn nullable(x: i64?) -> i64? { when { return x } }
test widened {
    let seen = eval pass([1, _, 2])
    assert eval nullable(seen) == [1, _, 2]
}",
    );
    assert!(cpp.contains("::testing::replay_items_as<"), "{cpp}");
    assert!(cpp.contains(">(seen_hgl, start_)"), "{cpp}");
}

/// TST-4, EXPR-13: the options are evaluated between the traces, in the order
/// written, and one left out is zero. A comparison used as a value has them too.
#[test]
fn a_tolerance_is_evaluated_between_the_traces() {
    let cpp = module(
        "module m
fn pass(x: f64) -> f64 => x
test close {
    let seen = eval pass([1.0])
    assert seen =={rel: 0.5, abs: 0.25} [1.0]
    let near = seen !={abs: 0.25} seen
}
",
    );
    let places = [
        "const auto left_0",
        "const ::hgraph::Float rel_0",
        "const ::hgraph::Float abs_0",
        "const auto right_0",
        "::hglrt::testing::expect_same(left_0",
        "::hglrt::testing::tolerance(abs_0",
        ", rel_0",
        "return !::hglrt::testing::same(left_0",
        ", 0.0)); }()",
    ]
    .map(|part| {
        cpp.find(part)
            .unwrap_or_else(|| panic!("no `{part}`\n{cpp}"))
    });
    assert!(places.is_sorted(), "{cpp}");
}
