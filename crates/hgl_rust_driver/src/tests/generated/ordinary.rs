//! Ordinary values that hold others, in value functions, hooks and assertions.

use super::*;

/// UNIT-2, UNIT-7, UNIT-13, GEN-2, OPS-2: a struct and a constant of another module, a
/// computed constant that is a default, a generic struct, a dictionary of sets, and a list
/// in a tuple in a list.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn ordinary_values_compile_in_the_other_places() {
    let types = "module types
export struct Rate {
    name: str
    factor: f64
}
export const fn rate(factor: f64) -> Rate => Rate(factor: factor, name: \"r\")
export const HOUSE: Rate = rate(1.0 + 1.0)
";
    let source = "module m
use types as t
struct Box<T> { value: T }
const STEP: i64 = 1 + 1
const fn offset(x: i64, by: i64 = STEP) -> i64 => x + by
const fn boxed(x: i64) -> Box<i64> => Box<i64>(value: x)
const fn opened(b: Box<i64>) -> i64 => b.value
const fn house(x: f64) -> f64 => x * t::HOUSE.factor
const fn groups(a: str, b: str) -> dict<str, set<str>> => {\"g\": {a, b}}
const fn named(x: i64) -> tuple<i64, str> => (x, \"n\")
const fn rows(x: i64) -> list<tuple<i64, list<i64>>> => [(x, [x, x + 1]), (0, [])]
const fn last_of(xs: list<tuple<i64, list<i64>>>) -> i64 => xs[0][1][-1]
const fn alike(a: delta<dict<i64, i64>>, b: delta<dict<i64, i64>>) -> bool => a == b
fn repeats(book: dict<i64, i64>) -> bool {
    when { return alike(delta_value(book), delta<dict<i64, i64>>(updated: {2: 2, 1: 1})) }
}
struct Rungs {
    size: i64
    steps: list<i64, 2>
}
fn climbed(x: i64) -> i64 {
    when {
        let rungs = Rungs(size: x, steps: [x, x + 1])
        let first = t::Rate(name: \"a\", factor: 2.0)
        let all: list<Rungs> = [rungs, rungs]
        var sum = rungs.steps[1] + rungs.size + len(first.name)
        for held in all { sum += held.steps[0] }
        return sum
    }
}
fn shifted(x: i64) -> i64 => offset(x)
test values {
    assert offset(1) == 3
    assert opened(boxed(4)) == 4
    assert boxed(4) == boxed(4)
    assert house(3.0) == 6.0
    assert t::rate(2.0) == t::HOUSE
    assert groups(\"a\", \"b\") == groups(\"b\", \"a\")
    assert !(groups(\"a\", \"b\") == groups(\"a\", \"a\"))
    assert named(1) == (1, \"n\") && named(1) != named(2)
    assert rows(2) == rows(2)
    assert last_of(rows(2)) == 3
}
test wired { assert eval shifted([1, 2]) == [3, 4] }
test changes { assert eval repeats([{1: 1, 2: 2}, {1: 1, 2: 3}]) == [true, false] }
test rows_of_a_node { assert eval climbed([1]) == [6] }
";
    let directory = scratch();
    let made = record(directory.path(), &[("types.hgl", types), ("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::values\npassed\n\
         test m::wired\neval 44\ncell 0 3\ncell 1 4\nended\npassed\n\
         test m::changes\neval 45\ncell 0 true\ncell 1 false\nended\npassed\n\
         test m::rows_of_a_node\neval 46\ncell 0 6\nended\npassed\n"
    );
}

/// OPS-2, GEN-2, GEN-16: the instance of a generic function of one module calls the `==`
/// of another that it does not import, and Cargo builds the three crates.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_instance_calls_a_crate_that_its_module_does_not_import() {
    let directory = scratch();
    let files = [
        (
            "lower.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/callbacks/lower.hgl"),
        ),
        (
            "grades.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/callbacks/grades.hgl"),
        ),
        (
            "client.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/callbacks/client.hgl"),
        ),
    ];
    assert_eq!(
        record(directory.path(), &files),
        "target hgl-rust\ntest client::through\npassed\ntest client::whole\npassed\n"
    );
}

/// EXPR-7, EXPR-9, EXPR-18, ERR-6, UNIT-13. Exercise repeated reads and
/// appends at the sizes of #4830, including a snapshot before an append.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn repeated_reads_and_appends_keep_their_values() {
    let limits = (0..1024)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let source = r#"module repeated
const LIMITS: list<i64> = [LIMIT_VALUES]
const fn limit(i: i64) -> i64 => LIMITS[i]
const fn listed(n: i64) -> str {
    var text = ""
    for i in 0..<n { text += "x" }
    let before = text
    text += text
    return before + text
}
const fn total(d: dict<i64, i64>) -> i64 {
    var sum = 0
    for k, v in d { sum += d[k] }
    return sum
}
const fn lookup(d: dict<i64, i64>, i: i64) -> i64 => d[i]
fn held(x: i64) -> rolling_window<i64, 8192, 1> { when { return x } }
fn newest(w: rolling_window<i64, 8192, 1>) -> i64 { when all_valid(w) { return w[-1] } }
export fn latest(x: i64) -> i64 => newest(held(x))
test t { assert limit(-1) == 1023 }
"#
    .replace("LIMIT_VALUES", &limits);
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), &source).output;
    run_probe(
        directory.path(),
        &mut output,
        r#"
fn main() {
    assert_eq!(repeated::listed(10000).unwrap().as_str(), "x".repeat(30000));
    assert_eq!((0..1024).map(|i| repeated::limit(i).unwrap()).sum::<i64>(), 523776);
    assert_eq!(repeated::limit(-1).unwrap(), 1023);
    let entries = (0..2000).map(|i| (i, i)).collect();
    assert_eq!(repeated::total(entries).unwrap(), 1999000);
    let d = hgl_engine::collections::dict(vec![(1, 2), (1, 3)]);
    assert_eq!(repeated::lookup(d.clone(), 1).unwrap(), 3);
    assert_eq!(repeated::lookup(d, 2).unwrap_err().code, "value.missing_key");

    // END-9, EXPR-7. Each arrival is the newest while the window fills.
    use hgl_engine::{Driver, Next, Run, Wiring};
    let mut wiring = Wiring::new();
    let input = wiring.replay((1..=8192).map(|t| (t - 1, t)).collect());
    let result = repeated::latest(&mut wiring, input);
    wiring.result(result);
    let mut run = Run::start(&wiring.plan().into(), 1, 8193).unwrap();
    for tick in 1..=8192 {
        assert_eq!(run.next(Driver::Simulation), Next::Cycle(tick));
        run.cycle(tick).unwrap();
        assert_eq!(run.root().result::<i64>().unwrap().value(), Some(&tick));
    }
    run.end().unwrap();
}
"#,
    );
}

/// OPS-14, COLL-11. Set insertion order inside a dictionary value is immaterial.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn sets_inside_dictionary_values_compare_by_membership() {
    let source = r#"module m
struct Group { members: set<i64> }
struct Book { entries: dict<str, Group> }
test nested_sets {
    let a = Book(entries: {"x": Group(members: {1, 2})})
    let b = Book(entries: {"x": Group(members: {2, 1})})
    let c = Book(entries: {"x": Group(members: {2, 3})})
    assert a == b
    assert !(a == c)
}
"#;
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(made, "target hgl-rust\ntest m::nested_sets\npassed\n");
}

/// CTRL-5, CTRL-10, CTRL-16, CTRL-17, FN-7: blocks that stand as statements of a value
/// function, and loops over a pack and over the fields of a struct.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn blocks_and_unrolled_loops_of_value_functions_run() {
    let source = r#"module m
struct Point {
    x: i64
    y: i64
}
struct Nothing {}
const fn count<...Ts>(items: ...Ts) -> i64 {
    var n = 0
    for k in arg_keys(Ts) { n += 1 }
    return n
}
const fn first_key<...Ts>(items: ...Ts) -> i64 {
    for k in arg_keys(Ts) { return 5 }
    return -1
}
const fn total(p: Point) -> i64 {
    var n = 0
    for name, v in p { n = n * 10 + v }
    return n
}
const fn until_y(p: Point) -> i64 {
    for name, v in p {
        if name == "y" { return v }
    }
    return 0
}
const fn held(x: i64) -> i64 {
    var p = Point(x: x, y: 2)
    var n = 0
    for name, v in p {
        p = Point(x: 50, y: 60)
        n += v
    }
    return n
}
const fn none(e: Nothing) -> i64 {
    var n = 3
    for name in e { n = 0 }
    return n
}
const fn inner_names(x: i64) -> i64 {
    var n = x
    {
        n += 1
        {
            let y = 40
            n += y
        }
    }
    {
        let y = 3
        n = n * 10 + y
    }
    return n
}
fn hooked(p: Point) -> i64 {
    when all_valid(p) {
        var n = 0
        for name, v in p {
            if name == "y" { n += v * 10 } else { n += v }
        }
        return n
    }
}
const fn leaves(x: i64) -> i64 {
    {
        { if x > 0 { return 1 } }
    }
    { return 2 }
}
const fn built(x: str) -> str {
    var text = x
    { text += "b" }
    return text
}
test blocks {
    assert count() == 0
    assert count(1, true, "a") == 3
    assert first_key() == -1
    assert first_key(true) == 5
    assert total(Point(x: 1, y: 2)) == 12
    assert until_y(Point(x: 1, y: 2)) == 2
    assert held(1) == 3
    assert none(Nothing()) == 3
    assert inner_names(1) == 423
    assert eval hooked([Point(x: 1, y: 2)]) == [21]
    assert leaves(1) == 1
    assert leaves(0) == 2
    assert built("a") == "ab"
}
"#;
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", source)]);
    // The test's one `eval` is on line 86 of its source (docs/architecture/runner.md).
    assert_eq!(
        made,
        "target hgl-rust\ntest m::blocks\neval 86\ncell 0 21\nended\npassed\n"
    );
}

