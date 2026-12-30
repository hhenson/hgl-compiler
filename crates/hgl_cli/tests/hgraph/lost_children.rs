//! TYPE-16i, END-3. Check the hgraph diagnostic for a nullable struct losing a field.

use super::{hgl_in, scratch, sdk_named, text, write};

/// The failure has no code, which `assert raises` would take (TST-10).
const ONLY: &str = r#"module review.lost_only

struct Only {
    tag: i64?
}

fn only(step: i64, name: str) -> Only? {
    when {
        if step == 1 { return Only(tag: 7) }
        return delta<Only?>(value: delta<Only>(removed: {name,}))
    }
}

test held {
    assert eval only(step: [1], name: ["tag"]) == [Only(tag: 7)]
}

test loses {
    assert eval only(step: [1, 2], name: ["tag"]) == [Only(tag: 7), _]
}
"#;

/// TYPE-9, TYPE-16i.3: a nullable that has a value is held whole, with no field's
/// validity. The loss of one fails, and publishes no null in its place.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_field_that_a_nullable_loses_fails_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lost-only");
    let file = write(&root, "review.lost_only.hgl", ONLY);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let told = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert!(!output.status.success(), "{told}");
    assert!(
        told.contains("a delta that removes a field or a position of a nullable")
            && told.contains("executable cases: 1 passed, 1 failed, 0 not run"),
        "{told}"
    );
}
