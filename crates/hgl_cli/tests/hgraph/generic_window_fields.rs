//! Compiler integration for the hgraph bundle schema of a generic struct's
//! window field (hgl-compiler#1504).

use std::fs;

use super::{argument, hgl_in, scratch, text, write};

const PROGRAM: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/outputs/demo.generic_window_fields.hgl"
);

/// TYPE-9 and TYPE-11: a generic struct whose window field takes its value
/// type and tick count from the struct's parameters, or its value type
/// with a duration maximum, writes its nominal bundle's schema, so the
/// concrete struct that holds an instance names an existing one.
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
        "::hgraph::Field<\"prices\", ::hglrt::window_value<T_p_>>",
        "struct hgraph::native_bundle<::hgl::demo_hgl::generic_window_fields_hgl::m_::Timed_hgl<T_p_>>",
        "::hgraph::Field<\"recent\", ::hglrt::list_value<::hgraph::Int>>",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in:\n{header}"
        );
    }
}
