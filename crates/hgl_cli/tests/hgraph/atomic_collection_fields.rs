//! Runs the atomic struct collection-field regression on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-9: replay atomic structs with set, map and growing-list fields
/// into lifted helpers. A shape rejected by the emitter leaves those
/// tests and a scalar test in the same module runnable.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_struct_collection_fields_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-collection-fields");
    let file = write(
        &root,
        "demo.atomic_collection_fields.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_hgraph/tests/fixtures/demo.atomic_collection_fields.hgl"
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{stdout}{}",
        text(&output.stderr)
    );
    for name in [
        "an_atomic_struct_with_a_set",
        "an_atomic_struct_with_a_dictionary",
        "an_atomic_struct_with_a_list",
        "a_scalar_in_the_same_module",
    ] {
        assert!(
            stdout.contains(&format!(
                "passed   executable  demo.atomic_collection_fields::{name}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains("demo.atomic_collection_fields.hgl:39:36: the hgraph target does not write a temporal value of `atomic<WithPairs>` yet"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 1 not run\n"),
        "{stdout}"
    );
}
