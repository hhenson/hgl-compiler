//! Structs, tuples and fixed lists as text (`composites`, `nodes::parts`,
//! `graphs::structs`). The driver's `generated::composites` compiles and runs a
//! program of them.

use hgl_analyser::{Scalar, Type};

use crate::composites::{Shape, member, together};
use crate::tests::{lowered, module};

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// TYPE-5: the parts have one form in a value, in an output and as connections.
#[test]
fn a_shape_has_a_type_for_each_use() {
    let nested = Shape::Members(vec![
        Shape::List(Box::new(Shape::Leaf("f64")), 2),
        Shape::Leaf("bool"),
    ]);
    let path = |text: &str| text.replace('@', "::hgl_engine::composite::");
    assert_eq!(nested.value(), path("@Both<@Row<f64, 2>, @Both<bool, ()>>"));
    assert_eq!(
        nested.places(),
        path("@Both<@Row<@Leaf<f64>, 2>, @Both<@Leaf<bool>, ()>>")
    );
    assert_eq!(
        nested.wires(),
        path("@Both<[Wire<f64>; 2], @Both<Wire<bool>, ()>>")
    );
    assert_eq!(nested.leaves(), [".first[0]", ".first[1]", ".rest.first"]);
    assert_eq!(member(2), ".rest.rest.first");
    assert_eq!(
        together(["a", "b"].map(String::from).into_iter()),
        path("@Both { first: a, rest: @Both { first: b, rest: () } }")
    );
}

/// TYPE-5: a type whose text would be too long or too deep has no shape. Here a
/// tuple holds the one below twice, at 40 depths.
#[test]
fn a_shape_has_a_limit() {
    lowered(&[("m.hgl", "module m\n")], |lowered| {
        let shape = |ty: &Type| Shape::of(lowered.program, ty);
        let mut ty = Type::Scalar(Scalar::I64);
        for _ in 0..40 {
            ty = Type::Tuple(vec![ty.clone(), ty]);
            // The last ones would not end without the limit.
            if shape(&ty).is_none() {
                break;
            }
        }
        assert_eq!(shape(&ty), None);
        let wide = |parts| Type::Tuple(vec![Type::Scalar(Scalar::I64); parts]);
        assert!(shape(&wide(60)).is_some());
        assert_eq!(shape(&wide(100)), None);
        assert_eq!(shape(&wide(0)), None);
    });
}

/// TIME-1, TIME-9, EXPR-2, TIME-7: a node has a link for each part it reads, and
/// gives a struct whole, evaluated in the order written.
#[test]
fn a_node_reads_and_gives_a_struct() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn mid(q: Quote) -> f64 { when all_valid(q) { return q.ask } }
fn quote(p: f64) -> Quote { when { return Quote(ask: p, bid: 1.0) } }
fn ask(p: f64) -> f64 {
    let q = quote(p)
    return q.ask
}
",
    );
    assert_eq!(said, [""; 0]);
    let both = "::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, \
                ::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, ()>>";
    holds(
        &text,
        &[
            "fn mid(wiring: &mut Wiring, q: ::hgl_engine::StructWire) -> Wire<f64> {",
            &format!("type In = (::hgl_engine::composite::Group<{both}>,);"),
            "::hgl_engine::composite::all_valid(&q)",
            "(q.rest.first.value().cloned()).ok_or_else(|| \
             ::hgl_engine::Fault::new(\"value.unset_read\", crate::at(6)))?",
            "first: whole.field_or_silent::<f64>(\"bid\", wiring), rest: ",
            "[q.first.node(), q.rest.first.node()]",
            "fn quote(wiring: &mut Wiring, p: Wire<f64>) -> ::hgl_engine::StructWire {",
            &format!("type Out = ::hgl_engine::composite::InPlace<{both}>;"),
            "let temp0 = wiring.parts(temp0);",
            "(\"bid\", temp0.first.into()), (\"ask\", temp0.rest.first.into()), ])",
            "temp0.publish(temp3, crate::at(7))?;",
            ".field_or_silent::<f64>(\"ask\", wiring)",
        ],
    );
    let written = text.find("let temp4: f64 = ").unwrap();
    assert!(written < text.find("let temp3: f64 = ").unwrap(), "{text}");
}

