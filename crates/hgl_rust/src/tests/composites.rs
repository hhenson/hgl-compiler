//! Structs, tuples and fixed lists as text (`composites`, `nodes::parts`,
//! `graphs::structs`). The driver's `generated::composites` compiles and runs a
//! program of them.

use hgl_analyser::{Scalar, Type};

use crate::composites::{Shape, member, together};
use crate::tests::traces::in_order;
use crate::tests::{lowered, module, written};

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// TIME-1. A node checks the whole dictionary before counting or looking up
/// a key. A loop reads the entries themselves.
#[test]
fn a_dictionary_read_checks_each_composite_entry() {
    let source = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/validity/demo.dictionary_whole_reads.hgl"
    );
    let (output, said) = written(&[("demo.dictionary_whole_reads.hgl", source)]);
    assert!(said.is_empty(), "{said:?}");
    let module = output
        .files
        .iter()
        .find(|file| file.text.contains("fn contains_a("))
        .unwrap();
    assert_eq!(
        module.text.matches("(d.whole_value()).ok_or_else(").count(),
        3
    );
    holds(
        &module.text,
        &[
            "i64::try_from((d.whole_value()).ok_or_else(",
            "let temp3 = (d.whole_value()).ok_or_else(",
            "temp3.has(&temp4)",
            "?.valid_keys().collect::<",
            "((d.wholes()).ok_or_else(",
        ],
    );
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

/// TYPE-9, TYPE-10: an `atomic` has the engine's form where there is one, and else that of
/// value code. A part of either is read of the one value.
#[test]
fn an_atomic_struct_can_hold_lists() {
    let (text, said) = module(
        "module m
struct Level { price: i64 }
struct Book { levels: list<Level, 2> }
struct Sizes { levels: list<i64> }
struct Node { next: Node? }
fn price(book: atomic<Book>) -> i64 { when { return book.levels[1].price } }
fn size(sizes: atomic<Sizes>) -> i64 { when { return sizes.levels[1] } }
fn whole(sizes: atomic<Sizes>) -> atomic<Sizes> { when { return sizes } }
fn first(book: atomic<Book>) -> i64 => book.levels[0].price
fn endless(node: atomic<Node>) -> i64 { when { return 1 } }
test t { assert eval whole([Sizes(levels: [7, 8])]) == [Sizes(levels: [7, 8])] }
",
    );
    assert_eq!(
        said,
        [
            "5: the field `next: Node?` of the struct `Node`",
            "10: the type `atomic<Node>` of the input `node`",
        ]
    );
    let row = "::hgl_engine::composite::Both<::hgl_engine::composite::Row<\
               ::hgl_engine::composite::Both<i64, ()>, 2>, ()>";
    let vec = "::hgl_engine::composite::Both<::std::vec::Vec<i64>, ()>";
    holds(
        &text,
        &[
            &format!("book: Wire<{row}>"),
            &format!("sizes: Wire<{vec}>"),
            "let temp5: usize = (::hgl_engine::composite::place_of(temp3.first.0.len(), 1_i64))",
            "temp3.first.0[temp5].first.clone()",
            "Some(whole) => out.write(whole.first.clone()),",
            "Some(whole) => out.write(::hgl_engine::composite::InPlace::of(whole.0[0].clone())),",
            &format!("wiring.replay::<{vec}>(vec![(0, "),
            &format!("::hgl_engine::composite::AtomicRecord<{vec}, Entry"),
            "::hgl_engine::composite::AtomicRecord::new(",
        ],
    );
}

