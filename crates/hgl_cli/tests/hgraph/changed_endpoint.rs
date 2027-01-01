//! CTRL-13: run the pinned specification example on the hgraph SDK.

use super::{scratch, sdk_named, write};

/// CTRL-13, TIME-10, TYPE-16: execute the module as the specification has it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn changed_endpoint_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/control-flow-and-sources.md");
    let header = "module examples.changed_endpoint\n";
    let (_, example) = spec.split_once(header).expect("CTRL-13 example module");
    let (body, _) = example.split_once("```").expect("end of CTRL-13 example");
    let root = scratch("changed-endpoint");
    write(
        &root,
        "examples.changed_endpoint.hgl",
        &format!("{header}{body}"),
    );
    super::fixtures::run(&root, false);
}
