//! Structs, tuples and lists of a fixed length between nodes, by the record that
//! both targets give.

use super::*;

/// TYPE-9, TYPE-14, TYPE-15, TIME-7, TIME-9, ERR-12, CTRL-13: a nullable set, dictionary,
/// list and struct in a node and from a branch. The test `nullables_on_the_sdk` of `hgl_cli`
/// holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn nullables_have_one_record_on_both_targets() {
    matches_its_record("nullables.txt");
}

/// TYPE-9, TYPE-15, TIME-7, END-6: a nullable that is given on to a result which held another
/// value, and when a position of a nullable list was last published, or of a null.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_nullable_is_given_on_over_another_value() {
    let source = "module m
struct Quote {
    bid: f64
    ask: f64
}
fn late(on: bool, quote: Quote?) -> Quote? {
    when {
        if !on { return null }
        return quote
    }
}
fn own(on: bool, quote: Quote?) -> Quote? {
    when valid(on) {
        if !on { return Quote(bid: 1.0, ask: 2.0) }
        if valid(quote) { return quote }
    }
}
# The read fails where the null stands beside a bid.
fn bid_of(quote: Quote?) -> f64 { when valid(quote.bid) { return quote.bid } }
fn late_bid(on: bool, quote: Quote?) -> f64 => bid_of(late(on, quote))
fn own_bid(on: bool, quote: Quote?) -> f64 => bid_of(own(on, quote))
fn published(row: list<i64>?) -> bool { when { return last_modified(row[0]) != null } }
test given_on {
    assert eval late(
        quote: [Quote(bid: 1.0, ask: 2.0), delta<Quote?>(value: delta<Quote>(bid: 5.0))],
        on: [false, true],
    ) == [null, delta<Quote?>(value: delta<Quote>(bid: 5.0))]
    assert eval late_bid(
        quote: [Quote(bid: 1.0, ask: 2.0), delta<Quote?>(value: delta<Quote>(bid: 5.0))],
        on: [false, true],
    ) == [_, 5.0]
    assert eval own(
        quote: [delta<Quote?>(value: delta<Quote>(bid: 5.0)), null],
        on: [false, true],
    ) == [Quote(bid: 1.0, ask: 2.0), null]
    assert eval own_bid(
        quote: [delta<Quote?>(value: delta<Quote>(bid: 5.0)), null],
        on: [false, true],
    ) == [1.0, _]
}
test a_position { assert eval published([[1], null, [2]]) == [true, false, true] }
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// TYPE-9, TYPE-10, TYPE-14, TIME-9: the nullable of a struct that holds a list and a nullable,
/// written, read whole and by its parts.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_nullable_struct_holds_a_list_and_a_nullable() {
    let source = hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/book.hgl");
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// FN-3, UNIT-2, UNIT-7, ERR-17: a struct of another module, a struct result that a
/// failing default ends early, two equal calls that are one node, and a struct
/// with a text, given on from node to node. EXPR-7, CTRL-12, TYPE-9: a fixed list in
/// a local and one that an `atomic` holds are read as any list is.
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
fn plain(x: i64) -> i64 {
    when {
        let xs: list<i64, 2> = [x, x + 1]
        var sum = xs[1]
        for v in xs { sum += v }
        return sum
    }
}
fn pair_of(x: i64) -> atomic<list<i64, 2>> { when { return [x, x + 1] } }
fn held(xs: atomic<list<i64, 2>>) -> i64 {
    when {
        var sum = xs[0]
        for v in xs { sum += v }
        return sum
    }
}
fn passed(xs: atomic<list<i64, 2>>) -> atomic<list<i64, 2>> { when { return xs } }
fn holds(x: i64) -> i64 => held(passed(pair_of(x)))
test runs {
    assert eval both([1, 2]) == [5, 8]
    assert eval picked([1, 2]) == [2, 3]
    assert eval plain([1, 2]) == [5, 8]
    assert eval holds([1, 2]) == [4, 7]
}
";
    let directory = scratch();
    let made = record(directory.path(), &[("types.hgl", types), ("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::runs\neval 32\ncell 0 5\ncell 1 8\nended\n\
         eval 33\ncell 0 2\ncell 1 3\nended\n\
         eval 34\ncell 0 5\ncell 1 8\nended\n\
         eval 35\ncell 0 4\ncell 1 7\nended\npassed\n"
    );
}

/// TYPE-3, TYPE-5, TYPE-9, CTRL-7, ERR-8, TIME-9a: a struct with a field of each kind as the
/// result of a branch and of a `capture`, as an entry of a dictionary, and cast from its
/// generic parent; a list of structs; and two applications of one struct in one graph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn fields_of_each_kind_go_everywhere() {
    // The check of changed fixtures reads this file, so what the analyser says of it is seen
    // before the program is built.
    let source = hgl_test_paths::fixture!(
        "crates/hgl_rust_driver/tests/goldens/composite_fields/composite_fields.hgl"
    );
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes, [const { CaseOutcome::Passed }; 8]);
}