/// EXPR-7, CTRL-12, EXPR-3: a list is a connection for each element. A loop reads
/// each view, and an index is checked as the node runs.
#[test]
fn a_node_reads_a_list_and_a_tuple() {
    let (text, said) = module(
        "module m
fn total(xs: list<f64, 3>) -> f64 {
    when all_valid(xs) {
        var sum = 0.0
        for x in xs { sum += x }
        return sum
    }
}
fn nth(xs: list<f64, 3>, i: i64) -> f64 { when all_valid(xs) { return xs[i] } }
fn pair_of(x: f64) -> tuple<f64, bool> { when { return (x, x > 1.0) } }
fn big(x: f64) -> bool {
    let p = pair_of(x)
    return p[1]
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "fn total(wiring: &mut Wiring, xs: [Wire<f64>; 3]) -> Wire<f64> {",
            "let mut sum: f64 = 0.0_f64;",
            "for temp3 in xs {",
            "let x: f64 = (temp3.value().cloned())",
            "[xs[0].node(), xs[1].node(), xs[2].node()]",
            "::hgl_engine::composite::position(&xs, ",
            "\"value.index_out_of_range\"",
            "-> ::hgl_engine::composite::Both<Wire<f64>, \
             ::hgl_engine::composite::Both<Wire<bool>, ()>> {",
            "p.as_ref().rest.first",
        ],
    );
}

/// TYPE-9: an `atomic` is one connection of a plain value. A graph reads a part of
/// it through a node, and a node from the value itself.
#[test]
fn an_atomic_struct_is_one_value() {
    let (text, said) = module(
        "module m
struct Order {
    qty: f64
    price: f64
}
fn value(o: atomic<Order>) -> f64 => o.qty * o.price
fn price(o: atomic<Order>) -> f64 { when { return o.price } }
test t { eval value([Order(qty: 2.0, price: 3.0)]) }
",
    );
    assert_eq!(said, [""; 0]);
    let order = "::hgl_engine::composite::Both<f64, ::hgl_engine::composite::Both<f64, ()>>";
    holds(
        &text,
        &[
            &format!("fn value(wiring: &mut Wiring, o: Wire<{order}>) -> Wire<f64> {{"),
            "Some(whole) => out.write(whole.first.clone()),",
            "(\"part.rest.first\", (), (o,), [o.node()], ())",
            "(o.value().map(|temp3| temp3.rest.first.clone())).ok_or_else(",
            &format!(
                "wiring.replay::<{order}>(vec![(0, ::hgl_engine::composite::Both {{ first: 2.0, "
            ),
        ],
    );
}

/// FN-3, TYPE-5, TYPE-10. Forwarding a composite borrows its wires, while
/// a graph giving the composite back returns an owned value.
#[test]
fn graphs_borrow_composite_arguments() {
    let (text, said) = module(
        "module m
fn pick(a: list<i64, 1024>, b: list<i64, 1024>) -> i64 => a[0]
fn forward(xs: list<i64, 1024>) -> i64 => pick(xs, xs)
fn selected(rows: list<list<i64, 1024>, 1>) -> i64 => pick(rows[0], rows[0])
fn identity(pair: tuple<i64, bool>) -> tuple<i64, bool> => pair
fn make(x: i64, flag: bool) -> tuple<i64, bool> => identity((x, flag))
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &[
            "xs: &[Wire<i64>; 1024]",
            "crate::pick(wiring, xs, xs)",
            "pair: &::hgl_engine::composite::Both<",
            "    *pair\n",
            "let temp0 = &rows[0];",
            "let temp1 = &rows[0];",
            "crate::pick(wiring, temp0, temp1)",
            "::hgl_engine::composite::stored(",
            "crate::identity(wiring, temp",
        ],
    );
}

/// FN-3, RUN-4, CTRL-1, CTRL-10. The array leaving a nested scope
/// must survive it without occupying the caller's stack.
#[test]
fn choices_and_blocks_store_composite_arguments() {
    let (text, said) = module(
        "module m
fn pick(a: list<i64, 1024>, b: list<i64, 1024>) -> i64 => a[0]
fn choose(a: list<i64, 1024>, b: list<i64, 1024>, const flag: bool) -> i64 =>
    pick(if flag { a } else { b }, { let saved = b
        saved })
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &[
            "let temp0 = &*if flag {",
            "let temp1 = &*{",
            "::hgl_engine::composite::stored(|| *a)",
            "let saved = ::hgl_engine::composite::stored(|| *b);",
            "::hgl_engine::composite::stored(|| *saved.as_ref())",
            "crate::pick(wiring, temp0, temp1)",
        ],
    );
}

