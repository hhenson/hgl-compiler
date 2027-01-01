//! The analyser against EXPR-34: `x is S` in an expression, a test of a value
//! or of a type (hgl-compiler#2779).

use crate::common;

use common::as_annotated;
use hgl_analyser::analyse_with;
use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::SourceMap;

/// EXPR-34, conditions 1, 3 and 4: a test of a value, the struct that it
/// proves on each path, and where the paths meet.
#[test]
fn a_test_of_a_value_proves_its_struct() {
    as_annotated(
        "is_values.proved.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/struct_connections/is_values.proved.hgl"
        ),
    );
    as_annotated(
        "is_values.functions.hgl",
        include_str!("fixtures/is_values.functions.hgl"),
    );
}

/// EXPR-34, conditions 3 to 5: a test that can never hold is refused, and
/// one of a field, a `var` or an unrelated struct proves none.
#[test]
fn a_test_that_never_holds_or_proves_nothing_is_refused() {
    as_annotated(
        "is_values.rejected.hgl",
        include_str!("fixtures/is_values.rejected.hgl"),
    );
}

/// EXPR-34, TIME-9a: a node reads an atomic value, while a plain
/// abstract endpoint has no whole value to test or bind.
#[test]
fn a_connection_is_tested_and_not_proved() {
    as_annotated(
        "is_values.connections.hgl",
        include_str!("fixtures/is_values.connections.hgl"),
    );
}

/// EXPR-34, condition 6, CTRL-16: an `if` on a test of a type composes the
/// branch it selects, "and that branch alone is checked, for the type the
/// instance has".
#[test]
fn a_test_of_a_type_selects_one_branch() {
    as_annotated(
        "is_tests.types.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/types/is_tests.types.hgl"),
    );
}

/// CTRL-16: so it does in a graph, a node, an expression, a pass over the
/// fields of a struct, and with a pack's member.
#[test]
fn a_test_of_a_type_selects_in_any_body() {
    as_annotated(
        "is_tests.bodies.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/types/is_tests.bodies.hgl"),
    );
}

/// GEN-7j, condition 2: what the selected branch does is "judged here alone",
/// at the call that makes the instance. What follows the `if`, and an `if` on
/// a condition that is no constant, are judged where they are declared.
#[test]
fn the_selected_branch_is_judged_in_the_instance() {
    as_annotated(
        "is_tests.rejected.hgl",
        include_str!("fixtures/is_tests.rejected.hgl"),
    );
}

/// CTRL-16, EXPR-34: what each side of a test may be, which conditions select,
/// what the operand that is not evaluated says (EXPR-6), and the sizes and the
/// `requires` of the types in a branch that is read, and in one that is not.
#[test]
fn a_condition_selects_where_it_is_a_constant_expression() {
    as_annotated(
        "is_tests.conditions.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/types/is_tests.conditions.hgl"),
    );
}

/// GEN-7j, condition 2: the types written in a branch are judged where an
/// instance selects it and not where it does not: a field's `requires` at any
/// depth (GEN-3), a `signal` (TYPE-12), a spread pack (GEN-10), a key (TYPE-1,
/// TYPE-14) and a delta (TYPE-16) (#3057).
#[test]
fn the_types_of_a_branch_are_judged_where_it_is_selected() {
    as_annotated(
        "is_tests.branches.hgl",
        include_str!("fixtures/is_tests.branches.hgl"),
    );
}

/// GEN-7j, condition 2: so they are however the instance is reached: by an
/// operation that a `requires` states (GEN-16), a default (UNIT-8, TYPE-5) or an
/// `instantiate` request (GEN-8) (#3057).
#[test]
fn the_types_of_a_branch_are_judged_however_the_instance_is_reached() {
    as_annotated(
        "is_tests.reached.hgl",
        include_str!("fixtures/is_tests.reached.hgl"),
    );
}

/// The reports of `text`, a whole module, with their related places.
fn analysed(text: &str) -> Diagnostics {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut files = common::with_core(&mut sources, text, &mut diagnostics);
    for file in &mut files[1..] {
        file.compiler_supplied = true;
    }
    analyse_with(&files, &common::KEPT, &mut diagnostics);
    diagnostics
}

