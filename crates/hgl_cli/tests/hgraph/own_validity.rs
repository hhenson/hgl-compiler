//! TIME-3's `valid(out)`, which names no input, run through the C++ emitter
//! and native runtime (hgl-compiler#2392).

use super::{hgl_in, scratch, sdk_named, text, write};

/// `total` is the issue's program with a second input, which a handler
/// that asks for `out` alone needs valid too. `every` asks for no input
/// beside `out`, and so runs while `b` is not valid.
const SOURCE: &str = r#"module audit.own_validity

fn total(a: i64, b: i64) -> i64 {
    inject out
    when valid(a) && !valid(out) { return a }
    when valid(out) { return out + a + b }
}

fn every(a: i64, b: i64) -> i64 {
    inject out
    when valid(a) && !valid(out) { return a }
    when valid(out) && valid([]) { return out + 1 }
}

test a_handler_that_asks_for_out_alone_waits_for_each_input {
    assert eval total(a: [1, 2, _, 3], b: [_, _, 10, _]) == [1, _, 13, 26]
}

test a_handler_that_asks_for_no_input_waits_for_none {
    assert eval every(a: [1, 2, _, 3], b: [_, _, 10, _]) == [1, 2, 3, 4]
}
"#;

/// TIME-3: "Omitting the validity selector requires all temporal inputs to
/// be valid", where the one selector written names `out`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_selector_of_out_alone_waits_for_the_inputs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("own-validity");
    let file = write(&root, "audit.own_validity.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
