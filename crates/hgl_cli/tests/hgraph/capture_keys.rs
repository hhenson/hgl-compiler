//! A capture of the temporal key-set call, direct and through an HGL
//! graph, the executable cases of the issue (#897).

use super::{hgl_in, scratch, sdk_named, text, write};

/// ERR-7, SET-1: `capture(keys, rows)` and a capture of a graph that
/// returns `keys(rows)`, each read through `.value`.
const SOURCE: &str = include_str!("../../../hgl_hgraph/tests/fixtures/audit.capture_keys.hgl");

/// ERR-7: "`.value` retains the normal output type"; ERR-8: the child
/// starts, so no lifecycle failure escapes; SET-1: the captured key set
/// publishes as the key set does, silent on a value update.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_captured_key_set_follows_the_entries() {
    if !sdk_named() {
        return;
    }
    let root = scratch("capture-keys");
    let file = write(&root, "audit.capture_keys.hgl", SOURCE);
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
        "passed   executable  audit.capture_keys::direct_keys_follow_entries\n\
         passed   executable  audit.capture_keys::wrapped_keys_follow_entries\n\
         passed   executable  audit.capture_keys::value_updates_leave_keys_silent\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 3 passed, 0 failed, 0 not run\n"
    );
}
