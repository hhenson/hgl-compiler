//! Nullable structs with optional, nested-struct and atomic-struct fields
//! through the hgraph SDK driver (TYPE-14, TYPE-15, TYPE-16, #1234), a
//! struct with a field of a nullable struct (TYPE-9, TYPE-14, #1894), and a
//! nullable tuple (TYPE-14, TYPE-15, OPS-2, #1777).

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-15, TYPE-16: a nullable of a struct with optional fields,
/// nested struct fields (including nested optionals) and atomic struct fields
/// replays, records, tests against null, refines and applies partial field
/// deltas on the hgraph SDK (#1234).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_struct_with_optional_and_nested_fields_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct_compound");
    let file = write(
        &root,
        "src/audit/nullable_struct_compound.hgl",
        concat!(
            "module audit.nullable_struct_compound\n",
            "enum Side { buy, sell }\n",
            "struct Tagged {\n",
            "    amount: i64\n",
            "    tag: i64?\n",
            "    side: Side?\n",
            "}\n",
            "struct Nested {\n",
            "    id: i64\n",
            "    inner: Tagged\n",
            "    note: str?\n",
            "}\n",
            "struct Wrapped {\n",
            "    inner: atomic<Tagged>\n",
            "    size: i64\n",
            "}\n",
            "fn hold_tagged(value: Tagged?) -> Tagged? => value\n",
            "fn hold_nested(value: Nested?) -> Nested? => value\n",
            "fn hold_wrapped(value: Wrapped?) -> Wrapped? => value\n",
            "fn read_tag(value: Tagged?) -> i64 {\n",
            "    when value != null {\n",
            "        if value.tag != null { return value.tag }\n",
            "        return -1\n",
            "    }\n",
            "}\n",
            "fn drive_tagged() -> Tagged? {\n",
            "    yield 0s: Tagged(amount: 10, tag: 42, side: Side.buy)\n",
            "    yield 1s: delta<Tagged>(tag: delta<i64?>())\n",
            "    yield 1s: delta<Tagged>(side: delta<Side?>(value: Side.sell))\n",
            "    yield 1s: null\n",
            "    yield 1s: Tagged(amount: 20, tag: null, side: null)\n",
            "}\n",
            "fn drive_nested() -> Nested? {\n",
            "    yield 0s: Nested(id: 1, inner: Tagged(amount: 10, tag: 42, side: Side.buy), note: \"a\")\n",
            "    yield 1s: delta<Nested>(inner: delta<Tagged>(amount: 11, tag: delta<i64?>()))\n",
            "    yield 1s: delta<Nested>(note: delta<str?>())\n",
            "    yield 1s: null\n",
            "    yield 1s: Nested(id: 2, inner: Tagged(amount: 20, tag: null, side: null), note: \"b\")\n",
            "}\n",
            "fn drive_wrapped() -> Wrapped? {\n",
            "    yield 0s: Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5)\n",
            "    yield 1s: delta<Wrapped>(inner: Tagged(amount: 9, tag: null, side: Side.sell))\n",
            "    yield 1s: null\n",
            "}\n",
            "test tagged_replay {\n",
            "    assert eval hold_tagged(value: [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]) == [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]\n",
            "}\n",
            "test tagged_refine {\n",
            "    assert eval read_tag(value: [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]) == [7, _, -1]\n",
            "}\n",
            "test tagged_deltas {\n",
            "    assert eval drive_tagged() == [\n",
            "        0s: Tagged(amount: 10, tag: 42, side: Side.buy),\n",
            "        1s: Tagged(amount: 10, tag: null, side: Side.buy),\n",
            "        2s: Tagged(amount: 10, tag: null, side: Side.sell),\n",
            "        3s: null,\n",
            "        4s: Tagged(amount: 20, tag: null, side: null),\n",
            "    ]\n",
            "}\n",
            "test nested_replay {\n",
            "    assert eval hold_nested(value: [Nested(id: 1, inner: Tagged(amount: 4, tag: 7, side: Side.buy), note: \"x\"), null, Nested(id: 2, inner: Tagged(amount: 5, tag: null, side: null), note: null)]) == [Nested(id: 1, inner: Tagged(amount: 4, tag: 7, side: Side.buy), note: \"x\"), null, Nested(id: 2, inner: Tagged(amount: 5, tag: null, side: null), note: null)]\n",
            "}\n",
            "test nested_deltas {\n",
            "    assert eval drive_nested() == [\n",
            "        0s: Nested(id: 1, inner: Tagged(amount: 10, tag: 42, side: Side.buy), note: \"a\"),\n",
            "        1s: Nested(id: 1, inner: Tagged(amount: 11, tag: null, side: Side.buy), note: \"a\"),\n",
            "        2s: Nested(id: 1, inner: Tagged(amount: 11, tag: null, side: Side.buy), note: null),\n",
            "        3s: null,\n",
            "        4s: Nested(id: 2, inner: Tagged(amount: 20, tag: null, side: null), note: \"b\"),\n",
            "    ]\n",
            "}\n",
            "test wrapped_deltas {\n",
            "    assert eval drive_wrapped() == [\n",
            "        0s: Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5),\n",
            "        1s: Wrapped(inner: Tagged(amount: 9, tag: null, side: Side.sell), size: 5),\n",
            "        2s: null,\n",
            "    ]\n",
            "}\n",
            "test wrapped_replay {\n",
            "    assert eval hold_wrapped(value: [Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5), null]) == [Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5), null]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_struct_compound::tagged_replay\n\
         passed   executable  audit.nullable_struct_compound::tagged_refine\n\
         passed   executable  audit.nullable_struct_compound::tagged_deltas\n\
         passed   executable  audit.nullable_struct_compound::nested_replay\n\
         passed   executable  audit.nullable_struct_compound::nested_deltas\n\
         passed   executable  audit.nullable_struct_compound::wrapped_deltas\n\
         passed   executable  audit.nullable_struct_compound::wrapped_replay\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 7 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-14, TYPE-15, TST-5: a replayed `Quote?` of a struct with two scalar
/// fields goes valid, then null, then valid again. A read of either field
/// behind a test against null publishes nothing on the null tick (`_`), the
/// whole nullable records the null, and the one-field struct of #965 is the
/// control (#1228).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_two_field_nullable_struct_replays_a_null_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct_two_fields");
    let file = write(
        &root,
        "src/audit/nullable_struct_two_fields.hgl",
        concat!(
            "module audit.nullable_struct_two_fields\n",
            "struct Quote {\n",
            "    bid: i64\n",
            "    ask: i64\n",
            "}\n",
            "struct Single { bid: i64 }\n",
            "fn bid(quote: Quote?) -> i64 { when quote != null { return quote.bid } }\n",
            "fn ask(quote: Quote?) -> i64 { when quote != null { return quote.ask } }\n",
            "fn hold(quote: Quote?) -> Quote? => quote\n",
            "fn single(quote: Single?) -> i64 { when quote != null { return quote.bid } }\n",
            "test bid_skips_null {\n",
            "    assert eval bid(quote: [Quote(bid: 99, ask: 101), null, Quote(bid: 100, ask: 102)]) == [99, _, 100]\n",
            "}\n",
            "test ask_skips_null {\n",
            "    assert eval ask(quote: [Quote(bid: 99, ask: 101), null, Quote(bid: 100, ask: 102)]) == [101, _, 102]\n",
            "}\n",
            "test hold_records_null {\n",
            "    assert eval hold(quote: [Quote(bid: 99, ask: 101), null, Quote(bid: 100, ask: 102)]) == [Quote(bid: 99, ask: 101), null, Quote(bid: 100, ask: 102)]\n",
            "}\n",
            "test single_control {\n",
            "    assert eval single(quote: [Single(bid: 99), null, Single(bid: 100)]) == [99, _, 100]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_struct_two_fields::bid_skips_null\n\
         passed   executable  audit.nullable_struct_two_fields::ask_skips_null\n\
         passed   executable  audit.nullable_struct_two_fields::hold_records_null\n\
         passed   executable  audit.nullable_struct_two_fields::single_control\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 4 passed, 0 failed, 0 not run\n"
    );
}

/// The structs of #1894: `Book` has a field of the nullable struct `Order?`.
const BOOK: &str = concat!(
    "struct Order {\n",
    "    id: i64\n",
    "    note: str? = null\n",
    "}\n",
    "struct Book {\n",
    "    name: str = \"a\"\n",
    "    working: Order? = null\n",
    "    size: i64 = 0\n",
    "}\n",
    "const fn working_id(book: Book) -> i64 {\n",
    "    let order = book.working\n",
    "    if order == null { return -1 }\n",
    "    return order.id\n",
    "}\n",
);

/// TYPE-9, TYPE-14: `hgl emit --target hgraph` writes #1894's
/// `atomic<Book>`, whose `Book` has a field of a nullable struct: the
/// atomic form is one `TS<Book>`, and the field is held in the bundle as
/// hgraph's `Optional` of `Order`'s schema. A `Book?` connection, a
/// nullable of a struct with an optional struct field, is still declined
/// (TYPE-14's "Left" in `docs/rules/types-and-values.md`).
#[test]
fn an_atomic_struct_with_a_nullable_struct_field_is_written() {
    let root = scratch("nullable_struct_field_emit");
    for (name, declarations, declined) in [
        (
            "atomic",
            "fn held(id: i64) -> atomic<Book> {\n    when { return Book(working: Order(id: id)) }\n}\n\
             fn shown(id: i64) -> i64 => working_id(held(id))\n",
            None,
        ),
        (
            "whole",
            "fn held(id: i64) -> Book {\n    when { return Book(working: Order(id: id)) }\n}\n\
             fn shown(id: i64) -> i64 => working_id(held(id))\n",
            None,
        ),
        (
            "nullable",
            "fn held(id: i64) -> Book? {\n    when { return Book(working: Order(id: id)) }\n}\n\
             const fn some(book: Book?) -> bool => book != null\n\
             fn shown(id: i64) -> bool => some(held(id))\n",
            Some("the hgraph target does not write a temporal value of `Book?` yet"),
        ),
    ] {
        let file = write(
            &root,
            &format!("{name}/src/probe.hgl"),
            &format!("module probe\n{BOOK}{declarations}"),
        );
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        match declined {
            None => {
                assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
                assert!(!stderr.contains("error["), "{name}: {stderr}");
            }
            Some(message) => {
                assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
                assert!(stderr.contains(message), "{name}: {stderr}");
            }
        }
    }
}

/// TYPE-9, TYPE-14, TYPE-16, TST-5: a struct with a field of a nullable
/// struct runs on the SDK: #1894's `atomic<Book>` read in value code, its
/// field null and present; a `Book` connection read so, and by a node's
/// field read; each replayed and recorded whole; a `Book` given partial
/// deltas, the nullable field's among them; an entry of a dictionary of
/// `atomic<Book>`; and a window and a fixed list of `Book`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_struct_with_a_nullable_struct_field_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct_field_sdk");
    let file = write(
        &root,
        "src/audit/nullable_struct_field.hgl",
        &format!(
            "module audit.nullable_struct_field\n{BOOK}{}",
            concat!(
                "fn held(id: i64) -> atomic<Book> {\n",
                "    when {\n",
                "        if id == 0 { return Book() }\n",
                "        return Book(working: Order(id: id), size: id * 2)\n",
                "    }\n",
                "}\n",
                "fn whole(id: i64) -> Book {\n",
                "    when {\n",
                "        if id == 0 { return Book() }\n",
                "        return Book(working: Order(id: id), size: id)\n",
                "    }\n",
                "}\n",
                "fn shown(id: i64) -> i64 => working_id(held(id))\n",
                "fn shown_whole(id: i64) -> i64 => working_id(whole(id))\n",
                "fn read_field(book: Book) -> i64 {\n",
                "    when all_valid(book) {\n",
                "        let order = book.working\n",
                "        if order == null { return -1 }\n",
                "        return order.id + book.size\n",
                "    }\n",
                "}\n",
                "fn node_read(id: i64) -> i64 => read_field(whole(id))\n",
                "fn hold(value: Book) -> Book => value\n",
                "fn hold_atomic(value: atomic<Book>) -> atomic<Book> => value\n",
                "fn drive() -> Book {\n",
                "    yield 0s: Book(working: Order(id: 1), size: 5)\n",
                "    yield 1s: delta<Book>(size: 6)\n",
                "    yield 1s: delta<Book>(working: delta<Order?>(value: delta<Order>(id: 2, note: \"n\")))\n",
                "    yield 1s: delta<Book>(working: delta<Order?>())\n",
                "}\n",
                "fn by_name(book: atomic<Book>) -> dict<str, atomic<Book>> {\n",
                "    when { return delta<dict<str, atomic<Book>>>(updated: [book.name: book]) }\n",
                "}\n",
                "fn working_of(books: dict<str, atomic<Book>>, key: str) -> i64 {\n",
                "    when {\n",
                "        if valid(books[key]) {\n",
                "            let order = books[key].working\n",
                "            if order == null { return -1 }\n",
                "            return order.id\n",
                "        }\n",
                "    }\n",
                "}\n",
                "fn keyed_id(book: atomic<Book>) -> i64 => working_of(by_name(book), \"a\")\n",
                "fn last_two(value: Book) -> rolling_window<Book, 2> {\n",
                "    when all_valid(value) { return value }\n",
                "}\n",
                "fn oldest(books: rolling_window<Book, 2>) -> i64 {\n",
                "    when all_valid(books) { return working_id(books[0]) }\n",
                "}\n",
                "fn windowed(value: Book) -> i64 => oldest(last_two(value))\n",
                "fn listed(value: Book) -> list<Book, 2> {\n",
                "    when all_valid(value) { return [value, Book()] }\n",
                "}\n",
                "fn first_of(books: list<Book, 2>) -> i64 {\n",
                "    when all_valid(books[0]) { return working_id(books[0]) }\n",
                "}\n",
                "fn list_id(value: Book) -> i64 => first_of(listed(value))\n",
                "test an_atomic_book_holds_its_order {\n",
                "    assert eval shown(id: [1, 0, 2]) == [1, -1, 2]\n",
                "}\n",
                "test a_book_holds_its_order {\n",
                "    assert eval shown_whole(id: [3, 0]) == [3, -1]\n",
                "}\n",
                "test a_node_reads_the_field {\n",
                "    assert eval node_read(id: [3, 0]) == [6, -1]\n",
                "}\n",
                "test a_book_replays {\n",
                "    assert eval hold(value: [Book(working: Order(id: 1)), Book(), Book(working: Order(id: 3, note: \"x\"), size: 2)]) == [Book(working: Order(id: 1)), Book(), Book(working: Order(id: 3, note: \"x\"), size: 2)]\n",
                "}\n",
                "test an_atomic_book_replays {\n",
                "    assert eval hold_atomic(value: [Book(working: Order(id: 1)), Book()]) == [Book(working: Order(id: 1)), Book()]\n",
                "}\n",
                "test a_book_takes_deltas {\n",
                "    assert eval drive() == [\n",
                "        0s: Book(working: Order(id: 1), size: 5),\n",
                "        1s: Book(working: Order(id: 1), size: 6),\n",
                "        2s: Book(working: Order(id: 2, note: \"n\"), size: 6),\n",
                "        3s: Book(size: 6),\n",
                "    ]\n",
                "}\n",
                "test a_keyed_book {\n",
                "    assert eval keyed_id(book: [Book(working: Order(id: 4)), Book()]) == [4, -1]\n",
                "}\n",
                "test a_window_of_books {\n",
                "    assert eval windowed(value: [Book(working: Order(id: 1)), Book(), Book(working: Order(id: 3))]) == [_, 1, -1]\n",
                "}\n",
                "test a_list_of_books {\n",
                "    assert eval list_id(value: [Book(working: Order(id: 4))]) == [4]\n",
                "}\n",
            )
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_struct_field::an_atomic_book_holds_its_order\n\
         passed   executable  audit.nullable_struct_field::a_book_holds_its_order\n\
         passed   executable  audit.nullable_struct_field::a_node_reads_the_field\n\
         passed   executable  audit.nullable_struct_field::a_book_replays\n\
         passed   executable  audit.nullable_struct_field::an_atomic_book_replays\n\
         passed   executable  audit.nullable_struct_field::a_book_takes_deltas\n\
         passed   executable  audit.nullable_struct_field::a_keyed_book\n\
         passed   executable  audit.nullable_struct_field::a_window_of_books\n\
         passed   executable  audit.nullable_struct_field::a_list_of_books\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 9 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-14, TYPE-15, OPS-2, ERR-12: a temporal value of a nullable tuple,
/// its positions scalars, an optional scalar, an enum, a struct and a nested
/// tuple, is one endpoint. A graph tests it against null on both ticks, a
/// present tuple and a published null, and compares two whole, a position by
/// the `==` the program selects for it (`Grade`'s ranks alone), `==` and `!=`;
/// it replays and records a present value, a null and a present value again,
/// from a trace and from a recording kept in a `let` (CEVAL-2, CEVAL-4);
/// a source yields whole values and a null to it; and a graph and a hook
/// refine it and read its positions, a nested one among them (#1777).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_tuple_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_tuple");
    let file = write(
        &root,
        "src/audit/nullable_tuple.hgl",
        concat!(
            "module audit.nullable_tuple\n",
            "enum Side { buy, sell }\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "fn same_grade(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a == b\n",
            "fn other_grade(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a != b\n",
            "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
            "fn absent(x: tuple<i64, i64>?) -> bool => x == null\n",
            "fn same(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
            "fn hold(x: tuple<i64, str?, Side, tuple<f64, bool>>?) -> tuple<i64, str?, Side, tuple<f64, bool>>? => x\n",
            "fn drive() -> tuple<i64, i64>? {\n",
            "    yield 0s: (1, 2)\n",
            "    yield 1s: null\n",
            "    yield 1s: (3, 4)\n",
            "}\n",
            "fn second_or_zero(x: tuple<i64, i64>?) -> i64 => if x != null { x[1] } else { 0 }\n",
            "fn nested_or(x: tuple<i64, str?, Side, tuple<f64, bool>>?) -> f64 {\n",
            "    when x != null { return x[3][0] + 1.0 }\n",
            "    when x == null { return -1.0 }\n",
            "}\n",
            "test whole_tuple_or_null {\n",
            "    let some: tuple<i64, i64>? = (1, 2)\n",
            "    assert eval present(x: [some, null]) == [true, false]\n",
            "    assert eval absent(x: [some, null, some]) == [false, true, false]\n",
            "    assert eval same(a: [some, null, null], b: [some, some, null]) == [true, false, true]\n",
            "}\n",
            "test mixed_positions_replay {\n",
            "    let a: tuple<i64, str?, Side, tuple<f64, bool>>? = (1, null, Side.sell, (2.5, true))\n",
            "    let b: tuple<i64, str?, Side, tuple<f64, bool>>? = (2, \"x\", Side.buy, (-0.5, false))\n",
            "    assert eval hold(x: [a, null, b]) == [a, null, b]\n",
            "}\n",
            "test a_recording_replays {\n",
            "    let a: tuple<i64, str?, Side, tuple<f64, bool>>? = (1, null, Side.sell, (2.5, true))\n",
            "    let b: tuple<i64, str?, Side, tuple<f64, bool>>? = (2, \"x\", Side.buy, (-0.5, false))\n",
            "    let recorded = eval hold(x: [a, null, b])\n",
            "    assert eval hold(x: recorded) == [a, null, b]\n",
            "}\n",
            "test a_source_yields_whole_values_and_a_null {\n",
            "    let one: tuple<i64, i64>? = (1, 2)\n",
            "    let three: tuple<i64, i64>? = (3, 4)\n",
            "    assert eval drive() == [0s: one, 1s: null, 2s: three]\n",
            "}\n",
            "test a_position_is_compared_by_its_selected_equality {\n",
            "    let pass: tuple<Grade, i64>? = (Grade(label: \"pass\", rank: 1), 3)\n",
            "    let merit: tuple<Grade, i64>? = (Grade(label: \"merit\", rank: 1), 3)\n",
            "    let fail: tuple<Grade, i64>? = (Grade(label: \"fail\", rank: 0), 3)\n",
            "    assert eval same_grade(a: [pass, pass, null, null], b: [merit, fail, merit, null]) == [true, false, false, true]\n",
            "    assert eval other_grade(a: [pass, pass, null, null], b: [merit, fail, merit, null]) == [false, true, true, false]\n",
            "}\n",
            "test refined_positions {\n",
            "    let some: tuple<i64, i64>? = (1, 2)\n",
            "    let a: tuple<i64, str?, Side, tuple<f64, bool>>? = (1, null, Side.sell, (2.5, true))\n",
            "    assert eval second_or_zero(x: [some, null, some]) == [2, 0, 2]\n",
            "    assert eval nested_or(x: [a, null]) == [3.5, -1.0]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_tuple::whole_tuple_or_null\n\
         passed   executable  audit.nullable_tuple::mixed_positions_replay\n\
         passed   executable  audit.nullable_tuple::a_recording_replays\n\
         passed   executable  audit.nullable_tuple::a_source_yields_whole_values_and_a_null\n\
         passed   executable  audit.nullable_tuple::a_position_is_compared_by_its_selected_equality\n\
         passed   executable  audit.nullable_tuple::refined_positions\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 6 passed, 0 failed, 0 not run\n"
    );
}

/// TYPE-14, TYPE-3, OPS-2: a nullable struct given to a nullable of its
/// ancestor, by a result, a field, a local or a `result`, keeps its null,
/// and is compared with one as the ancestor's nullable (#2308).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_struct_is_its_ancestors_nullable_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct_ancestor");
    let file = write(
        &root,
        "src/audit/nullable_ancestor.hgl",
        concat!(
            "module audit.nullable_ancestor\n",
            "abstract struct Event { id: i64 }\n",
            "struct Fill: Event { }\n",
            "struct Last { fill: Fill? = null }\n",
            "const fn returned(fill: Fill?) -> Event? => fill\n",
            "const fn field(last: Last) -> Event? => last.fill\n",
            "const fn unwrapped(r: result<Fill?, error>) -> Event? => r\n",
            "const fn same(fill: Fill?, event: Event?) -> bool => event == fill\n",
            "const fn differ(fill: Fill?, event: Event?) -> bool => fill != event\n",
            "const fn beside(fill: Fill, event: Event?) -> bool => event == fill\n",
            "test a_null_is_given {\n",
            "    let fill: Fill? = null\n",
            "    let event: Event? = fill\n",
            "    let r: result<Fill?, error> = ok(null)\n",
            "    assert event == null\n",
            "    assert returned(null) == null\n",
            "    assert field(Last()) == null\n",
            "    assert unwrapped(r) == null\n",
            "    assert returned(Fill(id: 1)) != null\n",
            "}\n",
            "test they_compare {\n",
            "    assert same(null, null)\n",
            "    assert same(Fill(id: 1), Fill(id: 1))\n",
            "    assert !same(Fill(id: 1), Fill(id: 2))\n",
            "    assert !same(null, Fill(id: 1))\n",
            "    assert !same(Fill(id: 1), null)\n",
            "    assert !differ(null, null)\n",
            "    assert differ(null, Fill(id: 1))\n",
            "    assert beside(Fill(id: 1), Fill(id: 1))\n",
            "    assert !beside(Fill(id: 1), null)\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-6, TYPE-14, TYPE-3: the nullable of a struct that holds itself is
/// its ancestor's nullable in a result, an argument, a field, a local and a
/// comparison. TYPE-14, TYPE-16g: an `i64?` given to a struct's delta's
/// field publishes its value, and leaves the field as it was where it is
/// null (#2308).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_takes_the_form_of_a_wider_nullable_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_wider_form");
    let file = write(
        &root,
        "src/audit/nullable_wider.hgl",
        concat!(
            "module audit.nullable_wider\n",
            "abstract struct Event { id: i64 }\n",
            "struct Link: Event { next: Link? = null }\n",
            "struct Holder { event: Event? = null }\n",
            "const fn returned(link: Link) -> Event? => link.next\n",
            "const fn absent(event: Event?) -> bool => event == null\n",
            "const fn passed(link: Link) -> bool => absent(link.next)\n",
            "const fn held(link: Link) -> Holder => Holder(event: link.next)\n",
            "const fn same(link: Link, event: Event?) -> bool => link.next == event\n",
            "const fn differ(link: Link, event: Event?) -> bool => event != link.next\n",
            "struct Row {\n",
            "    count: i64?\n",
            "    lines: atomic<list<i64>?>\n",
            "}\n",
            "const fn counted(count: i64?) -> delta<Row> => delta<Row>(count: count)\n",
            "const fn lined(lines: list<i64>?) -> delta<Row> => delta<Row>(lines: lines)\n",
            "const fn outer(count: i64?) -> delta<i64?>? => count\n",
            "const fn told(count: i64?) -> delta<i64?> => delta<i64?>(value: count)\n",
            "test a_recursive_nullable {\n",
            "    let one = Link(id: 1)\n",
            "    let two = Link(id: 2, next: one)\n",
            "    let event: Event? = two.next\n",
            "    assert event == one\n",
            "    assert returned(one) == null\n",
            "    assert returned(two) == one\n",
            "    assert passed(one)\n",
            "    assert !passed(two)\n",
            "    assert held(one) == Holder()\n",
            "    assert held(two) == Holder(event: one)\n",
            "    assert same(two, one)\n",
            "    assert same(one, null)\n",
            "    assert !same(two, null)\n",
            "    assert differ(two, null)\n",
            "    assert !differ(one, null)\n",
            "}\n",
            "test a_delta_field {\n",
            "    assert counted(3) == delta<Row>(count: 3)\n",
            "    assert counted(null) == delta<Row>()\n",
            "    assert counted(null) != delta<Row>(count: delta<i64?>())\n",
            "    assert lined([1]) == delta<Row>(lines: [1])\n",
            "    assert lined(null) == delta<Row>()\n",
            "    assert outer(null) == null\n",
            "    assert outer(4) == told(4)\n",
            "    assert told(null) == delta<i64?>()\n",
            "    assert outer(null) != told(null)\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-16g, OPS-2, TYPE-14: a `delta<i64?>?` compared with an `i64?` or an
/// `i64`, on either side, compares them as the delta's nullable: a null
/// `i64?` is the one that holds no delta, not the delta that publishes a
/// null (#2308).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_delta_is_compared_with_a_nullable_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_delta_compared");
    let file = write(
        &root,
        "src/audit/nullable_delta.hgl",
        concat!(
            "module audit.nullable_delta\n",
            "abstract struct Event { id: i64 }\n",
            "struct Fill: Event { }\n",
            "struct Link: Event {\n",
            "    next: Link? = null\n",
            "}\n",
            "const fn same(d: delta<i64?>?, c: i64?) -> bool => d == c\n",
            "const fn turned(d: delta<i64?>?, c: i64?) -> bool => c == d\n",
            "const fn differ(d: delta<i64?>?, c: i64?) -> bool => d != c\n",
            "const fn plain(c: i64, d: delta<i64?>?) -> bool => d == c && c == d\n",
            "const fn whole(d: delta<atomic<list<i64>?>>?, c: list<i64>?) -> bool => d == c\n",
            "const fn above(d: delta<atomic<Event?>>?, c: Fill?) -> bool => d == c\n",
            "const fn linked(d: delta<atomic<Link?>>?, c: Link?) -> bool => c == d\n",
            "const fn over(d: delta<atomic<Event?>>?, c: Link?) -> bool => c == d\n",
            "const fn first(c: list<i64>) -> i64? => c[0]\n",
            "const fn made(c: list<i64>) -> delta<i64?>? => delta<i64?>(value: c[0])\n",
            "const fn ordered(c: list<i64>) -> bool => made(c) == first(c) && first(c) == made(c)\n",
            "test a_count {\n",
            "    assert same(delta<i64?>(value: 7), 7)\n",
            "    assert !same(delta<i64?>(value: 7), 8)\n",
            "    assert !same(delta<i64?>(value: 7), null)\n",
            "    assert same(null, null)\n",
            "    assert !same(null, 7)\n",
            "    assert !same(delta<i64?>(), null)\n",
            "    assert !same(delta<i64?>(), 7)\n",
            "    assert turned(delta<i64?>(value: 7), 7)\n",
            "    assert turned(null, null)\n",
            "    assert !turned(delta<i64?>(), null)\n",
            "    assert !turned(null, 7)\n",
            "    assert !differ(delta<i64?>(value: 7), 7)\n",
            "    assert differ(delta<i64?>(), null)\n",
            "    assert plain(7, delta<i64?>(value: 7))\n",
            "    assert !plain(7, delta<i64?>())\n",
            "    assert !plain(7, null)\n",
            "    assert ordered([7])\n",
            "}\n",
            "test a_whole_value {\n",
            "    assert whole(delta<atomic<list<i64>?>>(value: [1]), [1])\n",
            "    assert !whole(delta<atomic<list<i64>?>>(), null)\n",
            "    assert whole(null, null)\n",
            "    assert above(delta<atomic<Event?>>(value: Fill(id: 1)), Fill(id: 1))\n",
            "    assert !above(delta<atomic<Event?>>(), null)\n",
            "    assert above(null, null)\n",
            "    assert linked(delta<atomic<Link?>>(value: Link(id: 1)), Link(id: 1))\n",
            "    assert !linked(delta<atomic<Link?>>(), null)\n",
            "    assert linked(null, null)\n",
            "    assert over(delta<atomic<Event?>>(value: Link(id: 1)), Link(id: 1))\n",
            "    assert !over(delta<atomic<Event?>>(), null)\n",
            "    assert over(null, null)\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
