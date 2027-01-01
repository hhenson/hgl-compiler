//! TIME-7 reads of a node's own dictionary or list result through
//! `inject out` on the native hgraph target (hgl-compiler#1223).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TIME-7: "`inject out` exposes that same result for reads". A keyed
/// accumulator and a growing list read `out` whole and run, as a scalar
/// result does. A read after a write in the same evaluation sees that
/// write. TIME-1, ERR-14: a read of a dictionary `out` that is not valid
/// fails with `value.unset_read`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_or_list_out_is_read() {
    if !sdk_named() {
        return;
    }
    let root = scratch("collection-out-reads");
    let file = write(
        &root,
        "demo.collection_out_reads.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.collection_out_reads.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    for name in [
        "a_dictionary_out",
        "keys_accumulate_apart",
        "a_key_leaves",
        "a_read_after_a_write",
        "a_list_out",
        "a_scalar_out",
    ] {
        assert!(
            stdout.contains(&format!(
                "passed   executable  demo.collection_out_reads::{name}\n"
            )),
            "{name}: {stdout}{}",
            text(&output.stderr)
        );
    }
    let (_, failed) = stdout
        .split_once("FAILED   executable  demo.collection_out_reads::an_unguarded_read\n")
        .unwrap_or_else(|| panic!("{stdout}"));
    assert!(
        failed.lines().next().is_some_and(|line| line
            .contains("value.unset_read: a set or a dictionary that is not valid is read whole")),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 6 passed, 1 failed, 0 not run\n"),
        "{stdout}"
    );
}
