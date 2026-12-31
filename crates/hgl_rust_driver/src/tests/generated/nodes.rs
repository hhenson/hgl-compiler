//! Written node handlers through the driver and compiled engine. The HGL
//! fixture preserves the first three records from #3100. The native probe
//! also measures evaluation counts, allocations and warm cycle time.

use super::*;

const SOURCE: &str = include_str!("../../../tests/goldens/nodes/nodes.hgl");

/// TIME-3, TIME-4, TIME-7. Compare the complete records for the three cases
/// in #3100, and run the remaining assertions in the same program.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_nodes_match_the_hgraph_record() {
    let directory = scratch();
    let made = record(directory.path(), &[("nodes.hgl", SOURCE)]);
    let expected = include_str!("../../../tests/goldens/nodes/hgraph.txt").replacen(
        "target hgraph\n",
        "target hgl-rust\n",
        1,
    );
    assert!(made.starts_with(&expected), "{made}");
}

/// CTRL-10, TYPE-14, ERR-12. Folded and nested nulls keep the optional
/// payload type of their context, including under a checked read.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_node_nulls_keep_their_payload_type() {
    let source = "module m
struct Marker { n: i64 }
fn null_in_else(x: i64, a: bool) -> i64 {
    when {
        let v: i64? = if a { x } else { if false { x } }
        return if v != null { v } else { 0 }
    }
}
fn nested_null(x: i64) -> i64 {
    when {
        let v: i64? = { { if false { x } } }
        return if v != null { v } else { 0 }
    }
}
fn null_condition(x: i64) -> i64 {
    when {
        if (if false { true }) { return 1 }
        return x
    }
}
fn null_rhs(x: bool) -> bool {
    when { return !x || (if false { true }) }
}
fn folded_nullable(x: i64, a: bool) -> i64 {
    when {
        let v: i64? = if a { x } else { if !(Marker is Marker) { x } }
        let nested: i64? = { { if !(Marker is Marker) { x } } }
        let choice: bool? = if a { if !(Marker is Marker) { true } }
                            else { if !(Marker is Marker) { false } }
        if nested != null { return nested }
        if choice != null { return 99 }
        return if v != null { v } else { 0 }
    }
}
fn folded_condition(x: i64) -> i64 {
    when {
        if (if !(Marker is Marker) { true }) { return 1 }
        return x
    }
}
fn folded_rhs(x: bool) -> bool {
    when { return !x || (if !(Marker is Marker) { true }) }
}
fn has_limit<const k: i64?>(x: i64) -> bool { when { return k != null } }
test fitted_nulls {
    assert eval has_limit<3>([1]) == [true]
    assert eval has_limit<null>([1]) == [false]
    assert eval null_in_else([7, 8], [true, false]) == [7, 0]
    assert eval nested_null([7]) == [0]
    assert eval folded_nullable([7, 8], [true, false]) == [7, 0]
}
test checked_nulls {
    assert raises(\"value.null\") { eval null_condition([7]) }
    assert eval null_rhs([false]) == [true]
    assert raises(\"value.null\") { eval null_rhs([true]) }
    assert raises(\"value.null\") { eval folded_condition([7]) }
    assert eval folded_rhs([false]) == [true]
    assert raises(\"value.null\") { eval folded_rhs([true]) }
}
";
    record(scratch().path(), &[("nulls.hgl", source)]);
}

/// ERR-12, TYPE-14, CTRL-10. Run the same compound null tests as hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_nodes_test_compound_nulls() {
    let source = include_str!(
        "../../../../hgl_cli/tests/hgraph/fixtures/values/demo.compound_null_tests.hgl"
    );
    record(
        scratch().path(),
        &[("demo.compound_null_tests.hgl", source)],
    );
}

/// CTRL-5, CTRL-10, FN-7. An unreachable tail contributes no type, and
/// returning from the arm publishes immediately and leaves the handler.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_node_return_discards_unreachable_tail() {
    let source = "module m
fn result_of(x: i64, gate: bool) -> i64 {
    when {
        let a = if gate {
            return x
            true
        } else { x }
        if valid(x) { return 19 }
        return a
    }
}
fn both_return(x: i64, gate: bool, choose_x: bool) -> i64 {
    when {
        let a = if gate {
            if choose_x { return x } else { return 19 }
            true
        } else { x }
        return a
    }
}
fn initializer_returns(x: i64, gate: bool) -> i64 {
    when {
        let a = if gate {
            let b: i64 = { return x }
            true
        } else { x }
        if valid(x) { return 19 }
        return a
    }
}
fn initializer_branches_return(x: i64, gate: bool, choose_x: bool) -> i64 {
    when {
        let a = if gate {
            let b: i64 = if choose_x { return x } else { return 19 }
            true
        } else { x }
        return a
    }
}
fn condition_returns(x: i64, gate: bool) -> i64 {
    when {
        let a = if gate {
            if ({ return x }) { return 1 }
            true
        } else { x }
        if valid(x) { return 19 }
        return a
    }
}
fn formatted_returns(x: i64, gate: bool) -> i64 {
    when {
        let a = if gate {
            let s = format(\"{}\", ({ return x }) && gate)
            true
        } else { x }
        if valid(x) { return 19 }
        return a
    }
}
fn publication_returns(x: i64, gate: bool) -> i64 {
    inject out
    when {
        let a = if gate {
            out = { return x }
            true
        } else { x }
        if valid(x) { return 19 }
        return a
    }
}
fn short_circuit_return(x: i64, left: bool, use_and: bool) -> i64 {
    when {
        let a = if use_and {
            let flag: bool = left && { return x }
            19
        } else {
            let flag: bool = left || { return x }
            29
        }
        return a
    }
}
test leaves_the_handler {
    assert eval result_of([41, 42], [true, false]) == [41, 19]
    assert eval both_return([41, 42, 43], [true, true, false], [true, false, false]) == [41, 19, 43]
    assert eval initializer_returns([41, 42], [true, false]) == [41, 19]
    assert eval initializer_branches_return([41, 42, 43], [true, true, false], [true, false, false]) == [41, 19, 43]
    assert eval condition_returns([41, 42], [true, false]) == [41, 19]
    assert eval formatted_returns([41, 42], [true, false]) == [41, 19]
    assert eval publication_returns([41, 42], [true, false]) == [41, 19]
    assert eval short_circuit_return([41, 42, 43, 44], [true, false, true, false], [true, true, false, false]) == [41, 19, 29, 44]
}
";
    record(scratch().path(), &[("returning.hgl", source)]);
}

/// TIME-3, FN-3, NUM-1. Count entry into the real generated hook, test
/// endpoint identity and real results, and time an uninstrumented piece.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_node_cycles_allocate_nothing() {
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), SOURCE).output;
    assert!(
        output.tests.iter().all(|test| test.blocked.is_none()),
        "{:?}",
        output.tests
    );

    let module = output
        .files
        .iter_mut()
        .find(|file| file.path == "crates/bench_nodes/src/lib.rs")
        .unwrap();
    let quiet = module.text.find("pub fn quiet(").unwrap();
    let entry = ") -> Result<(), Fault> {\n";
    let entry = quiet + module.text[quiet..].find(entry).unwrap() + entry.len();
    module.text.insert_str(
        entry,
        "            EVALUATIONS.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);\n",
    );
    module.text.push_str("\n/// Hook entries in the native node probe.\npub static EVALUATIONS: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);\n");

    output.files.push(File {
        path: "program/src/alloc_count.rs".into(),
        text: include_str!("../../../../../runtime/rust/alloc_count/src/lib.rs").into(),
    });
    run_probe(
        directory.path(),
        &mut output,
        include_str!("../../../tests/goldens/nodes/probe.rs"),
    );
}