/// GEN-7p, UNIT-8: a `requires` that fails behind a default argument is told
/// at the call that omits it, and names each instance from there in. Two calls
/// that reach one instance each have their own path to it.
#[test]
fn a_requires_behind_a_default_names_the_calls_that_led_to_it() {
    let program = |given: &str| {
        format!(
            r#"module m
abstract struct Shape {{ name: str }}
struct Round : Shape {{ radius: f64 }}
struct Square : Shape {{ side: f64 }}
struct Held<V> requires V is Round {{ v: V }}
struct Outer<U> {{ inner: Held<U>? }}
const ROUND: Round = Round(name: "r", radius: 1.0)
const SQUARE: Square = Square(name: "s", side: 1.0)
const fn held<T>() -> i64 {{
    if T is Shape {{ let w: Outer<T>? = null }}
    return 0
}}
const fn default_held<T>(x: T, n: i64 = held<T>()) -> i64 => n
const fn other_held<T>(x: T, n: i64 = held<T>()) -> i64 => n
const FIRST: i64 = default_held({given})
const SECOND: i64 = other_held({given})
"#
        )
    };
    let accepted = analysed(&program("ROUND"));
    assert!(accepted.is_empty(), "{accepted:?}");

    let text = program("SQUARE");
    let rejected = analysed(&text);
    let written = |at: Location| &text[at.span.start as usize..at.span.end as usize];
    let mut calls = Vec::new();
    for report in rejected.as_slice() {
        assert_eq!(report.code.as_str(), "requires.unmet", "{rejected:?}");
        let told = |message: &str| {
            let mut related = report.related.iter();
            related.any(|label| label.message.starts_with(message))
        };
        assert!(told("the condition that does not hold"), "{rejected:?}");
        assert!(told("`Held` is called here"), "{rejected:?}");
        let instances: Vec<_> = report
            .related
            .iter()
            .filter_map(|label| {
                let made = label
                    .message
                    .strip_prefix("this call makes the instance ")?;
                Some((written(label.location), made))
            })
            .take(2)
            .collect();
        calls.push((written(report.primary), instances));
    }
    calls.sort();
    let inner = ("held<T>()", "`held<Square>`");
    assert_eq!(
        calls,
        ["default_held", "other_held"].map(|name| {
            let outer = text.find(&format!("{name}(SQUARE)")).unwrap();
            let outer = &text[outer..outer + name.len() + "(SQUARE)".len()];
            let made = match name {
                "default_held" => "`default_held<Square>`",
                _ => "`other_held<Square>`",
            };
            (outer, vec![(outer, made), inner])
        }),
        "{rejected:?}"
    );
}

/// GEN-7p, ERR-9: each application that fails under one outside call is told
/// with its own path. One that two paths reach is told once with both, and
/// what a rejected struct's own fields apply is not told.
#[test]
fn each_application_under_one_call_is_told_with_its_path() {
    let program = |applied: &str| {
        format!(
            r#"module m
abstract struct Shape {{ name: str }}
struct Round : Shape {{ radius: f64 }}
struct Square : Shape {{ side: f64 }}
struct Held<V> requires V is Round {{ v: V }}
struct Tall<V> requires V is Round {{ v: V }}
struct Left<U> {{ inner: Held<U>? }}
struct Right<U> {{ inner: Held<U>? }}
struct Both<U> {{ left: Left<U>?
 right: Right<U>? }}
struct Twin<U> {{ first: Held<U>?
 second: Held<U>? }}
struct Mixed<U> {{ held: Held<U>?
 tall: Tall<U>? }}
struct Strict<U> requires U is Round {{ inner: Held<U>? }}
struct Wrapped<U> {{ strict: Strict<U>? }}
const SQUARE: Square = Square(name: "s", side: 1.0)
const fn held<T>() -> i64 {{
    if T is Shape {{ let w: {applied}<T>? = null }}
    return 0
}}
const fn first<T>() -> i64 => held<T>()
const fn second<T>() -> i64 => held<T>()
const fn once<T>(x: T, n: i64 = held<T>()) -> i64 => n
const fn twice<T>(x: T, a: i64 = first<T>(), b: i64 = second<T>()) -> i64 => a + b
"#
        )
    };
    // What each report applies, and the struct whose field applies it.
    for (applied, wanted) in [
        ("Both", vec![("Held", "Left"), ("Held", "Right")]),
        ("Twin", vec![("Held", "Twin"), ("Held", "Twin")]),
        ("Mixed", vec![("Held", "Mixed"), ("Tall", "Mixed")]),
        ("Wrapped", vec![("Strict", "Wrapped")]),
    ] {
        let text = program(applied) + "const FAILS: i64 = once(SQUARE)\n";
        let rejected = analysed(&text);
        let mut found = Vec::new();
        let mut places = Vec::new();
        for report in rejected.as_slice() {
            assert_eq!(report.code.as_str(), "requires.unmet", "{rejected:?}");
            let at = report.primary.span;
            assert_eq!(&text[at.start as usize..at.end as usize], "once(SQUARE)");
            let says = |message: &str| report.related.iter().any(|part| part.message == message);
            for instance in ["once", "held", applied] {
                let made = format!("this call makes the instance `{instance}<Square>`");
                assert!(says(&made), "{instance}: {rejected:?}");
            }
            for &(name, within) in &wanted {
                let made = format!("this call makes the instance `{within}<Square>`");
                let place = (report.related.iter()).find(|part| {
                    part.message
                        .starts_with(&format!("`{name}` is called here"))
                });
                if let Some(place) = place.filter(|_| says(&made))
                    && !places.contains(&place.location)
                {
                    places.push(place.location);
                    found.push((name, within));
                }
            }
        }
        found.sort_unstable();
        assert_eq!(rejected.len(), wanted.len(), "{applied}: {rejected:?}");
        assert_eq!(found, wanted, "{applied}: {rejected:?}");
    }

    let rejected = analysed(&(program("Left") + "const FAILS: i64 = twice(SQUARE)\n"));
    assert_eq!(rejected.len(), 1, "{rejected:?}");
    for instance in ["twice", "first", "second", "held", "Left"] {
        let made = format!("this call makes the instance `{instance}<Square>`");
        let related = &rejected.as_slice()[0].related;
        assert!(
            related.iter().any(|part| part.message == made),
            "{instance}: {rejected:?}"
        );
    }
}

