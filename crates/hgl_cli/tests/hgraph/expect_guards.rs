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
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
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

/// ERR-16, TST-10: a prefix alone cannot match. Observe each FN-20
/// failure as data too, so two truncated codes cannot hide each other.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn error_codes_keep_every_byte_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("error-codes");
    let file = write(
        &root,
        "src/audit.error_codes.hgl",
        r#"module audit.error_codes
errors { "numeric.division_by_zero\u{0}x", "a\u{0}b", "a\u{0}é" }

test wrong {
    assert raises("numeric.division_by_zero\u{0}x") { 7 // 0 }
}

fn positive(x: i64) -> i64
    expect x > 0 raises "a\u{0}b"
{
    when { return x }
}
fn observed(x: i64) -> str? {
    let c = capture(positive, x)
    return c.error.code
}
test full_code { assert eval observed(x: [0]) == ["a\u{0}b"] }
test full { assert raises("a\u{0}b") { eval positive(x: [0]) } }

const fn checked(x: i64) -> result<i64, error>
    expect x > 0 raises "a\u{0}é"
=> ok(x)
const fn returned(x: i64) -> str? {
    let r = checked(x)
    # ERR-3: prove the failure before reading its code.
    if is_ok(r) { return null }
    return r.error.code
}
test result_code { assert returned(0) == "a\u{0}é" }

# ERR-16, ERR-4: a computed code needs no registry entry at runtime.
fn bad(x: str) -> i64 {
    when {
        let r: result<i64, error> = err(error(message: "bad", code: x))
        return r
    }
}
fn unlisted_code(x: str) -> str? {
    let c = capture(bad, x)
    return c.error.code
}
test unlisted { assert eval unlisted_code(x: ["private.x"]) == ["private.x"] }
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("FAILED   executable  audit.error_codes::wrong\n")
            && stdout.contains("the block raised numeric.division_by_zero")
            && stdout.contains(r"and `numeric.division_by_zero\u{0}x` was expected"),
        "{stdout}"
    );
    for name in ["full_code", "full", "result_code", "unlisted"] {
        assert!(
            stdout.contains(&format!("passed   executable  audit.error_codes::{name}\n")),
            "{stdout}"
        );
    }
}