/// CTRL-15, CTRL-16: the part of the audit records example that loops over the fields of a
/// trade and the names of a row.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_audit_records_example_writes_its_fields() {
    let source = include_str!("../../../../../examples/audit-records/audit_fields.hgl");
    record(scratch().path(), &[("audit_fields.hgl", source)]);
}

/// IDX-4, IDX-10, OPS-7, TEN-1 to TEN-9, TST-4: core's natives for slices, dictionary reads,
/// the numbers of an enum and tenors, with their failures. A node keeps a tenor, and the
/// record has each date as its literal.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn natives_of_core_compile_and_run() {
    let expected = r#"target hgl-rust
test m::enums
passed
test m::dictionaries
passed
test m::tenors
passed
test m::slices
passed
test m::cells
eval 62
cell 0 @2026-03-01
cell 2 @2026-03-02
ended
passed
test m::numbers
eval 63
cell 0 -4
cell 1 7
ended
passed
test m::names
eval 64
cell 0 "sell"
ended
passed
test m::members
eval 65
cell 0 Side.last
ended
passed
test m::heads
eval 66
cell 0 "n"
cell 1 "x"
cell 2 ""
ended
passed
"#;
    let directory = scratch();
    assert_eq!(record(directory.path(), &[("m.hgl", NATIVES)]), expected);
}