/// CTRL-16, GEN-7j: so they are where the instance's arguments alone select no
/// branch: a condition that is no constant judges both, one on a pass judges
/// what each pass selects, and a request takes its defaults (GEN-2d) (#3057).
#[test]
fn the_branches_of_an_undecided_condition_are_judged() {
    as_annotated(
        "is_tests.undecided.hgl",
        include_str!("fixtures/is_tests.undecided.hgl"),
    );
}

/// CTRL-15, CTRL-16, GEN-7j: field names and pack keys select in each
/// pass, and ordinary iteration values leave both arms to be checked.
/// Value packs and calls through defaults and requirements use the same rules.
#[test]
fn type_tests_can_select_by_a_loop_binding() {
    as_annotated(
        "is_tests.loops.hgl",
        include_str!("fixtures/is_tests.loops.hgl"),
    );
}

/// UNIT-13, CTRL-16: a constant depends on what the selected branch reads, and
/// on nothing in the other (#3057).
#[test]
fn a_constant_depends_on_the_selected_branch_alone() {
    as_annotated(
        "is_tests.cycles.hgl",
        include_str!("fixtures/is_tests.cycles.hgl"),
    );
}

/// UNIT-10: the names on either side are looked up as any are.
#[test]
fn a_test_looks_its_names_up() {
    let checked = common::module(
        "abstract struct Shape { name: str }\n\
         const fn right(shape: Shape) -> bool => shape is Rnd\n\
         const fn left(shape: Shape) -> bool => shp is Shape\n",
    );
    let unknown = checked.findings.iter();
    let unknown = unknown.filter(|finding| finding.code == "name/name.unknown");
    assert_eq!(unknown.count(), 2, "{}", checked.report);
}

/// CTRL-16, GEN-7j: a nested type test judges its selected branch only in
/// passes that reach the test through the enclosing conditionals (#3356).
#[test]
fn outer_guards_limit_the_passes_that_reach_a_type_test() {
    as_annotated(
        "is_tests.outer_guards.hgl",
        include_str!("fixtures/is_tests.outer_guards.hgl"),
    );
}

/// CTRL-16, GEN-7j, TYPE-18: open requests leave a guard undecided. A
/// concrete field pass supplies the field value's type for a cold query.
#[test]
fn outer_guards_distinguish_open_arguments_from_runtime_values() {
    as_annotated(
        "is_tests.open_guards.hgl",
        include_str!("fixtures/is_tests.open_guards.hgl"),
    );
}

/// CTRL-15, CTRL-16, GEN-7j: open layouts defer selection. A loop under
/// another selection or inside a hook uses the domain's payload layout.
#[test]
fn field_passes_follow_the_instance_domain() {
    as_annotated(
        "is_tests.field_domains.hgl",
        include_str!("fixtures/is_tests.field_domains.hgl"),
    );
}

