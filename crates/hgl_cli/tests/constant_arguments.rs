//! TYPE-24, FN-1 at the hgraph boundary, from an HGL program to its C++.

mod common;

use common::{argument, hgl, scratch, text, write};
use std::fs;

/// TYPE-24, conditions 3 and 5. Each side of BIG + BIG exceeds a block.
/// Check the value kept and a member read during evaluation, including
/// defaults. Two potentially failing arguments force EXPR-2 sequencing.
#[test]
fn constant_arguments_are_evaluated_and_kept_in_one_block() {
    let root = scratch("blocks");
    let source = root.join("src");
    write(
        &source,
        "blocks.hgl",
        &r#"module blocks
export const BIG: bytes = convert<bytes>("OCTETS")
fn node(x: i64, const data: bytes = BIG + BIG) -> bool {
    when modified(x) { return data.is_contiguous }
}
const fn takes(x: i64, const data: bytes = BIG + BIG) -> bool => data.is_contiguous
fn graph(x: i64) -> bool => node(x, BIG + BIG) && node(x)
fn lifted(x: i64) -> bool => takes(x, BIG + BIG) && takes(x)
const fn asks() -> bool => (BIG + BIG).is_contiguous
fn nested(const parts: list<bytes>, const seen: bool = asks()) -> bool {
    yield 1us: parts[0].is_contiguous && seen
}
export fn entry(const data: bytes, const seen: bool = (BIG + BIG).is_contiguous) -> bool {
    yield 1us: data.is_contiguous && seen
}

test configured {
    assert eval graph([1]) == [true]
    assert eval lifted([1]) == [true]
    assert eval node([1], BIG + BIG) == [true]
    assert eval takes([1]) == [true]
    assert eval entry(BIG + BIG) == [1us: true]
    assert eval nested([BIG + BIG]) == [1us: true]
}
"#
        .replace("OCTETS", &"a".repeat(5000)),
    );
    write(
        &source,
        "app.hgl",
        r#"application app
use blocks::{BIG, entry}
eval entry(BIG + BIG)
"#,
    );
    write(
        &source,
        "ordinary.hgl",
        r#"module ordinary
use blocks::{BIG}
const fn inspect(x: i64, data: bytes = BIG + BIG) -> bool => data.is_contiguous
fn node(x: i64, const data: bytes) -> bool {
    when modified(x) { return data.is_contiguous }
}
fn forwarded(x: i64, const own: bytes) -> bool => node(x, own + BIG)
fn plain(x: i64) -> bool => inspect(x, BIG + BIG)
const fn one() -> i64 => 1
fn numbers(const xs: list<i64>, const n: i64 = one()) -> i64 {
    yield 1us: xs[0] + n
}
test control {
    assert !(BIG + BIG).is_contiguous
    assert eval forwarded([1], BIG) == [false]
    assert eval plain([1]) == [false]
    assert eval inspect([1]) == [false]
    assert eval numbers([1]) == [1us: 2]
}
"#,
    );
    let out = root.join("out");
    let output = hgl(&["emit", &argument(&source), "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    for (module, bytes, bools, lists) in [
        ("mod-blocks", 5, 0, 0),
        ("test-mod-blocks", 3, 2, 1),
        ("mod-app", 1, 1, 0),
        ("mod-ordinary", 0, 0, 0),
        ("test-mod-ordinary", 0, 0, 0),
    ] {
        let unit = fs::read_to_string(out.join(format!("modules/{module}.cpp"))).unwrap();
        assert_eq!(
            unit.matches("constant_value<::hglrt::bytes>").count(),
            bytes,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<::hgraph::Bool>").count(),
            bools,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<::hglrt::list<::hglrt::bytes>>")
                .count(),
            lists,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<").count(),
            bytes + bools + lists,
            "{module}"
        );
    }
}