/// NUM-2, NUM-3, NUM-4, EXPR-2, ERR-17.3, ERR-17.5. Reproduce the timed
/// records in #3101 and check the first failure in each handler and graph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn written_node_operations_run_and_fail_at_their_own_lines() {
    let source = r#"module m
fn double(x: i64) -> i64 { when { return x * 2 + 1 } }
fn twice(x: i64) -> i64 => double(double(x))
fn divides(x: i64) -> i64 { when { return 12 // x } }
fn pass(x: i64) -> i64 { when { return x } }
fn over(x: i64) -> i64 {
    when {
        let more = if x == 0 { 9223372036854775807 } else { 0 }
        let saved = more
        return x + 1 + saved - 1
    }
}
fn two_failures(x: i64, y: i64) -> i64 => over(pass(pass(x))) + divides(y)
fn positional(x: i64) -> i64 {
    when {
        return (12 // x) # positional first
             + (12 % x)
    }
}
fn named(x: i64, y: i64, take: bool) -> i64 {
    when {
        return if take {
            sub_(rhs: 12 // x, # named first
                 lhs: 9 // y)
        } else { 7 }
    }
}
fn node_sum(x: i64, y: i64) -> i64 {
    when {
        return x
             + y # node symbol
    }
}
fn lifted_sum(x: i64, y: i64) -> i64 {
    return x
         + y # lifted symbol
}
fn sub(x: i64) -> i64 { when { return x - 1 } }
fn mul(x: i64) -> i64 { when { return x * 2 } }
fn neg(x: i64) -> i64 { when { return -x } }
fn rem(x: i64) -> i64 { when { return 12 % x } }
fn real_over(x: f64) -> bool {
    when { return ((x + x) - (x * -x)) == (x / 0.5) }
}
fn real(x: f64) -> bool {
    when {
        let quotient = 12.0 // x
        let remainder = 12.0 % x
        return (quotient == (12.0 / x)) && !(remainder == remainder)
    }
}
fn real_equal(x: f64, y: f64) -> bool { when { return x =={abs: -0.0, rel: 0} y } }
fn bool_equal(x: bool, y: bool) -> bool { when { return x == y } }
fn lifted_equal(x: i64, y: i64) -> bool => eq_{rel: 0, abs: 0}(x, y)
test traces {
    assert eval twice([1, _, 2]) == [7, _, 11]
    assert eval named([0, 2], [0, 3], [false, true]) == [7, -3]
    assert eval over([1, 5]) == [1, 5]
    assert eval real_equal([1.0, 2.0], [1.0, 3.0]) == [true, false]
    assert eval bool_equal([true, false], [true, true]) == [true, false]
    assert eval lifted_equal([1, 2], [1, 3]) == [true, false]
    assert eval real([0.0]) == [true]
    assert eval real_over([1e308]) == [true]
}
test graph_failure { eval two_failures([1, 0], [1, 0]) }
test operand_failure { eval positional([0]) }
test named_failure { eval named([0], [0], [true]) }
test node_overflow { eval node_sum([9223372036854775807], [1]) }
test lifted_overflow { eval lifted_sum([9223372036854775807], [1]) }
test sub_overflow { eval sub([-9223372036854775808]) }
test mul_overflow { eval mul([9223372036854775807]) }
test neg_overflow { eval neg([-9223372036854775808]) }
test remainder_failure { eval rem([0]) }
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), 10);
    assert!(matches!(outcomes[0], CaseOutcome::Passed));
    for (outcome, (marker, code, node)) in outcomes[1..].iter().zip([
        ("fn divides", "division_by_zero", "divides"),
        ("# positional first", "division_by_zero", "positional"),
        ("# named first", "division_by_zero", "named"),
        ("# node symbol", "out_of_range", "node_sum"),
        ("# lifted symbol", "out_of_range", "add_"),
        ("fn sub(", "out_of_range", "sub"),
        ("fn mul(", "out_of_range", "mul"),
        ("fn neg(", "out_of_range", "neg"),
        ("fn rem(", "division_by_zero", "rem"),
    ]) {
        let line = source
            .lines()
            .position(|line| line.contains(marker))
            .unwrap()
            + 1;
        assert!(
            said(outcome).ends_with(&format!("m.hgl:{line}: numeric.{code}, in run of `{node}`")),
            "{outcome:?}"
        );
    }
    let (_, failure) = record.split_once("\ntest m::graph_failure\n").unwrap();
    let (failure, _) = failure.split_once("\ntest ").unwrap();
    assert!(
        failure.contains("\ncell 0 13\nbroke numeric.division_by_zero\n"),
        "{failure}"
    );
}

/// TIME-5, TIME-6, FN-3: a `state` and a `cache` of a scalar keep what a handler
/// wrote, begin again in each run, and take their first value from a setting or from
/// a cell before them. Two nodes have cells of their own.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn cells_keep_what_a_handler_wrote() {
    let source = "module m
fn seeded(x: i64, const seed: i64) -> i64 {
    state total: i64 = seed
    cache step: i64 = total + 1
    when {
        total += step
        return total
    }
}
fn previous(x: str) -> str {
    state last: str = \"-\"
    when {
        let before = last
        last = x
        return before
    }
}
fn flipped(x: i64) -> bool {
    state on: bool = false
    when {
        on = !on
        return on
    }
}
fn apart(a: i64, b: i64) -> i64 => seeded(a, 0) - seeded(b, 0)
test cells {
    assert eval seeded([1, _, 1], 10) == [21, _, 32]
    assert eval seeded([1], 10) == [21]
    assert eval previous([\"a\", \"b\"]) == [\"-\", \"a\"]
    assert eval flipped([1, 1]) == [true, false]
    assert eval apart([1, 1], [1, _]) == [0, 1]
}
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

/// OPS-12, GEN-5. Core equality uses the selected comparison both in a
/// lifted call and inside a node handler.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn boolean_equality_uses_the_concrete_comparison() {
    let source = "module m
impl const fn compare_(lhs: bool, rhs: bool) -> CmpResult => .equivalent
fn same(a: bool, b: bool) -> bool => a == b
fn inside(a: bool, b: bool) -> bool { when { return a == b } }
test lifted { assert eval same([true], [false]) == [true] }
test handler { assert eval inside([true], [false]) == [true] }
";
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    assert!(
        matches!(
            outcomes.as_slice(),
            [CaseOutcome::Passed, CaseOutcome::Passed]
        ),
        "{record}"
    );
}