/// END-3, END-4, TIME-3: losing a field publishes a removal while a
/// sibling still holds a value. Losing the last field only wakes the reader.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_removal_ticks_a_still_valid_struct() {
    let source = "module m
struct Pair {
    a: i64
    b: i64
}
fn tick(p: Pair) -> i64 { when modified(p) { return 1 } }
fn watch(d: dict<i64, i64>, b: i64) -> i64 => tick(Pair(a: d[0], b: b))
test loss {
    assert eval watch([{0: 7}, delta<dict<i64, i64>>(removed: {0,})], [8, _]) == [1, 1]
    assert eval watch([{0: 7}, delta<dict<i64, i64>>(removed: {0,})], [_, _]) == [1, _]
}
";
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::loss\neval 9\ncell 0 1\ncell 1 1\nended\n\
         eval 10\ncell 0 1\nended\npassed\n"
    );
}

/// FN-3, CTRL-1, CTRL-10. Both arms and a block-local copy must give the
/// caller the selected row after the inner scope has ended.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn composite_arguments_outlive_their_scopes() {
    let source = "module m
fn first(xs: list<i64, 2>) -> i64 => xs[0]
fn choose(a: list<i64, 2>, b: list<i64, 2>, const flag: bool) -> i64 {
    let chosen = first(if flag { a } else { b })
    return chosen + first({
        let saved = b
        saved
    })
}
test rows {
    assert eval choose([[1, 2]], [[3, 4]], true) == [4]
    assert eval choose([[1, 2]], [[3, 4]], false) == [6]
}
";
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes, [CaseOutcome::Passed]);
}

/// EXPR-2: a later call argument can rebind a local after an earlier argument
/// has taken its connection.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn composite_argument_keeps_its_connection_across_a_rebind() {
    let source = "module m
fn pick(first: list<i64, 2>, second: list<i64, 2>) -> i64 => first[0]
fn run_pick(a: list<i64, 2>, b: list<i64, 2>) -> i64 {
    var xs = a
    return pick(xs, {
        xs = b
        xs
    })
}
test order { assert eval run_pick([[1, 2]], [[3, 4]]) == [1] }
";
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes, [CaseOutcome::Passed]);
}

/// EXPR-2, TIME-7. Each index writes the same output it selects from.
/// The second index must see the first one's write, exactly once.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn output_selectors_finish_before_borrowing_the_parts() {
    let source = "module m
fn selected(p: i64) -> list<list<i64, 2>, 2> {
    inject out
    when {
        out[0][0] = p
        out[1][0] = 0
        out[1][1] = out[{
            out[1][0] = out[1][0] + 1
            0
        }][{
            out[1][0] = out[1][0] * 2
            0
        }] + out[1][0]
    }
}
fn seen(p: i64) -> i64 {
    let rows = selected(p)
    return rows[1][1]
}
test indices {
    assert eval seen([3, 5]) == [5, 7]
}
";
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\ntest m::indices\neval 21\ncell 0 5\ncell 1 7\nended\npassed\n"
    );
}

/// TIME-1, TIME-9, ERR-14, ERR-15, GEN-7: a nullable part that was never written fails its
/// read at an index or a key known as the node runs, though a sibling has a value, in a generic
/// node as in a plain one. A null that was published is read, and under `all_valid` of the
/// parent an unset part is null. So is one in a row read whole, which fails where a part that
/// is not optional is unset (TIME-1b).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_unset_nullable_part_fails_its_read() {
    let source = r#"module m
struct Row<T> {
    bid: i64
    note: T
}
struct Book<T> { tags: list<T, 2> }

fn plain(xs: list<i64?, 2>, i: i64) -> bool { when { return xs[i] == null } }
fn guarded(xs: list<i64?, 2>, i: i64) -> bool {
    when all_valid(xs) && valid(i) { return xs[i] == null }
}