/// TST-14, UNIT-8, IDX-4, IDX-10, OPS-7, TEN-1 to TEN-9. The program of the test before
/// this one checks, and the target writes it. `step` of `cut` follows parameters that may be
/// omitted, so it has a default.
#[test]
fn natives_of_core_are_written() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, NATIVES).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// What `natives_of_core_compile_and_run` runs.
const NATIVES: &str = r#"module m
enum Side { buy = -4, sell, last = 7 }
const fn read(n: i64) -> result<Side, error> => convert<Side>(n)
const fn code_of(n: i64) -> str? {
    let side = read(n)
    if is_err(side) { return side.error.code }
    return null
}
const fn whole(x: f64, rounding: Rounding) -> i64 =>
    convert<i64>(x, rounding: rounding, invalid: .fail)
const fn octets(n: i64, size: i64) -> bytes =>
    convert<bytes>{size: size, invalid: .fail}(n)
const fn rows(book: dict<str, list<i64>>, id: str) -> list<i64> => get(book, id)
const fn held(book: dict<str, i64?>, id: str) -> bool => is_ok(get(book, id))
const fn above(a: set<i64>, b: set<i64>) -> bool => a > b
const fn sum(a: tenor, b: tenor) -> tenor => a + b
const fn cut(text: str, begin: i64?, end: i64?, step: i64 = 1) -> str => text[begin:end:step]
fn kept(x: date) -> date {
    state by: tenor = 1M
    when {
        by = by + 1D
        return x + by
    }
}
fn number(side: Side) -> i64 => convert<i64>(side)
fn name(side: Side) -> str => convert<str>(side)
fn forced(n: i64) -> Side => convert<Side>(n, invalid: .fail)
fn head(text: str) -> str => slice(text, 0, 1)
test enums {
    assert convert<i64>(Side.sell) == -3
    assert convert<Side>(7, invalid: .fail) == Side.last
    assert is_ok(read(-3)) && code_of(-4) == null
    assert code_of(0) == "convert.invalid"
    assert raises("convert.invalid") { convert<Side>(1, invalid: .fail) }
    assert convert<i64>(CmpResult.unordered) == 3
    assert whole(2.5, .half_even) == 2 && whole(2.5, .half_up) == 3
    assert convert<i64>(octets(258, 2)) == 258
    assert raises("convert.invalid") { octets(258, 1) }
}
test dictionaries {
    assert rows({"a": [1, 2]}, "a") == [1, 2]
    assert raises("value.missing_key") { rows({"a": [1, 2]}, "b") }
    assert held({"a": null}, "a") && !held({"a": null}, "b")
    let gone = get({"a": 1}, "b")
    if is_err(gone) { assert gone.error.message == "the dictionary has no value for the key" }
    assert is_ok(get(key: "a", store: {"a": 1}))
    assert above({1, 2}, {3,}) && !above({1, 2}, {2, 1})
    assert ("a", 1) in {"a": 1} && !(("a", 2) in {"a": 1})
}
test tenors {
    assert sum(6M, 6M) == 1Y && convert<str>(sum(1M, 13D)) == "1M1W6D"
    assert raises("tenor.mixed_units") { sum(1M, 1B) }
    assert @2026-01-31 + 1M == @2026-02-28
    assert @2026-01-02 + 1B == @2026-01-05
}
test slices {
    assert cut("née", null, 2, 1) == "né" && cut("née", null, null, -1) == "eén"
    assert cut("née", -1, null, 1) == "e"
    assert slice{closed: .both}(convert<bytes>("PING"), 1, 2) == convert<bytes>("IN")
    assert raises("numeric.out_of_range") { cut("", null, null, 0) }
}
test cells { assert eval kept([@2026-01-31, _, @2026-01-31]) == [@2026-03-01, _, @2026-03-02] }
test numbers { assert eval number([Side.buy, Side.last]) == [-4, 7] }
test names { assert eval name([Side.sell]) == ["sell"] }
test members { assert eval forced([7]) == [Side.last] }
test heads { assert eval head(["née", "x", ""]) == ["n", "x", ""] }
"#;

