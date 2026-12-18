//! The hgraph target against FN-20's `expect` lines, which it writes no
//! guard for yet (#1332): it declines a declaration that has one, so no
//! line is left unchecked.

use super::emit;

/// FN-20: a value function, a node, a graph and each instance of a
/// generic function with a line are declined, and so is a test that
/// reaches one (TST-14). A test that reaches none is written.
#[test]
fn a_declaration_with_an_expect_line_is_declined() {
    let emitted = emit(&[(
        "demo.expects.hgl",
        concat!(
            "module demo.expects\n",
            "errors { \"order.floor\" }\n",
            "const fn rounded{places: i64 = 2}(value: i64) -> i64\n",
            "    expect places >= 0 raises \"numeric.out_of_range\"\n",
            "=> value\n",
            "fn floored(price: f64, floor: f64) -> f64\n",
            "    expect floor >= 0.0 raises \"order.floor\"\n",
            "{\n",
            "    when modified(price) { return price }\n",
            "}\n",
            "fn wired(price: f64, const n: i64) -> f64\n",
            "    expect n > 0 raises \"order.floor\"\n",
            "=> floored(price, 1.0)\n",
            "const fn same<T>(value: T) -> T\n",
            "    requires T in {i64, f64}\n",
            "    expect value == value raises \"order.floor\"\n",
            "=> value\n",
            "const fn plain(value: i64) -> i64 => value + 1\n",
            "test written {\n",
            "    assert plain(1) == 2\n",
            "}\n",
            "test reaches_a_line {\n",
            "    assert rounded(1) == 1\n",
            "}\n",
            "test reaches_an_instance {\n",
            "    assert same(1) == 1\n",
            "}\n",
        ),
    )]);
    let declined = |line: usize| {
        format!(
            "demo.expects.hgl:{line}:5 the hgraph target does not write a declaration with an \
             `expect` line yet"
        )
    };
    assert_eq!(
        emitted.reported,
        [declined(4), declined(7), declined(12), declined(16)]
    );
    assert_eq!(emitted.blocked("written"), None);
    assert_eq!(
        emitted.blocked("reaches_a_line").as_deref(),
        Some(declined(4).as_str())
    );
    assert_eq!(
        emitted.blocked("reaches_an_instance").as_deref(),
        Some(declined(16).as_str())
    );
}
