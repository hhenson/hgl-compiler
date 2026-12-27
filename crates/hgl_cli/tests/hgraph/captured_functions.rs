//! ERR-7, FN-17: a capture of a function parameter covers whatever the
//! instance is given for it, a node, a graph, an operator or a value
//! function, as the call without `capture` calls it (hgl-compiler#2391),
//! or an anonymous function with what it captures (FN-14, #2461).

use super::{scratch, sdk_named, write};

/// ERR-8, SOURCE-3: use the pinned programs with the revised assertions.
/// Each Core part starts with its helpers, then the first documented test.
fn capture_source() -> String {
    let mut source = include_str!("../fixtures/probe.captured_function.hgl").to_owned();
    for part in [
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/captured_failures.hgl"),
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/capture_progress.hgl"),
        include_str!("../../../../spec/hgl_core/tests/conformance/runtime/error_provenance.hgl"),
    ] {
        let (_, body) = part.split_once('\n').expect("module header");
        source.push_str(body.split_once("/**").expect("first test").0);
    }
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/control-flow-and-sources.md");
    let (_, prices) = spec
        .split_once("module examples.closing_prices\n")
        .expect("closing prices");
    source.push_str(prices.split_once("```").expect("end of module").0);
    source
}

/// ERR-7: `capture` "names a callable and gives it the arguments its own
/// call takes".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captured_function_parameters_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("captured-functions");
    write(&root, "probe.captured_function.hgl", &capture_source());
    super::fixtures::run(&root, false);
}
