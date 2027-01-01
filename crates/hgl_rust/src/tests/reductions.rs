//! `reduce` as text (`graphs::reductions`). The driver's `generated::reductions` compiles
//! and runs programs of it.

use crate::tests::module;

/// A value function, a node and a graph to reduce by, and `source` after them.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!(
        "module m
const fn plus(a: i64, b: i64) -> i64 => a + b
fn joined(a: i64, b: i64) -> i64 {{ when valid(a, b) {{ return a + b }} }}
{source}"
    ))
}

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// RED-3, FN-6: a function of ordinary values is a call in the one node of the reduction.
#[test]
fn a_value_function_makes_no_graph() {
    let (text, said) = written(
        "fn summed(xs: dict<str, i64>) -> i64 => reduce(add_, xs)
fn named(xs: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(plus, xs, 0)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "impl ::hgl_engine::ReduceStep for Combine0 {",
            "{ let result = hgl_value_rules::add(lhs, rhs); result.map_err(",
            "wiring.reduce::<Combine0, _>(member0, ::std::option::Option::None)",
            "crate::plus(left, right)?",
            "wiring.reduce::<Combine0, _>(member0, ::std::option::Option::Some(member1))",
        ],
    );
    assert!(!text.contains("reduce_graph"), "{text}");
}

/// RED-9, FN-14: any other function is a graph, which a closure wires once, with what it
/// captures.
#[test]
fn a_node_or_a_graph_has_a_closure_for_its_step() {
    let (text, said) = written(
        "fn by_node(xs: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(joined, xs)
fn by_graph(xs: dict<str, i64>, more: i64) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + b + more, xs)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "wiring.reduce_graph(const { &::hgl_engine::NodeDesc { name: \"reduce\", at: crate::at(4) } }, member0, \
             ::std::option::Option::None, |wiring, member2, member3| {",
            "crate::joined(wiring, member2, member3)",
            "let member2 = wiring.outer(member2);",
            "anonymous0(wiring, member3, member4, member2)",
        ],
    );
}

/// RED-3, RED-5, RED-9: over a list of a fixed size each step is in the graph around, in
/// the form that the language text selects.
#[test]
fn a_fixed_list_is_folded_in_its_order() {
    let (text, said) = written(
        "fn tree(xs: list<i64, 3>) -> i64 => reduce(add_, xs)
fn tree_from(xs: list<i64, 3>, zero: i64) -> i64 => reduce(add_, xs, zero)
fn ordered(xs: list<i64, 3>) -> i64 => reduce(joined, xs, 0)
fn asked(xs: list<i64, 3>) -> i64 => reduce{associative: false}(add_, xs, 0)
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("wiring.reduce_fixed(").count(), 2, "{text}");
    let ordered = text.matches("wiring.reduce_fixed_ordered(").count();
    assert_eq!(ordered, 2, "{text}");
    holds(
        &text,
        &[
            "let member0: &[Wire<i64>; 3] = xs; ",
            "wiring.nullable(zero)",
            "let member1 = wiring.present(temp0);",
        ],
    );
}

/// RED-8: a null that is written out is given as one, over either collection.
#[test]
fn a_written_null_is_an_identity() {
    let (text, said) = written(
        "fn book(xs: dict<str, i64>) -> i64 => reduce(add_, xs, null)
fn listed(xs: list<i64, 2>) -> i64 => reduce(add_, xs, null)
",
    );
    assert_eq!(said, [""; 0]);
    let none = "wiring.replay(vec![(0, ::std::option::Option::<i64>::None)])";
    assert_eq!(text.matches(none).count(), 2, "{text}");
    assert_eq!(text.matches("wiring.present(").count(), 2, "{text}");
}

/// RED-6, RED-8, TYPE-14: a value that is written out is given as it is to the fold of a
/// dictionary, and to that of a list as a `V?` that is never null.
#[test]
fn a_written_value_is_an_identity() {
    let (text, said) = written(
        "fn book(xs: dict<str, i64>) -> i64 => reduce(add_, xs, 7)
fn rates(xs: dict<str, f64>) -> f64 => reduce(mul_, xs, 1.0)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "wiring.replay::<i64>(vec![(0, 7)])",
            "wiring.replay::<f64>(vec![(0, 1.0)])",
        ],
    );
    assert!(!text.contains("wiring.nullable("), "{text}");
    assert!(!text.contains("wiring.present("), "{text}");
    let (text, said) = written("fn listed(xs: list<i64, 2>) -> i64 => reduce(add_, xs, 7)\n");
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["wiring.replay::<i64>(vec![(0, 7)])", "wiring.nullable("],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_reductions_are_named() {
    let (_, said) = written(
        "struct Quote { bid: i64 }
fn best(a: Quote, b: Quote) -> Quote => if a.bid > b.bid { a } else { b }
fn quotes(xs: dict<str, Quote>) -> Quote => reduce{associative: true, commutative: true}(best, xs)
fn members(xs: set<i64>) -> i64 => reduce(add_, xs)
fn listed(xs: list<i64>) -> i64 => reduce(joined, xs, 0)
fn read(x: i64, book: dict<str, i64>) -> i64 { when { return x + len(book) } }
fn shared(xs: dict<str, i64>, book: dict<str, i64>) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + read(b, book), xs)
",
    );
    assert_eq!(
        said,
        [
            "6: a `reduce` over a connection of `dict<str, Quote>`",
            "7: a `reduce` over a set",
            "8: a `reduce` over a list that grows",
            "11: a `reduce` whose function reads a `dict<str, i64>` around it",
        ]
    );
}
