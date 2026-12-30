//! Structs, tuples and lists of a fixed length between nodes, by the record that
//! both targets give.

use super::*;

/// TYPE-5, TYPE-9, TIME-1, TIME-7, TIME-9, EXPR-7, CTRL-12: what a node reads of
/// each and gives, and what a graph reads of that. The test
/// `fixed_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn fixed_parts_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/composites.hgl"),
        include_str!("../../../tests/goldens/composites.txt"),
    );
}

/// FN-3, UNIT-2, UNIT-7, ERR-17: a struct of another module, a struct result that a
/// failing default ends early, two equal calls that are one node, and a struct
/// with a text, given on from node to node.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn composites_compile_in_the_other_places() {
    let types = "module types
export struct Named {
    name: str
    size: i64
}
export fn named(size: i64) -> Named {
    when { return Named(size: size, name: \"a\") }
}
";
    let source = "module m
use types as t
const fn step() -> i64 => 1 + 1
const fn offset(x: i64, by: i64 = step()) -> i64 => x + by
fn grown(x: i64) -> t::Named => t::named(offset(x))
fn size(n: t::Named) -> i64 { when all_valid(n) { return n.size * len(n.name) } }
fn both(x: i64) -> i64 => size(t::named(x)) + size(t::named(x)) + size(grown(x))
fn row(x: i64) -> list<tuple<i64, bool>, 2> { when { return [(x, true), (x + 1, false)] } }
fn picked(x: i64) -> i64 {
    let made = row(x)
    return made[1][0]
}
test runs {
    assert eval both([1, 2]) == [5, 8]
    assert eval picked([1, 2]) == [2, 3]
}
";
    let directory = scratch();
    let made = record(directory.path(), &[("types.hgl", types), ("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::runs\neval 14\ncell 0 5\ncell 1 8\nended\n\
         eval 15\ncell 0 2\ncell 1 3\nended\npassed\n"
    );
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}
