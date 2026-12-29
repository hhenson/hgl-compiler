//! GEN-20g: run the pinned specification example on the hgraph SDK.

use super::{scratch, sdk_named, write};

/// Execute the complete module from GEN-20g against the native runtime.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn assignment_through_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/generics-and-operators.md");
    let header = "module examples.assignment_through\n";
    let (_, example) = spec.split_once(header).expect("GEN-20g example module");
    let (body, _) = example.split_once("  ```").expect("end of GEN-20g example");
    let mut source = header.to_owned();
    for line in body.lines() {
        source.push_str(line.strip_prefix("  ").unwrap_or(line));
        source.push('\n');
    }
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