/// TYPE-2, NATIVE-7 (#5738): `time_after_midnight`, which the pinned core does not declare
/// yet, in value code and for a connection. A duration of a day or more, or below zero, fails.
/// Its declaration stands beside the pinned core: see [`Checked::prepare_beside_core`].
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_time_after_midnight_compiles_and_runs() {
    let expected = "target hgl-rust
test m::times
passed
test m::clocks
eval 8
cell 0 @00:00
cell 1 @09:30
ended
passed
";
    let directory = scratch();
    let root = directory.path().join("hgl");
    write_files(&root, &TIMES);
    let args = arguments(&root, &directory.path().join("w"));
    let checked = Checked::prepare_beside_core(&args);
    let (outcomes, record) = recorded_of(&args, checked, directory.path());
    let said: Vec<_> = outcomes.iter().map(said).collect();
    assert_eq!(said, ["passed"; 2]);
    assert_eq!(record, expected);
}

/// TYPE-2, NATIVE-7, UNIT-11 (#5920). The program of the test before this one checks beside
/// the pinned core, and the target writes both of its tests.
#[test]
fn a_time_after_midnight_is_written() {
    let directory = scratch();
    let root = directory.path().join("hgl");
    write_files(&root, &TIMES);
    let checked = Checked::prepare_beside_core(&arguments(&root, &root));
    let cases = ["m::clocks", "m::times"].map(|name| (name.to_owned(), None));
    assert_eq!(executable_cases_of(checked), Ok(cases.into()));
}

