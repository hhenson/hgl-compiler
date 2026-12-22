//! An ordinary struct wired as the constant of an `atomic` connection, as
//! the hgraph target writes it (FN-3, TYPE-9).

use super::emit_with;

/// FN-3, TYPE-9, hgl-compiler#2374: an ordinary struct wired into an
/// `atomic` connection is a constant of the struct's one endpoint, `TS<S>`,
/// and none of the tests that wire one is blocked.
#[test]
fn an_atomic_struct_constant_is_wired_on_one_endpoint() {
    let emitted = emit_with(
        &[(
            "demo.atomic_constants.hgl",
            include_str!("../fixtures/demo.atomic_constants.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-atomic_constants.cpp")
        .unwrap()
        .text;
    for name in ["Quote_hgl", "Batch_hgl"] {
        let written = format!("::hgl::demo_hgl::atomic_constants_hgl::m_::{name}");
        let constant = format!("::hglrt::constant<{written}, ::hgraph::TS<{written}>>");
        assert!(unit.contains(&constant), "{constant} in\n{unit}");
    }
}