/// CEVAL-1, TYPE-16: the trace of a list is one of each element, and a delta gives
/// those that it updates.
#[test]
fn a_trace_of_a_list_is_split_by_its_elements() {
    let (text, said) = module(
        "module m
fn second(xs: list<f64, 2>) -> f64 => xs[1]
test t { eval second([[1.0, 2.0], delta<list<f64, 2>>(updated: {1: 5.0})]) }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "[wiring.replay::<f64>(vec![(0, 1.0)]), \
             wiring.replay::<f64>(vec![(0, 2.0), (1, 5.0)])]",
            "crate::second(wiring, &input0)",
            "xs[1]",
        ],
    );
}

/// TIME-7, END-11. A write and a clear address one field, and
/// forwarding an input carries only its changes.
#[test]
fn a_node_edits_one_part_and_forwards_an_input() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn half(p: f64) -> Quote {
    inject out
    when {
        out.bid = p
        if out.bid > 0.0 { invalidate(out.ask) }
    }
}
fn passed(q: Quote) -> Quote { when all_valid(q) { return q } }
fn mixed(p: tuple<Quote, i64>) -> i64 { when all_valid(p) { return p[1] } }
",
    );
    assert_eq!(said, ["14: the type `tuple<Quote, i64>` of the input `p`",]);
    holds(
        &text,
        &[
            "temp0.edit_parts::<2>",
            "temp4.first = temp3;",
            "temp0.parts().first.value()",
            "temp4.rest.first = temp3;",
            "temp0.clear(temp4)",
            "::forwarded(&q)",
        ],
    );
}

/// TYPE-5, TYPE-10: a fixed list has one form in a result and another in a local, and
/// the second is made the first where it is published.
#[test]
fn a_fixed_list_in_a_local_is_an_ordinary_list() {
    let (text, said) = module(
        "module m
fn last(x: f64) -> f64 {
    when {
        let xs: list<f64, 2> = [x, x]
        return xs[1]
    }
}
fn made(x: f64) -> list<f64, 2> { when { return [x, x] } }
fn kept(x: f64) -> list<f64, 2> {
    when {
        let xs: list<f64, 2> = [x, x]
        return xs
    }
}
fn held(xs: atomic<list<f64, 2>>) -> f64 { when { return xs[0] } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let xs: ::std::vec::Vec<f64> = ::std::vec::Vec::<f64>::from([",
            "::hgl_engine::composite::Row([temp3, temp4]) }",
            "::given(::hgl_engine::composite::row::<f64, 2>(&xs))",
            "xs.value().map(|temp3| temp3.0.to_vec())",
        ],
    );
}

/// TIME-1, TIME-7. Read the value written earlier in the evaluation.
#[test]
fn a_composite_output_can_be_read_whole() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn again(p: f64) -> Quote {
    inject out
    when {
        out = Quote(bid: p, ask: p)
        return out
    }
}
fn count(xs: atomic<list<f64, 3>>) -> i64 { when { return len(xs) } }
fn copied(q: Quote) -> Quote {
    when all_valid(q) {
        var saved = q
        return saved
    }
}
",
    );
    assert_eq!(said, ["13: `Pass::Entries` in a call of `len`",]);
    holds(&text, &["::read(&temp0.parts())", "::read(&q)"]);
}

/// TST-7, TYPE-16. Dense rows retain time order around a sparse update.
#[test]
fn a_wide_trace_keeps_unnamed_positions() {
    let row = (0..512)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let rows = vec![format!("[{row}]"); 100].join(",");
    let (text, said) = module(&format!(
        "module m
fn second(xs: list<i64, 512>) -> i64 => xs[1]
test t {{ eval second([{rows}, delta<list<i64, 512>>(updated: {{1: 900}})]) }}
"
    ));
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &["(99, 0)])", "(99, 1), (100, 900)])", "(99, 511)])"],
    );
}