fn null_in_list<T>(xs: list<T, 2>, i: i64) -> bool { when { return xs[i] == null } }
fn null_in_tuple<T>(rows: list<tuple<i64, T>, 2>, i: i64) -> bool {
    when { return rows[i][1] == null }
}
fn null_in_field<T>(rows: list<Row<T>, 2>, i: i64) -> bool {
    when { return rows[i].note == null }
}
fn null_in_entry<T>(book: dict<str, Row<T>>, id: str) -> bool {
    when { return book[id].note == null }
}
fn null_in_tags<T>(book: Book<T>, i: i64) -> bool { when { return book.tags[i] == null } }
fn taken<T>(xs: list<T, 2>, i: i64) -> T { when { return xs[i] } }
fn note_of_whole<T>(rows: list<Row<T>, 2>, i: i64) -> T {
    when {
        var row = rows[i]
        return row.note
    }
}

fn of_list(xs: list<i64?, 2>, i: i64) -> bool => null_in_list(xs, i)
fn of_tuple(rows: list<tuple<i64, i64?>, 2>, i: i64) -> bool => null_in_tuple(rows, i)
fn of_field(rows: list<Row<i64?>, 2>, i: i64) -> bool => null_in_field(rows, i)
fn of_entry(book: dict<str, Row<i64?>>, id: str) -> bool => null_in_entry(book, id)
fn of_tags(book: Book<i64?>, i: i64) -> bool => null_in_tags(book, i)
fn value_of(xs: list<i64?, 2>, i: i64) -> i64? => taken(xs, i)
fn of_whole(rows: list<Row<i64?>, 2>, i: i64) -> i64? => note_of_whole(rows, i)

test published {
    assert eval plain([[null, 3]], [0, 1]) == [true, false]
    assert eval of_list([[null, 3]], [0, 1]) == [true, false]
    assert eval of_tuple([[(1, null), (2, 3)]], [0, 1]) == [true, false]
    assert eval value_of([[null, 3]], [1]) == [3]
}
test under_a_guard {
    assert eval guarded([delta<list<i64?, 2>>(updated: {0: 7})], [1, 0]) == [true, false]
}
test unset_in_a_plain_node {
    assert raises("value.unset_read") {
        eval plain([delta<list<i64?, 2>>(updated: {0: 7})], [1])
    }
}
test unset_in_a_list {
    assert raises("value.unset_read") {
        eval of_list([delta<list<i64?, 2>>(updated: {0: 7})], [1])
    }
    assert raises("value.unset_read") {
        eval value_of([delta<list<i64?, 2>>(updated: {0: 7})], [1])
    }
}
test unset_in_a_tuple {
    assert raises("value.unset_read") {
        eval of_tuple([
            delta<list<tuple<i64, i64?>, 2>>(updated: {
                0: delta<tuple<i64, i64?>>(updated: (1, null)),
            }),
        ], [0])
    }
}
test unset_in_a_field {
    assert raises("value.unset_read") {
        eval of_field([
            delta<list<Row<i64?>, 2>>(updated: {0: delta<Row<i64?>>(bid: 1)}),
        ], [0])
    }
}
test unset_in_a_whole_row {
    assert eval of_whole([
        delta<list<Row<i64?>, 2>>(updated: {0: delta<Row<i64?>>(bid: 1)}),
    ], [0]) == [null]
    assert raises("value.unset_read") {
        eval of_whole([
            delta<list<Row<i64?>, 2>>(updated: {0: delta<Row<i64?>>(note: 7)}),
        ], [0])
    }
}
test unset_in_an_entry {
    assert raises("value.unset_read") {
        eval of_entry([
            delta<dict<str, Row<i64?>>>(updated: {"a": delta<Row<i64?>>(bid: 1)}),
        ], ["a"])
    }
}
test unset_in_a_list_of_a_struct {
    assert raises("value.unset_read") {
        eval of_tags([
            delta<Book<i64?>>(tags: delta<list<i64?, 2>>(updated: {0: 7})),
        ], [1])
    }
}
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes, [const { CaseOutcome::Passed }; 9]);
}

/// ERR-14, FN-19, TIME-1, TIME-9: after a null test on a held pack entry, an
/// anonymous function reading a child captures the entry's endpoint (refused
/// here as `Pass::Endpoint` instead of miscompiling to a whole read), while
/// the control reading the binding itself fails with `value.unset_read`.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_narrowed_pack_entry_reads_whole_only_for_the_control() {
    let source = r#"module m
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
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), 2, "{outcomes:?}");
    assert!(
        matches!(
            &outcomes[0],
            CaseOutcome::Unsupported { details, .. }
                if details.contains("the hgl-rust target does not write `Pass::Endpoint` in a call of `fn(..)` yet")
        ),
        "{outcomes:?}"
    );
    assert_eq!(outcomes[1], CaseOutcome::Passed);
}