/// CTRL-15, CTRL-16, TYPE-18: a nested loop and a local alias see the
/// value of this field, even where the declaration unrolled every pass.
#[test]
fn nested_fields_and_aliases_use_the_current_pass() {
    as_annotated(
        "is_tests.field_aliases.hgl",
        include_str!("fixtures/is_tests.field_aliases.hgl"),
    );
}

/// GEN-7j, GEN-17, TYPE-18: concrete pack entries and generic arguments
/// supply the types of operands and annotations in the selected pass.
#[test]
fn branch_guards_and_domains_use_the_instance_inputs() {
    as_annotated(
        "is_tests.branch_inputs.hgl",
        include_str!("fixtures/is_tests.branch_inputs.hgl"),
    );
}

/// GEN-8, GEN-17, FN-19, TYPE-18: an open entry defers selection. The
/// element type of a homogeneous pack is known even without call inputs.
#[test]
fn pack_entries_defer_open_keys_and_keep_homogeneous_types() {
    as_annotated(
        "is_tests.partial_packs.hgl",
        include_str!("fixtures/is_tests.partial_packs.hgl"),
    );
}

/// FN-19, CTRL-16: replay aliases and retain known inputs around an
/// individual deferred entry, including inside a cold query.
#[test]
fn pack_aliases_and_membership_keep_their_own_inputs() {
    as_annotated(
        "is_tests.pack_aliases.hgl",
        include_str!("fixtures/is_tests.pack_aliases.hgl"),
    );
}

/// GEN-8, GEN-17, TYPE-18: a field name supplies its key in this pass.
/// A retained pack or element type still leaves the selection open.
#[test]
fn field_keys_and_projected_pack_entries_select_only_known_arms() {
    as_annotated(
        "is_tests.pack_fields.hgl",
        include_str!("fixtures/is_tests.pack_fields.hgl"),
    );
}

/// CTRL-12/15/16, GEN-17, TYPE-9: a query sees the active pack key,
/// ordinary iteration bindings and the held type of an atomic field.
#[test]
fn loop_passes_restore_keys_and_iteration_types() {
    as_annotated(
        "is_tests.loop_passes.hgl",
        include_str!("fixtures/is_tests.loop_passes.hgl"),
    );
}

/// ERR-12, GEN-7e/8, TYPE-18: restore non-null proofs and select each
/// initializer with this instance's arguments, including retained keys.
#[test]
fn query_replay_preserves_proofs_and_open_results() {
    as_annotated(
        "is_tests.query_replay.hgl",
        include_str!("fixtures/is_tests.query_replay.hgl"),
    );
}

/// ERR-3/12, EXPR-34, TYPE-18: a query sees the facts on the path
/// that reaches it through an earlier statement or an enclosing arm.
#[test]
fn branch_queries_follow_surviving_proofs() {
    as_annotated(
        "is_tests.path_proofs.hgl",
        include_str!("fixtures/is_tests.path_proofs.hgl"),
    );
}

/// TIME-1/4/5/6, CTRL-12, TYPE-9: a node's bindings and the values a
/// hook reads supply the domains and items of deferred loops.
#[test]
fn hook_loops_use_node_bindings_and_held_items() {
    as_annotated(
        "is_tests.hook_loops.hgl",
        include_str!("fixtures/is_tests.hook_loops.hgl"),
    );
}

/// GEN-7e/8a, TYPE-18: a retained type can still change an operator's
/// result, whether the request omitted it or supplied a hole.
#[test]
fn omitted_types_leave_operator_results_open() {
    as_annotated(
        "is_tests.open_results.hgl",
        include_str!("fixtures/is_tests.open_results.hgl"),
    );
}

/// FN-14/17, UNIT-10, GEN-17: restore the lambda's own inputs and
/// distinguish an ordinary function called types from a pack view.
#[test]
fn deferred_callbacks_and_named_domains_keep_their_types() {
    as_annotated(
        "is_tests.callback_domains.hgl",
        include_str!("fixtures/is_tests.callback_domains.hgl"),
    );
}

const CONFIGURED_PROOFS: &str = include_str!(
    "../../../hgl_cli/tests/hgraph/fixtures/full/types/is_tests.configured_proofs.hgl"
);