/// What `a_time_after_midnight_compiles_and_runs` runs, with its part of core.
const TIMES: [(&str, &str); 2] = [
    (
        "m.hgl",
        r#"module m
test times {
    assert day_time(0us) == @00:00 && day_time(9h + 30m) == @09:30
    assert day_time(24h - 1us) == @23:59:59.999999
    assert raises("numeric.out_of_range") { day_time(24h) }
    assert raises("numeric.out_of_range") { day_time(-1us) }
}
test clocks { assert eval day_times([0us, 9h + 30m]) == [@00:00, @09:30] }
"#,
    ),
    (
        "times.hgl",
        "module core part times
native const fn time_after_midnight(since: duration) -> time

export const fn day_time(since: duration) -> time => time_after_midnight(since)
export fn day_times(since: duration) -> time => time_after_midnight(since)
",
    ),
];

/// TYPE-5, TYPE-7, TYPE-24, EXPR-2, EXPR-17, IDX-8 (#5306): fields left out, lists made by a
/// loop, properties of scalars and members made from a value, in value functions, hooks, a
/// source and assertions, with the order of their failures.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn defaults_loops_and_properties_compile_and_run() {
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", FORMS)]);
    assert_eq!(made.matches("\npassed\n").count(), 6, "{made}");
}

/// TST-14, TYPE-5, TYPE-7, EXPR-17, IDX-8. The program of the test before this one checks,
/// and the target writes all of it.
#[test]
fn defaults_loops_and_properties_are_written() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, FORMS).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// TYPE-7, UNIT-11: a user's enum named `CmpResult` works with a supplied minimal core.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_enum_named_as_cores_comparison_compiles_and_runs() {
    let core = "module core\n";
    let source = r#"module m
enum CmpResult { a, b, c, d, e }
const fn pick(s: str) -> CmpResult => CmpResult(s)
const fn is_e(of: CmpResult) -> bool {
    switch of {
        case CmpResult.e: return true
        default: return false
    }
}
test members {
    assert is_e(pick("e")) && !is_e(pick("a"))
    assert raises("enum.no_member") { pick("f") }
}
"#;
    let directory = scratch();
    let made = record(directory.path(), &[("core.hgl", core), ("m.hgl", source)]);
    assert_eq!(made.matches("\npassed\n").count(), 1, "{made}");
}

