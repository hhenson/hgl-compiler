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