/// EXPR-6, ERR-12, CTRL-6: use the path to the right operand and type
/// each switch label in the scope that supplies its locals (TYPE-18).
#[test]
fn right_operands_and_switch_labels_restore_local_proofs() {
    let (header, _) = CONFIGURED_PROOFS
        .split_once("\nimpl const fn and_")
        .expect("configured overload");
    let (_, cases) = CONFIGURED_PROOFS
        .split_once("# Shared scalar cases\n")
        .expect("shared scalar cases");
    let (cases, _) = cases
        .split_once("# Configured graph controls\n")
        .expect("configured graph controls");

    // EXPR-6: plain links narrow the right operand, so both<Round> is rejected.
    let header = header.replace("is_tests.configured_proofs", "is_tests.operand_proofs");
    let cases = cases.replace("&&{strict: true}", "&&").replace(
        "instantiate both<Round>",
        "# expect-error(type, \"key.unstable\")\ninstantiate both<Round>",
    );
    let remaining = include_str!("fixtures/is_tests.operand_proofs.hgl");
    let plain = format!("{header}\n{cases}{remaining}");
    as_annotated("is_tests.operand_proofs.hgl", &plain);
}

/// TIME-1, TYPE-9/18, GEN-8: a hook reads the input payload and an
/// explicit request supplies the result of its own deferred query.
#[test]
fn hook_domains_and_boolean_requests_select_their_arms() {
    as_annotated(
        "is_tests.operand_modes.hgl",
        include_str!("fixtures/is_tests.operand_modes.hgl"),
    );
}

/// CTRL-15/16, GEN-7j: unused loop names cannot multiply trials. A
/// referenced name still has its own value throughout a nested selection.
#[test]
fn nested_passes_skip_unused_keys_but_correlate_named_keys() {
    as_annotated(
        "is_tests.deep_passes.hgl",
        include_str!("fixtures/is_tests.deep_passes.hgl"),
    );
}

/// FN-7/17, GEN-2b: direct arguments, result places and sibling callbacks.
#[test]
fn anonymous_inputs_follow_call_inference() {
    as_annotated(
        "is_tests.callback_places.hgl",
        include_str!("fixtures/is_tests.callback_places.hgl"),
    );
}

/// EXPR-6, ERR-12: a plain link guards its right operand.
#[test]
fn a_plain_link_proves_its_left_operand_in_its_right_one() {
    as_annotated(
        "is_tests.plain_proofs.hgl",
        include_str!("fixtures/is_tests.plain_proofs.hgl"),
    );
}

/// EXPR-20, ERR-12: a configured link evaluates both operands and guards
/// neither.
#[test]
fn a_configured_link_proves_nothing_in_its_right_operand() {
    as_annotated("is_tests.configured_proofs.hgl", CONFIGURED_PROOFS);
}

/// EXPR-20, ERR-3, EXPR-34, TIME-4: a configured link proves no result
/// variant, struct or input validity on the right or in the selected branch.
#[test]
fn configured_values_require_independent_guards() {
    as_annotated(
        "examples.configured_values.hgl",
        include_str!(
            "../../../hgl_cli/tests/hgraph/fixtures/full/graph/examples.configured_values.hgl"
        ),
    );
}

/// TYPE-18, GEN-8: a request's type can itself contain a cold Boolean query.
#[test]
fn deferred_queries_resolve_inside_request_types() {
    as_annotated(
        "is_tests.request_queries.hgl",
        include_str!("fixtures/is_tests.request_queries.hgl"),
    );
}

/// CTRL-15/16, GEN-7j: a dead alias cannot distinguish two loop passes.
#[test]
fn unrelated_locals_do_not_multiply_field_passes() {
    as_annotated(
        "is_tests.irrelevant_keys.hgl",
        include_str!("fixtures/is_tests.irrelevant_keys.hgl"),
    );
}

/// EXPR-34.9, TYPE-12, GEN-7: an instance may introduce a window
/// directly or through a generic field of the requested struct.
#[test]
fn a_cast_target_must_still_be_ordinary_after_substitution() {
    for target in ["S", "Wrapper<S>"] {
        let checked = common::module(&format!(
            r#"
abstract struct Shape {{ name: str }}
struct Recent : Shape {{ samples: rolling_window<i64, 2> }}
struct Wrapper<T> : Shape {{ item: T }}
fn probe<S>(x: Shape, witness: S) -> bool => (x as {target}) != null
fn use_recent(x: Shape, recent: Recent) -> bool => probe(x, recent)
"#
        ));
        assert!(
            checked.findings.iter().any(
                |finding| finding.code == "type/type.not_ordinary" && finding.rule == "EXPR-34"
            ),
            "{target}: {}",
            checked.report
        );
    }
}

