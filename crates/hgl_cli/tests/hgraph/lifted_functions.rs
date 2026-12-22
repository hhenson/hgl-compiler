//! A value function of a struct or a list given where the function type
//! takes an atomic or a window, on the native hgraph target (FN-17a,
//! GEN-5d, hgl-compiler#2382).

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-17a: "A value function given where `fn(...)` is expected is lifted
/// there (FN-6)", and GEN-5d has what lifting passes it, "an `atomic<S>`
/// as its S, a window as the list it reads as". The function given gives
/// what a direct call of it gives.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_value_function_is_lifted_over_what_a_function_type_takes() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lifted-functions");
    let file = write(
        &root,
        "demo.lifted_functions.hgl",
        include_str!("../fixtures/demo.lifted_functions.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 8 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}
