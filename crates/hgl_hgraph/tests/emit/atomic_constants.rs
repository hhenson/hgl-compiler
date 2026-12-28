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
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.atomic_constants.hgl"
            ),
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

/// TYPE-9, SVC-16: an `atomic` list, as `burst` gives, is one endpoint that
/// holds the ordinary list, and an index of it reads that list.
#[test]
fn an_atomic_list_is_one_endpoint_and_is_indexed_as_a_list() {
    let source = "module demo.whole_lists\n\
        fn first(values: atomic<list<i64>>) -> i64 { when { return values[0] } }\n\
        fn wired(values: atomic<list<i64>>) -> i64 => first(values)\n\
        test t { assert eval wired(values: [[1, 2]]) == [1] }\n";
    let emitted = emit_with(
        &[("demo.whole_lists.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-whole_lists.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hgraph::TS<::hglrt::list<::hgraph::Int>>"),
        "{unit}"
    );
    assert!(!unit.contains("::hgraph::TSL<"), "{unit}");
}
