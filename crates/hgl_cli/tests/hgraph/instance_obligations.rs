//! GEN-7's instance obligations through the hgraph target: uses of a
//! selected result judged in the instance (hgl-compiler#681, #734).

use super::{hgl_in, scratch, text, write};

const SOURCE: &str = include_str!("fixtures/full/types/demo.instance_obligations.hgl");

/// GEN-7: the declarations admit the uses their instances decide, and
/// the program checks.
#[test]
fn selected_result_uses_check() {
    let root = scratch("instance-obligations-check");
    let source = write(&root, "demo.instance_obligations.hgl", SOURCE);
    let output = hgl_in(&["check", &source], &[], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}
