//! GEN-20g, GEN-21c: run the pinned specification examples of an assignment
//! through a nullable on the hgraph SDK.

use super::{scratch, sdk_named, write};

/// The source of `module`, a complete example of the chapter.
fn example(module: &str) -> String {
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/generics-and-operators.md");
    let header = format!("module {module}\n");
    let (_, example) = spec.split_once(&header).expect("the example module");
    let (body, _) = example.split_once("  ```").expect("end of the example");
    let mut source = header;
    for line in body.lines() {
        source.push_str(line.strip_prefix("  ").unwrap_or(line));
        source.push('\n');
    }
    source
}

/// GEN-21c.7: the fixture `examples.composition_through`, which its suite runs
/// on the SDK, is the pinned module, which writes a connection of a `Quote?`.
#[test]
fn the_composition_through_fixture_is_the_pinned_module() {
    let fixture = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/full/places/examples.composition_through.hgl"
    );
    let pinned = example("examples.composition_through");
    // The comments above the module's declaration are the fixture's own.
    let start = fixture
        .find("module examples.composition_through\n")
        .expect("the module declaration");
    assert_eq!(fixture[start..].trim_end(), pinned.trim_end());
}

/// Execute the complete module from GEN-20g against the native runtime.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn assignment_through_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let mut source = example("examples.assignment_through");
    source.push_str(
        r#"
test nullable_receiver_paths {
    assert raises("value.null") { let lost = deep(null) }
    assert raises("value.null") { let lost = deep(Holder(inner: null, rows: [P(x: 1)])) }
    assert filled(P(x: 10)).x == 4
}
"#,
    );
    let root = scratch("assignment-through");
    write(&root, "examples.assignment_through.hgl", &source);
    super::fixtures::run(&root, false);
}
