//! A dictionary literal written with keys the compiler cannot tell apart,
//! the executable case of the issue (#942).

use super::{hgl_in, scratch, sdk_named, text, write};

/// EXPR-9: the literal is written, and where the compiler does not see
/// that two keys are one, the value written last is the one held. The
/// issue's program: `{key: 1, "a": 2}`, whose `key` may be `"a"`, reads 2
/// under `"a"` for every call.
const SOURCE: &str =
    hgl_test_paths::fixture!("crates/hgl_hgraph/tests/fixtures/audit.dict_dynamic_collision.hgl");

/// EXPR-9: the target writes the literal, and the test passes on the SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_with_runtime_keys_holds_the_value_written_last() {
    if !sdk_named() {
        return;
    }
    let root = scratch("dict-runtime-keys");
    let file = write(&root, "audit.dict_dynamic_collision.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.dict_dynamic_collision::overwrite\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}
