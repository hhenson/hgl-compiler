//! Structs, tuples and lists of a fixed length between nodes, by the record that
//! both targets give.

use super::*;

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
    let source = "module m
abstract struct Base<T> { value: T }
struct Packet<T> : Base<T> { levels: list<i64, 2> }
enum Side { buy, sell }
struct Book {
    side: Side
    note: str?
    levels: list<i64, 2>
}
struct Level { price: i64 }
struct Ladder { rungs: list<Level, 2> }

fn book(x: i64) -> Book { when { return Book(side: Side.sell, note: \"n\", levels: [x, x + 1]) } }
fn top(b: Book) -> i64 { when all_valid(b) { return b.levels[0] } }

fn chosen(on: bool, a: Book, b: Book) -> i64 {
    let book = if on { a } else { b }
    return book.levels[1]
}
fn guarded(x: i64) -> i64 {
    let made = capture(book, x)
    return top(made.value)
}
fn entry(books: dict<str, Book>, key: str) -> i64 => books[key].levels[1]
fn in_node(books: dict<str, Book>, key: str) -> str? {
    when has(books, key) && all_valid(books[key]) { return books[key].note }
}
fn down(base: Base<i64>) -> i64 {
    let packet = base as Packet<i64>
    if packet != null { return packet.levels[0] }
    return base.value
}
fn cast_back(p: Packet<i64>) -> i64 => down(p)
fn number(p: Packet<i64>) -> i64 => p.value
fn label(p: Packet<str>) -> str => p.value
fn two(a: Packet<i64>, b: Packet<str>) -> tuple<i64, str> => (number(a), label(b))
fn rung(l: Ladder) -> i64 => l.rungs[1].price
fn rungs(one: Level, two: Level) -> i64 => rung(Ladder(rungs: [one, two]))
fn wide(b: atomic<Ladder>) -> i64 => b.rungs[1].price
struct Mixed {
    fixed: list<i64, 2>
    growing: list<i64>
    tags: set<str>
    sizes: dict<str, i64>
}
fn first(m: atomic<Mixed>) -> i64 => m.fixed[0]
fn last(m: atomic<Mixed>) -> i64 => m.growing[-1]
fn same(m: atomic<Mixed>) -> atomic<Mixed> => m
fn element(xs: atomic<list<Level>>) -> Level => xs[0]
fn priced(xs: atomic<list<Level>>) -> i64 => xs[-1].price
fn same_marks(xs: atomic<list<i64>>) -> atomic<list<i64>> => xs

test branches {
    assert eval chosen(on: [true, false], a: [Book(side: Side.buy, levels: [1, 2]), _], b: [Book(side: Side.buy, levels: [3, 4]), _]) == [2, 4]
}
test captured { assert eval guarded([1, 2]) == [1, 2] }
test entries {
    assert eval entry(books: [{\"a\": Book(side: Side.buy, note: null, levels: [1, 2])}], key: [\"a\"]) == [2]
    assert eval in_node(books: [{\"a\": Book(side: Side.buy, note: \"x\", levels: [1, 2])}], key: [\"a\"]) == [\"x\"]
}
test casts { assert eval cast_back([Packet<i64>(value: 1, levels: [5, 6])]) == [5] }
test applications {
    assert eval two([Packet<i64>(value: 1, levels: [5, 6])], [Packet<str>(value: \"s\", levels: [7, 8])]) == [(1, \"s\")]
}
test collections_in_an_atomic {
    assert eval first([Mixed(fixed: [1, 2], growing: [3, 4], tags: {\"a\",}, sizes: {\"b\": 3})]) == [1]
    assert eval last([Mixed(fixed: [1, 2], growing: [3, 4], tags: {\"a\",}, sizes: {\"b\": 3})]) == [4]
    assert eval same([Mixed(fixed: [1, 2], growing: [], tags: {\"a\", \"c\"}, sizes: {\"b\": 3, \"d\": 4})]) == [Mixed(fixed: [1, 2], growing: [], tags: {\"c\", \"a\"}, sizes: {\"d\": 4, \"b\": 3})]
    assert raises(\"value.index_out_of_range\") {
        eval last([Mixed(fixed: [1, 2], growing: [], tags: {\"a\",}, sizes: {:})])
    }
}
test elements_of_an_atomic_list {
    assert eval element([[Level(price: 1), Level(price: 2)], [Level(price: 1)]]) == [Level(price: 1), Level(price: 1)]
    assert eval priced([[Level(price: 1), Level(price: 2)], [Level(price: 5)]]) == [2, 5]
    assert eval same_marks([[1, 2], [1, 2], []]) == [[1, 2], [1, 2], []]
}
test lists_of_structs {
    assert eval rungs([Level(price: 1)], [Level(price: 2)]) == [2]
    assert eval wide([Ladder(rungs: [Level(price: 3), Level(price: 4)]), Ladder(rungs: [Level(price: 3), Level(price: 4)])]) == [4, 4]
}
";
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
