//! The lines written for a callback that another module's instance holds.

use super::emit_with;

/// FN-14: core's instance of a `reduce` holds the callback its caller
/// wrote, and what is written for it in core's unit names the line it has
/// in the caller's file (#1375).
#[test]
fn a_callback_in_another_modules_instance_keeps_its_line() {
    let emitted = emit_with(
        &[(
            "demo.nullable_branches.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/graph/demo.nullable_branches.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    // Core's unit is split, so its parts are read together.
    let core: Vec<&str> = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/mod-core"))
        .flat_map(|file| file.text.lines())
        .collect();
    assert!(core.iter().any(|line| line.contains("core:if on line ")));
    let unplaced: Vec<&&str> = core
        .iter()
        .filter(|line| line.contains("on line 0"))
        .collect();
    assert!(unplaced.is_empty(), "{unplaced:?}");
}