/// TST-4, TST-5, TYPE-16c. A null omits an update. An explicitly present
/// child with an empty delta cannot be represented by leaf updates alone.
#[test]
fn an_empty_child_update_cannot_match_an_omitted_child() {
    let (text, said) = module(
        "module m
struct Quote { bid: i64 }
struct Book {
    main: Quote
    depth: i64
}
fn book(x: Book) -> Book => x
test null_field_case { assert eval book([delta<Book>(depth: 2)]) == [delta<Book>(main: null, depth: 2)] }
test empty_child_case { assert eval book([delta<Book>(depth: 2)]) == [delta<Book>(main: delta<Quote>(), depth: 2)] }
",
    );
    assert_eq!(said, ["9: an empty nested delta in a trace expectation"]);
    holds(
        &text,
        &["fn null_field_case(", "Moved::Kept", "Moved::Given(2)"],
    );
    assert!(!text.contains("fn empty_child_case("));
}

/// TYPE-9, TYPE-14, TIME-7, TIME-9, ERR-12: a nullable struct has a leaf for its null, in a
/// node, from a branch and in a trace.
#[test]
fn a_nullable_struct_has_a_leaf_for_its_null() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn same(quote: Quote?) -> Quote? { when { return quote } }
fn taken(quote: Quote) -> Quote? { when { return quote } }
fn made(bid: f64, on: bool) -> Quote? {
    when {
        if !on { return null }
        if bid < 0.0 { return delta<Quote>(bid: bid) }
        return Quote(bid: bid, ask: bid)
    }
}
fn spread(quote: Quote?) -> f64 {
    when all_valid(quote) {
        if quote == null { return 0.0 } else { return quote.ask - quote.bid }
    }
}
fn either(on: bool, quote: Quote?) -> Quote? => if on { quote } else { null }
test records { eval same([Quote(bid: 1.0, ask: 2.0), null, delta<Quote?>(value: delta<Quote>(bid: 3.0))]) }
",
    );
    assert_eq!(said, [""; 0]);
    let places = "::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, \
                  ::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<f64>, ()>>";
    let parts = [
        format!(
            "type Out = ::hgl_engine::composite::InPlace<::hgl_engine::composite::OrNull<{places}>>;"
        ),
        format!(
            "type In = (::hgl_engine::composite::Group<::hgl_engine::composite::OrNull<{places}>>,);"
        ),
        "first: whole.null_or_silent(wiring), rest: ".into(),
        "[quote.first.node(), quote.rest.first.node(), quote.rest.rest.first.node()]".into(),
        "temp0.edit_parts::<3>(temp2)".into(),
        "::hgl_engine::composite::forwarded_or_null::<".into(),
        "::hgl_engine::composite::present_forwarded::<".into(),
        "::hgl_engine::composite::given_or_null::<".into(),
        "::hgl_engine::composite::present::<".into(),
        "::hgl_engine::composite::all_valid_or_null(&quote)".into(),
        "::hgl_engine::composite::is_null(&quote)".into(),
        "quote.rest.rest.first.value().cloned()".into(),
        ".with_null(temp0.first)".into(),
        "wiring.replay(vec![(0, true)])".into(),
        format!("wiring.replay_parts::<::hgl_engine::composite::OrNull<{places}>>(vec![(0, "),
        format!("(1, ::hgl_engine::composite::null::<{places}>())"),
        "::hgl_engine::composite::PartsOrNull<".into(),
    ];
    for part in parts {
        assert!(text.contains(&part), "no `{part}` in\n{text}");
    }
}

/// TYPE-9: the null of a nullable counts as a leaf of its own, so a struct with as many as
/// the engine takes has a connection, and its nullable has none.
#[test]
fn a_nullable_struct_has_room_for_its_null() {
    let mut source = "module m\nstruct S0 {\n    a: i64\n    b: i64\n}\n".to_owned();
    for level in 1..10 {
        let below = level - 1;
        source.push_str(&format!(
            "struct S{level} {{\n    a: S{below}\n    b: S{below}\n}}\n"
        ));
    }
    source.push_str("fn whole(s: S9) -> bool { when { return valid(s) } }\n");
    source.push_str("fn half(s: S8?) -> bool { when all_valid(s) { return s == null } }\n");
    source.push_str("fn full(s: S9?) -> bool { when all_valid(s) { return s == null } }\n");
    let (_, said) = module(&source);
    assert_eq!(said, ["44: the type `S9?` of the input `s`"]);
}
