//! Check the hgraph driver's report of a failed FN-20 guard.

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-20: the error's "message is `expect` and the condition as
/// written", its grouping kept (EXPR-1), and the failure names the line
/// that states it: in a value
/// function, where it was raised, and in a node, the node, its phase and
/// the evaluation time hgraph gives it (ERR-4).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_false_line_is_reported_with_its_condition_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("expect-reported");
    let file = write(
        &root,
        "src/audit.expect_reported.hgl",
        concat!(
            "module audit.expect_reported\n",
            "\n",
            "errors { \"order.price\" }\n",
            "\n",
            "const fn ordered(x: i64) -> i64\n",
            "    expect (x > 0) raises \"order.price\"\n",
            "=> x\n",
            "\n",
            "const fn ordered_of(n: i64) -> i64 => ordered(n)\n",
            "\n",
            "fn clipped(price: f64) -> f64\n",
            "    expect price >= 0.0 raises \"order.price\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "\n",
            "test in_a_value_function {\n",
            "    assert ordered_of(0) == 0\n",
            "}\n",
            "\n",
            "test in_a_node {\n",
            "    assert eval clipped(price: [-1.0]) == [-1.0]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[..3],
        [
            "FAILED   executable  audit.expect_reported::in_a_value_function",
            &format!(
                "    {file}:18:5: order.price: expect (x > 0), raised at {file}:9, expect at {file}:6"
            ),
            "FAILED   executable  audit.expect_reported::in_a_node",
        ],
        "{stdout}"
    );
    // The node's identity is hgraph's.
    assert!(
        rows[3].starts_with(&format!(
            "    {file}:22:5: order.price: expect price >= 0.0 (in audit.expect_reported::clipped@"
        )) && rows[3].ends_with(&format!(
            ", evaluate, at 1970-01-01T00:00:00.000001), raised at {file}:22, expect at {file}:12"
        )),
        "{stdout}"
    );
}