/// What `defaults_loops_and_properties_compile_and_run` runs.
const FORMS: &str = r#"module m
enum Side { buy = 4, sell = 7 }
const fn zero() -> i64 => 0
const fn past(xs: list<i64>) -> i64 => xs[9]
struct Quote {
    bid: f64 = 1.5
    note: str?
    tags: list<i64> = [for i in 0..<3: i * i]
}
abstract struct Slow { speed: i64 = 1 }
struct Steady: Slow {}
struct Fast: Slow { speed = 3 }
struct Box<T> {
    value: T
    more: list<T> = []
}
struct Checked {
    first: i64
    second: i64 = 1 // zero()
}
struct S {
    xs: list<i64, 2> = pair()
    n: i64
}
struct Grid {
    called: list<list<i64, 2>, 2> = grid()
    written: list<tuple<i64, i64>, 2> = [(1, 2), (3, 4)]
    mixed: tuple<list<i64, 2>, i64> = ([5, 6], 7)
    n: i64
}
struct Pair {
    a: i64
    b: i64 = {
        let one = 1
        one + 1
    }
}
const fn squares(n: i64) -> list<i64> => [for i in 0..<n: i * i]
const fn fixed(by: i64) -> list<i64, 3> => [for i in 0..<3: i * by]
const fn pair() -> list<i64, 2> => [1, 2]
const fn grid() -> list<list<i64, 2>, 2> => [[1, 2], [3, 4]]
const fn of_set(s: set<i64>) -> list<i64> => [for x in s: x + 1]
const fn of_dict(d: dict<str, i64>) -> list<i64> => [for k, v in d: v]
const fn nested(n: i64) -> list<list<i64>> => [for row in [for i in 0..<n: [i, i + 1]]: [for x in row: x * 2]]
const fn shares(xs: list<i64>) -> list<i64> => [for x in xs: 6 // x]
const fn cut(xs: list<i64>) -> list<i64> => xs[0:2]
const fn year(d: datetime) -> i64 => d.year
const fn micros(t: time) -> i64 => t.hour * 100 + t.minute + t.second + t.microsecond
const fn side(n: i64) -> Side => Side(n)
const fn named(n: str) -> Side => Side(n)
fn quoted(x: f64) -> f64 {
    when {
        let q = Quote(note: "a")
        return q.bid + x
    }
}
fn made(x: i64) -> Pair { when { return Pair(a: x) } }
fn total(p: Pair) -> i64 { when all_valid(p) { return p.a + p.b } }
fn both(x: i64) -> i64 => total(made(x))
fn row(x: i64) -> list<i64, 2> { when { return [for i in 0..<2: x + i] } }
fn second(xs: list<i64, 2>) -> i64 { when all_valid(xs) { return xs[1] } }
fn walked(x: i64) -> i64 => second(row(x))
fn pair_rows(x: i64) -> list<tuple<i64, i64>, 2> {
    when { return [for i in 0..<2: (x, i)] }
}
fn defaulted(x: i64) -> S { when { return S(n: x) } }
fn gridded(x: i64) -> Grid { when { return Grid(n: x) } }
fn day(d: date) -> i64 { when { return d.day } }
fn rows(const n: i64) -> list<i64, 2> {
    let first: list<i64, 2> = [for i in 0..<2: i + n]
    yield 1us: [for i in 0..<2: i * n]
    yield 1us: first
}
test defaults {
    let q = Quote()
    assert q.bid == 1.5 && q.note == null && q.tags == [0, 1, 4]
    assert Steady().speed == 1 && Fast().speed == 3
    assert Box<i64>(value: 1).more == [] && Box<str>(value: "a").value == "a"
    assert Checked(second: 5, first: 1).second == 5
    assert S(n: 3).xs == [1, 2]
    assert raises("value.index_out_of_range") { Checked(first: past([1])) }
    assert raises("numeric.division_by_zero") { Checked(first: 1) }
}
test loops {
    assert squares(4) == [0, 1, 4, 9] && squares(0) == [] && squares(-1) == []
    assert fixed(2) == [0, 2, 4]
    assert of_set({4,}) == [5] && of_dict({"a": 2}) == [2]
    assert nested(2) == [[0, 2], [2, 4]]
    assert shares([1, 2]) == [6, 3] && cut([5, 6, 7]) == [5, 6]
    assert raises("numeric.division_by_zero") { shares([1, 0]) }
}
test properties {
    assert year(@2024-12-31T23:30Z) == 2024 && (@2024-02-29).month == 2
    assert micros(@09:30:05.000012) == 947
    assert convert<bytes>("ab").is_contiguous
}
test members {
    assert side(7) == Side.sell && named("buy") == Side.buy
    assert raises("enum.no_member") { side(5) }
    assert raises("enum.no_member") { named("BUY") }
}
test hooks {
    assert eval quoted([1.0]) == [2.5]
    assert eval both([1, 2]) == [3, 4]
    assert eval walked([1, 5]) == [2, 6]
    assert eval pair_rows([7]) == [[(7, 0), (7, 1)]]
    assert eval defaulted([4]) == [S(n: 4)]
    assert eval gridded([4]) == [Grid(n: 4)]
    assert eval day([@2024-02-29]) == [29]
}
test sources { assert eval rows(n: 3) == [_, [0, 3], [3, 4]] }
"#;
