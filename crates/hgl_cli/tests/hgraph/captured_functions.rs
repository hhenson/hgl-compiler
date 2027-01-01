//! ERR-7, FN-17: a capture of a function parameter covers whatever the
//! instance is given for it, a node, a graph, an operator or a value
//! function, as the call without `capture` calls it (hgl-compiler#2391),
//! or an anonymous function with what it captures (FN-14, #2461).

use super::{scratch, sdk_named, write};

#[path = "captured_functions/assembly.rs"]
mod assembly;
use assembly::capture_source;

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
