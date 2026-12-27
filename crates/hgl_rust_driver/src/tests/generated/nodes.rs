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
test fitted_nulls {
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

    let main = output
        .files
        .iter_mut()
        .find(|file| file.path == MAIN)
        .unwrap();
    main.text = include_str!("../../../tests/goldens/nodes/probe.rs").into();
    output.files.push(File {
        path: "program/src/alloc_count.rs".into(),
        text: include_str!("../../../../../runtime/rust/alloc_count/src/lib.rs").into(),
    });
    let program = output
        .crates
        .iter_mut()
        .find(|made| made.name == hgl_rust::PROGRAM)
        .unwrap();
    program.uses.push("hgl_engine".into());

    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    let built = workspace.build(&output, None).unwrap();
    let ran = std::process::Command::new(built.executable)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&ran.stdout));
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}