/// FN-19, TIME-9a.3: a heterogeneous pack has no declared entry type
/// until the call supplies it. The fitted entry still has no whole Shape.
#[test]
fn a_fitted_pack_entry_is_checked_as_a_node_input() {
    let checked = common::module(
        r#"
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn inspect<...Ts>(xs: ...Ts) -> bool {
    when all_valid(xs[0]) { return xs[0] is Round }
}
fn use_pack(shape: Shape) -> bool => inspect(shape)
"#,
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "type/type.mismatch" && finding.rule == "TIME-9a"),
        "{}",
        checked.report
    );
}

/// The structs of the #4170 cases.
const SHAPES: &str = r#"module m
abstract struct Shape { x: f64 }
abstract struct Flat : Shape { area: f64 }
struct Square : Flat { side: f64 }
struct Held { shape: atomic<Shape> }
"#;

/// Checks `text` after [`SHAPES`] against its annotations.
#[track_caller]
fn shapes(text: &str) {
    as_annotated("m.hgl", &format!("{SHAPES}{text}"));
}

/// TIME-7, TIME-9a.3, TYPE-11: an arrival in a window is a whole Shape,
/// which a plain abstract input has not and an atomic one has (#4170).
#[test]
fn a_plain_abstract_input_is_no_arrival_of_a_window() {
    shapes(
        r#"fn plain(shape: Shape) -> rolling_window<Shape, 2> {
    when all_valid(shape) {
        # expect-error(type, "type.mismatch")
        return shape
    }
}
fn assigned(shape: Shape) -> rolling_window<Shape, 2> {
    inject out
    when all_valid(shape) {
        # expect-error(type, "type.mismatch")
        out = shape
    }
}
fn held(shape: atomic<Shape>) -> rolling_window<Shape, 2> {
    when { return shape }
}
"#,
    );
}

/// TIME-7, TIME-9a.3, TYPE-9: an atomic field or element of `out` takes a
/// whole Shape, which a plain abstract input has not (#4170).
#[test]
fn a_plain_abstract_input_is_no_value_of_an_atomic_place() {
    shapes(
        r#"fn field(shape: Shape) -> Held {
    inject out
    when all_valid(shape) {
        # expect-error(type, "type.mismatch")
        out.shape = shape
    }
}
fn element(shape: Shape) -> list<atomic<Shape>, 1> {
    inject out
    when all_valid(shape) {
        # expect-error(type, "type.mismatch")
        out[0] = shape
    }
}
fn from_atomic(shape: atomic<Shape>) -> Held {
    inject out
    when { out.shape = shape }
}
fn plain_element(shape: Shape) -> list<Shape, 1> {
    inject out
    when { out[0] = shape }
}
"#,
    );
}

/// TIME-9a.3, CTRL-12: no struct selects a case, a plain input's or any
/// other (#4170).
#[test]
fn a_plain_abstract_input_selects_no_case() {
    shapes(
        r#"fn selected(shape: Shape) -> f64 {
    when all_valid(shape) {
        # expect-error(type, "type.mismatch")
        switch shape {
            default: { return shape.x }
        }
    }
}
"#,
    );
}

/// EXPR-34.8, EXPR-34.9: a null test makes the `let` that holds a cast a
/// connection of S, whose own test proves a struct that inherits from S
/// (#4170).
#[test]
fn a_present_cast_is_tested_for_a_further_struct() {
    shapes(
        r#"fn side(shape: Shape) -> f64 {
    let flat = shape as Flat
    if flat != null {
        if flat is Square { return flat.side }
        return flat.area
    }
    return shape.x
}
"#,
    );
}

/// EXPR-34.9: so a cast of it is one of a plain connection (#4170).
#[test]
fn a_present_cast_is_cast_to_a_further_struct() {
    shapes(
        r#"fn side(shape: Shape) -> f64 {
    let flat = shape as Flat
    if flat != null {
        let square = flat as Square
        if square != null { return square.side }
        return flat.area
    }
    return shape.x
}
"#,
    );
}

/// EXPR-34.9: the null test of a `let` that holds a cast is an ordinary
/// `bool`, also where a test before it proved the same (#4170).
#[test]
fn a_second_null_test_of_a_cast_is_an_ordinary_bool() {
    shapes(
        r#"fn flagged(const sure: bool, x: f64) -> f64 => x
fn first(shape: Shape) -> f64 {
    let square = shape as Square
    return flagged(square != null, shape.x)
}
fn second(shape: Shape) -> f64 {
    let square = shape as Square
    if square != null { return flagged(square != null, square.side) }
    return shape.x
}
"#,
    );
}