/// TYPE-9, TYPE-10, EXPR-7: a graph reads a list out of an `atomic` that value code's form
/// holds, a fixed one in the form of its own connection, and a literal index of one that
/// grows is looked up at each publication. A set and a dictionary have a trace and a record.
#[test]
fn a_graph_reads_the_lists_of_an_atomic_struct() {
    let (text, said) = module(
        "module m
struct Mixed {
    fixed: list<i64, 2>
    growing: list<i64>
    tags: set<str>
    sizes: dict<str, i64>
}
fn first(m: atomic<Mixed>) -> i64 => m.fixed[0]
fn last(m: atomic<Mixed>) -> i64 => m.growing[-1]
fn same(m: atomic<Mixed>) -> atomic<Mixed> => m
test t { assert eval same([Mixed(fixed: [1, 2], growing: [], tags: {\"a\",}, sizes: {\"b\": 3})]) == [Mixed(fixed: [1, 2], growing: [], tags: {\"a\",}, sizes: {\"b\": 3})] }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "out.write(::hgl_engine::composite::engine::<::hgl_engine::composite::Row<i64, 2>, \
             ::std::vec::Vec<i64>>(whole.first.clone()))",
            "::hgl_engine::composite::place_of(whole.len(), -1)",
            "\"value.index_out_of_range\"",
            "::hgl_engine::collections::set(::std::vec![",
            "::hgl_engine::collections::dict(::std::vec![(",
            "Kind::Set",
            "Kind::Dict",
        ],
    );
}

/// EXPR-7, TYPE-9: an element of an `atomic` list has the type that the list names, so one
/// with parts is a connection for each of them, in either form of the whole.
#[test]
fn an_element_of_an_atomic_list_has_its_own_parts() {
    let (text, said) = module(
        "module m
struct Level { price: i64 }
struct Grid { cells: list<list<i64, 2>, 2> }
fn first(xs: atomic<list<Level>>) -> Level => xs[0]
fn price(xs: atomic<list<Level, 2>>) -> i64 => xs[1].price
fn cell(grid: atomic<Grid>) -> i64 => grid.cells[1][0]
fn pair(xs: atomic<list<list<i64, 2>>>) -> list<i64, 2> => xs[0]
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "type Out = ::hgl_engine::composite::InPlace<\
             ::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<i64>, ()>>;",
            "let parts = wiring.parts(part); ::hgl_engine::StructWire::new(",
            "[(\"price\", parts.first.into()), ])",
            "out.write(::hgl_engine::composite::InPlace::of(whole.0[1].clone()))",
            "let parts = wiring.parts(part); parts }",
            "::hgl_engine::composite::InPlace::of(::hgl_engine::composite::engine::<\
             ::hgl_engine::composite::Row<i64, 2>, ::std::vec::Vec<i64>>({ let nth = ",
        ],
    );
}

/// TIME-7, EXPR-2: the indices on the way to a nullable part of an output and its parent
/// each have a name of their own, however long the way is.
#[test]
fn a_long_way_to_a_nullable_part_keeps_its_indices() {
    let ty = (0..40).fold("i64?".to_owned(), |ty, _| format!("list<{ty}, 1>"));
    let way = "[0]".repeat(40);
    let (text, said) = module(&format!(
        "module m
fn deep(x: i64) -> {ty} {{
    inject out
    when {{
        out{way} = x
        if valid(out{way}) {{ out{way} = out{way} }}
    }}
}}
"
    ));
    assert_eq!(said, [""; 0]);
    assert!(text.contains("let temp100 = "), "{text}");
    assert!(text.contains("temp100[temp44])"), "{text}");
    assert!(!text.contains("temp100[temp100]"), "{text}");
}

/// EXPR-2, TYPE-16g: the change of a nullable field that is a null only once it is evaluated
/// is no update, and the key of an entry is evaluated once for a nullable part of it.
#[test]
fn a_nullable_field_evaluates_what_it_is_given_once() {
    let (text, said) = module(
        "module m
struct Noted {
    bid: i64
    note: str?
}
fn named(book: dict<i64, Noted>, key: i64) -> str? {
    when {
        var at = key
        return book[{
            at += 1
            at
        }].note
    }
}
fn quiet(x: i64) -> Noted { when { return delta<Noted>(bid: x, note: null) } }
",
    );
    assert_eq!(said, [""; 0]);
    // TIME-1: no guard admits the read, so it does not ask the parent.
    let (_, read) = text.split_once("book.parts(").unwrap();
    assert!(read.contains(").rest.first.value().cloned()"), "{text}");
    assert!(!text.contains("::optional("), "{text}");
    assert_eq!(text.matches("book.parts(").count(), 1, "{text}");
    let (text, said) = module(
        "module m
struct Noted {
    bid: i64
    note: str?
}
fn given(x: i64, note: str?) -> Noted { when { return delta<Noted>(bid: x, note: note) } }
fn counted(x: i64) -> Noted {
    state seen: i64 = 0
    when {
        return delta<Noted>(bid: x, note: {
            seen += 1
            null
        })
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    let part = "::hgl_engine::composite::Moved::<\
                ::std::option::Option<::hgl_engine::types::Str>>::from(";
    assert_eq!(text.matches(part).count(), 2, "{text}");
    assert!(text.contains(".map(|temp3| Some(temp3))"), "{text}");
}

/// TIME-1, TIME-9, ERR-14, GEN-7: a nullable element at an index known as the node runs asks
/// its parent only under `all_valid` of that.
#[test]
fn only_a_guard_makes_a_null_of_an_unset_element() {
    let (text, said) = module(
        "module m
fn guarded(xs: list<i64?, 2>, i: i64) -> bool {
    when all_valid(xs) && valid(i) { return xs[i] == null }
}
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("::optional(").count(), 1, "{text}");
    let (text, said) = module(
        "module m
fn plain(xs: list<i64?, 2>, i: i64) -> bool { when { return xs[i] == null } }
fn is_null<T>(xs: list<T, 2>, i: i64) -> bool { when { return xs[i] == null } }
fn generic(xs: list<i64?, 2>, i: i64) -> bool => is_null(xs, i)
",
    );
    assert_eq!(said, [""; 0]);
    assert!(!text.contains("::optional("), "{text}");
    assert!(text.contains(".value().cloned()"), "{text}");
}

/// TIME-1b, ERR-14, GEN-7: a row at an index known as the node runs is read whole by its own
/// parts, and no guard of its parent is asked for.
#[test]
fn a_generic_node_reads_a_whole_row() {
    let (text, said) = module(
        "module m
struct Row<T> {
    bid: i64
    note: T
}
fn whole<T>(rows: list<Row<T>, 2>, i: i64) -> T {
    when {
        var row = rows[i]
        return row.note
    }
}
fn noted(rows: list<Row<i64?>, 2>, i: i64) -> i64? => whole(rows, i)
",
    );
    assert_eq!(said, [""; 0]);
    assert!(text.contains("::read(&"), "{text}");
    assert!(text.contains("value.unset_read"), "{text}");
    assert!(!text.contains("::optional("), "{text}");
}

/// TYPE-16g: an `i64?` given to a nullable field of a change is written. Its null is no update.
#[test]
fn a_nullable_field_takes_a_value_that_can_be_null() {
    let (text, said) = module(
        "module m
struct Row { count: i64? }
fn counted(x: i64?) -> Row { when { return delta<Row>(count: x) } }
",
    );
    assert_eq!(said, [""; 0]);
    let part = "::hgl_engine::composite::Moved::<::std::option::Option<i64>>::from(";
    assert_eq!(text.matches(part).count(), 1, "{text}");
    assert!(text.contains(".map(|temp3| Some(temp3))"), "{text}");
}

/// TIME-1, TIME-9, TYPE-10: the read of a nullable part asks its parent, and value code is
/// given a whole with its lists as any list.
#[test]
fn a_node_reads_a_struct_with_lists_in_the_form_of_value_code() {
    let (text, said) = module(
        "module m
struct Book {
    note: str?
    levels: list<i64, 2>
}
const fn total(book: Book) -> i64 => book.levels[0] + book.levels[1]
fn note(book: Book) -> str? { when all_valid(book) { return book.note } }
fn sum(book: Book) -> i64 {
    when all_valid(book) {
        var held = book
        return total(held)
    }
}
fn kept(x: i64) -> Book {
    when {
        let made = Book(note: null, levels: [x, x])
        return made
    }
}
fn lifted(book: Book) -> i64 => total(book)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "{ let temp100 = book; ::hgl_engine::composite::optional(&temp100, temp100.first) }",
            "let mut held: ::hgl_engine::composite::Both<::std::option::Option<\
             ::hgl_engine::types::Str>, ::hgl_engine::composite::Both<::std::vec::Vec<i64>, \
             ()>> = ::hgl_engine::composite::ordinary::<",
            "::given(::hgl_engine::composite::engine::<",
            ".map(::hgl_engine::composite::ordinary::<",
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
    assert_eq!(said, [""; 0]);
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

/// TYPE-9, TYPE-10, TYPE-14: a struct that holds a list has another form in value code, and so
/// has its nullable, which is read and given whole. A nullable field is null where the quote
/// has none (TIME-9).
#[test]
fn a_nullable_struct_can_hold_a_list_and_a_nullable() {
    let source = include_str!("../../../hgl_rust_driver/tests/goldens/book.hgl");
    let (text, said) = module(source);
    assert_eq!(said, [""; 0]);
    let parts = [
        "::hgl_engine::composite::engine::<::std::option::Option<::hgl_engine::composite::Both<\
         ::hgl_engine::composite::Row<i64, 2>, ",
        "::hgl_engine::composite::ordinary::<::std::option::Option<::hgl_engine::composite::Both<\
         ::hgl_engine::composite::Row<i64, 2>, ",
        "let temp100 = book.rest; ::hgl_engine::composite::optional(&temp100, temp100.rest.first)",
    ];
    for part in parts {
        assert!(text.contains(part), "no `{part}` in\n{text}");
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

/// TST-5, TYPE-16i: only the leaf that a trace takes away is replayed by what becomes of it.
/// A loss inside a part is not compared, as the cell does not say what else that part holds.
#[test]
fn a_trace_takes_a_part_away() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
struct Book { main: Quote }
fn same(q: Quote) -> Quote => q
fn book(b: Book) -> Book => b
test parts {
    assert eval same([Quote(bid: 1, ask: 2), delta<Quote>(removed: {\"ask\",})])
        == [Quote(bid: 1, ask: 2), delta<Quote>(removed: {\"ask\",})]
}
test inside { eval book([delta<Book>(removed: {\"main\",})]) }
test compared { assert eval book([]) == [delta<Book>(main: delta<Quote>(removed: {\"ask\",}))] }
",
    );
    assert_eq!(
        said,
        ["14: a loss inside a part that has parts itself in a trace expectation"]
    );
    holds(
        &text,
        &[
            "wiring.replay::<i64>(vec![(0, 1)])",
            "wiring.replay_moves::<i64>(vec![(0, ::hgl_engine::composite::Moved::Given(2)), \
             (1, ::hgl_engine::composite::Moved::Lost)])",
            "PartsRecord::delta(::hgl_engine::composite::Both { first: \
             ::hgl_engine::composite::Moved::Kept, rest: ::hgl_engine::composite::Both { first: \
             ::hgl_engine::composite::Moved::Lost, rest: () } })",
            "wiring.replay_moves::<i64>(vec![(0, ::hgl_engine::composite::Moved::Lost)])",
        ],
    );
}

/// END-3, ERR-14, ERR-15, TYPE-16g: what an input published is read where it published
/// something. A place that takes a `T?` or a `result` is told where it did not.
#[test]
fn a_node_reads_what_an_input_published() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn scalar(x: i64) -> i64 { when { return delta_value(x) } }
fn noted(x: i64?) -> i64? { when { return delta_value(x).value } }
fn quoted(q: Quote) -> Quote { when { return delta_value(q) } }
fn lost(xs: list<i64, 2>) -> bool {
    when modified(xs) { return delta_value(xs).removed == {1,} }
}
fn maybe(x: i64, t: i64) -> i64 {
    when modified(t) && valid(x) {
        let got: i64? = delta_value(x)
        if got == null { return 0 }
        return got
    }
}
fn checked(x: i64, t: i64) -> bool {
    when modified(t) && valid(x) {
        let got: result<i64, error> = delta_value(x)
        return is_ok(got)
    }
}
fn heard(t: i64, x: i64?) -> bool {
    when modified(t) && valid(x) {
        let got: result<delta<i64?>, error> = delta_value(x)
        return is_ok(got)
    }
}
fn kept(q: Quote, t: i64) -> bool {
    when modified(t) && valid(q) {
        let got: result<delta<Quote>, error> = delta_value(q)
        return is_ok(got)
    }
}
fn passed(r: result<i64, error>) -> result<i64, error> { when { return delta_value(r) } }
fn raised(e: error) -> error { when { return delta_value(e) } }
fn opened(r: result<i64, error>) -> i64? {
    when modified(r) {
        let v: i64? = delta_value(r)
        return v
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    let quote = "::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<i64>, \
                 ::hgl_engine::composite::Both<::hgl_engine::composite::Leaf<i64>, ()>>";
    holds(
        &text,
        &[
            "(if x.modified() { Some((x.value().copied()).ok_or_else(",
            "else { None })).ok_or_else(|| ::hgl_engine::Fault::new(\"value.unset_read\", ",
            &format!("(::hgl_engine::composite::delta::<{quote}>(&q)).ok_or_else("),
            "::hgl_engine::composite::lost::<",
            "let got: ::std::option::Option<i64> = (if x.modified() {",
            "::hgl_engine::Outcome::from(((if x.modified() {",
            "let got: ::hgl_engine::Outcome<::std::option::Option<i64>> = ",
            &format!(
                "let got: ::hgl_engine::Outcome<<{quote} as ::hgl_engine::composite::EntryParts>\
                 ::Change> = ::hgl_engine::Outcome::from("
            ),
            "(if r.modified() { Some((r.value().cloned()).ok_or_else(",
            "(if e.modified() { Some((e.value().cloned()).ok_or_else(",
            // ERR-15. The result that was published is taken apart, a failure as null.
            "let v: ::std::option::Option<i64> = (((if r.modified() {",
            ").or_null()",
        ],
    );
}

/// TYPE-14, TYPE-16g, ERR-14, ERR-15: a null, no change and a published null are told apart
/// where each is given for another.
#[test]
fn a_null_is_no_published_null() {
    let (text, said) = module(
        "module m
const fn outer(count: i64?) -> delta<i64?>? => count
const fn told(count: i64?) -> delta<i64?> => delta<i64?>(value: count)
const fn within(count: i64?) -> delta<i64?>? => told(count)
const fn fixed() -> delta<i64?>? => 7
fn kept(x: i64?) -> bool {
    when {
        let got: result<delta<i64?>, error> = delta_value(x)
        let d: delta<i64?>? = got
        return d == null
    }
}
fn opened(r: result<i64, error>) -> i64? {
    when {
        let v: i64? = delta_value(r)
        return v
    }
}
fn wider(x: i64) -> bool {
    when {
        let got: result<i64?, error> = delta_value(x)
        return is_ok(got)
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    let change = "::std::option::Option<::std::option::Option<i64>>";
    holds(
        &text,
        &[
            ".map(|temp3| Some(temp3))",
            "Some(Some(7_i64))",
            &format!("let d: {change} = (got.clone()).or_null();"),
            "let got: ::hgl_engine::Outcome<::std::option::Option<i64>> = \
             ::hgl_engine::Outcome::from(((if x.modified() {",
            "else { None }).map(|temp3| Some(temp3))).ok_or_else(",
        ],
    );
    assert!(!text.contains(".flatten()"), "{text}");
}

/// OPS-2, TYPE-16g: a `T?` beside a `delta<T?>?` is compared as one, on either side.
#[test]
fn a_nullable_is_compared_with_a_change_as_one() {
    let (text, said) = module(
        "module m
const fn same(d: delta<i64?>?, c: i64?) -> bool => d == c
const fn turned(d: delta<i64?>?, c: i64?) -> bool => c != d
const fn plain(c: i64, d: delta<i64?>?) -> bool => c == d
",
    );
    assert_eq!(said, [""; 0]);
    let change = "::std::option::Option<::std::option::Option<i64>>";
    let widened = "(c).map(|temp3| Some(temp3))";
    holds(
        &text,
        &[
            &format!("let temp3: {change} = d; let temp4: {change} = {widened}; "),
            &format!("let temp3: {change} = {widened}; let temp4: {change} = d; !("),
            &format!("let temp3: {change} = Some(Some(c)); let temp4: {change} = d; "),
        ],
    );
}

/// TYPE-16d, TYPE-16f, EXPR-2: the values of a change are evaluated in the order written, and
/// then its positions are looked up. Null in a field that `removed` names is no update.
#[test]
fn a_node_writes_a_change_with_computed_positions() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn placed(slot: i64, x: i64) -> list<i64, 2> {
    when { return delta<list<i64, 2>>(removed: {slot,}, updated: {slot + 1: x}) }
}
fn cut(name: str, x: i64?) -> Quote {
    when { return delta<Quote>(removed: {name,}, bid: x) }
}
fn voided(slot: i64) -> list<i64?, 2> {
    when { return delta<list<i64?, 2>>(updated: {slot: delta<i64?>()}) }
}
fn held(x: i64) -> tuple<i64, i64> {
    when {
        let change = delta<tuple<i64, i64>>(updated: (x, null), removed: {1,})
        return change
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    in_order(
        &text,
        &[
            "let temp3: ::hgl_engine::collections::Members<i64> = ",
            "let temp6: i64 = ",
            "let mut temp2 = <",
            "temp2.0[(::hgl_engine::composite::slot(2, temp6)).ok_or_else(",
            "for temp6 in temp3.iter() { let temp6: usize = (::hgl_engine::composite::slot(2, *temp6))",
            "::take_part(&mut temp2, temp6); } temp2 }",
            "([\"bid\", \"ask\"].iter().position(|temp5| *temp5 == &**temp6)).ok_or_else(",
            "\"value.no_field\"",
            "<::std::option::Option<i64> as ::std::default::Default>::default()",
            "let change: <",
        ],
    );
}

/// TYPE-16f, END-3: a change that is not written where it stands does not fail there, so a
/// computed position is refused in it, and so in a change that lies in another one.
#[test]
fn every_other_form_of_a_delta_is_named() {
    let (_, mut said) = module(
        "module m
struct Inner { a: i64 }
struct Outer {
    inner: Inner
    b: i64
}
fn kept(slot: i64) -> list<i64, 2> {
    when {
        let change = delta<list<i64, 2>>(removed: {slot,})
        return change
    }
}
fn deep(o: Outer) -> i64 {
    when {
        let change = delta_value(o)
        return 1
    }
}
struct Quote { bid: i64 }
const fn left(name: str) -> set<str> =>
    delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(removed: {name,})}, removed: {\"b\",}).removed
fn inside(name: str) -> Outer {
    when { return delta<Outer>(inner: delta<Inner>(removed: {name,}), b: 1) }
}
struct Priced {
    id: i64
    prices: rolling_window<f64, 3>
}
fn again(p: Priced) -> Priced { when { return delta_value(p) } }
",
    );
    // A value function and a node are not written in the order of the text.
    said.sort();
    assert_eq!(
        said,
        [
            "15: the local type `delta<Outer>`",
            "21: a computed position in a change that is not written at once",
            "23: a computed position in a change that is not written at once",
            "29: the `delta_value` of an input of the type `Priced`",
            "9: a computed position in a change that is not written at once",
        ]
    );
}

/// ERR-14, FN-19, TIME-1, TIME-9: after a null test on a held pack entry, an
/// anonymous function that reads only a child captures the entry as an endpoint
/// (which hgl-rust declines as `Pass::Endpoint` instead of reading the whole
/// entry), while a control that reads the binding itself captures it by value.
#[test]
fn a_narrowed_pack_entry_child_is_captured_as_an_endpoint() {
    let found = super::hooks::blocked(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: f64
    ask: f64
}
struct Book {
    quote: Quote
}
fn read_bid(quotes: ...Quote?) -> f64 {
    when valid(quotes[0]) && valid(quotes[0].bid) {
        let q = quotes[0]
        if q != null {
            return (fn() -> f64 => q.bid)()
        }
    }
}
fn read_whole(books: ...Book?) -> Book {
    when all_valid(books[0]) {
        let q = books[0]
        if q != null {
            return (fn() -> Book => q)()
        }
    }
}
test narrowed_pack_entry_child {
    assert eval read_bid([delta<Quote?>(value: delta<Quote>(bid: 10.5))]) == [10.5]
}
test narrowed_pack_entry_whole {
    assert raises("value.unset_read") {
        eval read_whole([delta<Book?>(value: delta<Book>(quote: delta<Quote>(bid: 10.5)))])
    }
}
"#,
    )]);
    assert_eq!(
        found,
        [
            (
                "narrowed_pack_entry_child".to_owned(),
                Some(
                    "the hgl-rust target does not write `Pass::Endpoint` in a call of `fn(..)` yet"
                        .to_owned(),
                ),
            ),
            ("narrowed_pack_entry_whole".to_owned(), None),
        ]
    );
}
