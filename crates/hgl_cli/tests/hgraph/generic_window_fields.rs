//! Compiler integration for the hgraph bundle schema of a generic struct's
//! window field (hgl-compiler#1504).

#[cfg(feature = "nightly")]
use std::fs;

#[cfg(feature = "nightly")]
use super::argument;
use super::{hgl_in, scratch, sdk_named, text, write};

const PROGRAM: &str = include_str!("../fixtures/demo.generic_window_fields.hgl");

/// TYPE-9 and TYPE-11: a generic struct whose window field takes its value
/// type and tick count from the struct's parameters, or its value type
/// with a duration maximum, writes its nominal bundle's schema, so the
/// concrete struct that holds an instance names an existing one.
#[cfg(feature = "nightly")]
#[test]
fn generic_window_fields_write_their_bundle_schema() {
    let root = scratch("generic-window-fields-emit");
    let file = write(&root, "generic_window_fields.hgl", PROGRAM);
    let out = root.join("cpp");
    let output = hgl_in(&["emit", "--out", &argument(&out), &file], &[], &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let header = fs::read_to_string(out.join("modules/type-demo-generic_window_fields.h"))
        .expect("the module's type header");
    for expected in [
        "struct hgraph::native_bundle<::hgl::demo_hgl::generic_window_fields_hgl::m_::Held_hgl<T_p_, N_p_>>",
        "::hgraph::Field<\"prices\", ::hglrt::list_value<::hglrt::bundle_value<T_p_>, ::hglrt::window_positions<N_p_>>>",
        "struct hgraph::native_bundle<::hgl::demo_hgl::generic_window_fields_hgl::m_::Timed_hgl<T_p_>>",
        "::hgraph::Field<\"prices\", ::hglrt::list_value<::hglrt::bundle_value<T_p_>>>",
        "::hgraph::Field<\"recent\", ::hglrt::list_value<::hgraph::Int>>",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in:\n{header}"
        );
    }
}

/// TYPE-9, TYPE-11 and END-9 on the pinned hgraph SDK: the concrete
/// struct compiles natively and its nested window field reads.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn generic_window_fields_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("generic-window-fields");
    let file = write(&root, "generic_window_fields.hgl", PROGRAM);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("executable cases: 2 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}
