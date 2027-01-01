//! `reduce`, by the record that both targets give, over dictionaries, which hgraph does
//! not fold yet (#370), and by what it costs.

use super::*;

/// The generated file of `module m`.
const MODULE: &str = "crates/m/src/lib.rs";

/// RED-1 to RED-3, RED-5, RED-6, RED-9, FN-14, ERR-1: over lists of a fixed size. The test
/// `reductions_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn fixed_reductions_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/reductions.hgl"),
        include_str!("../../../tests/goldens/reductions.txt"),
    );
}

/// RED-1 to RED-4, RED-6, RED-7, MAP-10, FN-14: over the values of a dictionary, with a
/// native, a value function, a node and a graph as the function.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn dictionaries_are_reduced() {
    let source = "module m
const fn plus(a: i64, b: i64) -> i64 => a + b
const fn larger(a: str, b: str) -> str => if a < b { b } else { a }
const fn ratio(a: i64, b: i64) -> i64 => a // b
fn counted(a: i64, b: i64) -> i64 {
    state n: i64 = 0
    when valid(a, b) {
        n += 1
        return a + b + n * 100
    }
}
fn divided(a: i64, b: i64) -> i64 { when valid(a, b) { return a // b } }
fn above(x: i64, const low: i64) -> i64 { when valid(x) { if x > low { return x } } }
fn doubled(x: i64) -> i64 { when valid(x) { return x * 2 } }
fn row(x: i64) -> dict<i64, i64> {
    inject out
    when valid(x) {
        out[x] = x
        out[x + 1] = 1
    }
}

fn total(book: dict<str, i64>) -> i64 => reduce(add_, book)
fn total_of(book: dict<i64, i64>) -> i64 => reduce{associative: true, commutative: true}(plus, book)
fn total_from(book: dict<str, i64>, zero: i64) -> i64 => reduce(add_, book, zero)
fn total_or(book: dict<str, i64>, zero: i64?) -> i64 => reduce(add_, book, zero)
fn total_or_null(book: dict<str, i64>) -> i64 => reduce(add_, book, null)
fn pair_or(a: i64, b: i64, zero: i64?) -> i64 => reduce(add_, [a, b], zero)
fn pair_or_null(a: i64, b: i64) -> i64 => reduce(add_, [a, b], null)
fn total_or_seven(book: dict<str, i64>) -> i64 => reduce(add_, book, 7)
fn product(book: dict<str, f64>) -> f64 => reduce(mul_, book, 1.0)
fn last(book: dict<i64, str>) -> str => reduce{associative: true, commutative: true}(larger, book)
fn steps(book: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(counted, book)
fn shared(book: dict<str, i64>, extra: i64) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + b + extra, book)
fn shared_from(book: dict<str, i64>, extra: i64, zero: i64) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + b + extra, zero: zero, items: book)
fn offset(book: dict<str, i64>, const by: i64) -> i64 =>
    reduce{associative: true, commutative: true}(fn(a: i64, b: i64) => a + b + by, book)
fn ratios(book: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(ratio, book)
fn divisions(book: dict<str, i64>) -> i64 => reduce{associative: true, commutative: true}(divided, book)
fn of_a_map(book: dict<str, i64>, const low: i64) -> i64 => reduce(add_, map(above, book, low), 0)
fn steps_of_a_map(book: dict<str, i64>) -> i64 =>
    reduce{associative: true, commutative: true}(counted, map(doubled, book))
fn in_a_member(book: dict<str, i64>) -> dict<str, i64> =>
    map(fn(x: i64) => reduce(add_, row(x)), book)
fn in_a_branch(on: bool, book: dict<str, i64>) -> i64 =>
    if on { reduce{associative: true, commutative: true}(counted, book) } else { 0 }

test members {
    assert eval total([{\"a\": 1}, delta<dict<str, i64>>(updated: {\"b\": 2}), delta<dict<str, i64>>(updated: {\"c\": 4}, removed: {\"a\",}), delta<dict<str, i64>>(removed: {\"b\", \"c\"})])
        == [1, 3, 6, _]
    assert eval total([_, {:}, {\"a\": 1}]) == [_, _, 1]
    assert eval total_of([{1: 1, 2: 2, 3: 3, 4: 4, 5: 5, 6: 6, 7: 7, 8: 8}, delta<dict<i64, i64>>(updated: {1: 10, 8: 80}), delta<dict<i64, i64>>(updated: {9: 9}, removed: {4,})])
        == [36, 117, 122]
    assert eval product([{\"a\": 2.0, \"b\": 4.0}, {:}]) == [8.0, 1.0]
    assert eval last([{1: \"x\", 2: \"z\", 3: \"y\"}, delta<dict<i64, str>>(removed: {2,})]) == [\"z\", \"y\"]
}
test identities {
    assert eval total_from([{:}, {\"a\": 1}, {:}], [10, _, _]) == [10, 1, 10]
    assert eval total_from([{\"a\": 1}, _], [10, 20]) == [1, _]
    assert eval total_or([{:}, _, {\"a\": 2}], [null, 5, _]) == [_, 5, 2]
    assert eval total_or([{:}, _, _], [5, null, 6]) == [5, _, 6]
    assert eval total_or_null([{:}, {\"a\": 1}, {:}]) == [_, 1, _]
    assert eval pair_or([_, _, _, 2], [_, _, _, 3], [5, null, 6, _]) == [5, _, 6, 5]
    assert eval pair_or_null([_, 2], [_, _]) == [_, 2]
    assert eval total_or_seven([{:}, {\"a\": 2, \"b\": 3}]) == [7, 5]
}
test graphs {
    assert eval steps([{\"a\": 1, \"b\": 5}, delta<dict<str, i64>>(updated: {\"a\": 2}), delta<dict<str, i64>>(removed: {\"b\",}), delta<dict<str, i64>>(updated: {\"b\": 6})])
        == [106, 207, 2, 108]
    assert eval shared([{\"a\": 1, \"b\": 2, \"c\": 3}, _], [10, 100]) == [26, 206]
    assert eval shared_from([{:}, {\"a\": 1, \"b\": 2}], [10, _], [4, _]) == [4, 13]
    assert eval offset([{\"a\": 1, \"b\": 2}], 5) == [8]
}
test maps {
    assert eval of_a_map([{\"a\": 1, \"b\": 2}, delta<dict<str, i64>>(updated: {\"b\": 9}), delta<dict<str, i64>>(updated: {\"a\": 7}), delta<dict<str, i64>>(removed: {\"b\",})], 5)
        == [0, 9, 16, 7]
    assert eval steps_of_a_map([{\"a\": 1, \"b\": 5}, delta<dict<str, i64>>(updated: {\"a\": 2})]) == [112, 214]
}
test places {
    assert eval in_a_member([{\"a\": 1, \"b\": 5}]) == [{\"a\": 2, \"b\": 6}]
    assert eval in_a_branch([true, false, true], [{\"a\": 1, \"b\": 2}, _, _]) == [103, 0, 103]
}
test failures {
    assert raises(\"numeric.division_by_zero\") { eval ratios([{\"a\": 0, \"b\": 0}]) }
    assert raises(\"numeric.division_by_zero\") { eval divisions([{\"a\": 0, \"b\": 0}]) }
}
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// RED-4, END-6: the rows of the cheat sheet on a dictionary that is folded and on the time of
/// a position of a growing list. `hgl_cli` holds hgraph to refusing the same source, and this
/// runs it. The other tests of the file are of forms that neither writes.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_cheat_sheets_rows_of_this_target_alone_run() {
    let sheet = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../docs/cheat-sheet");
    let source = fs::read_to_string(sheet.join("not_yet_run.hgl")).unwrap();
    let directory = scratch();
    let (_, record) = ran(directory.path(), &[("not_yet_run.hgl", &source)]);
    passes(&record, "sheet.not_yet_run::values_of_a_dictionary");
    passes(
        &record,
        "sheet.not_yet_run::a_position_of_the_result_is_asked",
    );
}

/// RED-4, RED-6: the total of a book that the README of the positions example shows, as it
/// is shown.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_positions_example_totals_its_book() {
    let example = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/positions");
    let readme = fs::read_to_string(example.join("README.md")).unwrap();
    let readme = readme.replace("\r\n", "\n");
    let shown: Vec<_> = readme
        .split("```hgl no-run\n")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once("```")?.0))
        .filter(|code| code.contains("total_exposure"))
        .collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    let source = format!("module book\n{}", shown.join("\n"));
    let directory = scratch();
    let record = record(directory.path(), &[("book.hgl", &source)]);
    passes(&record, "book::total_exposure_follows_each_instrument");
}

/// The test `name` is in `record`, and passed.
fn passes(record: &str, name: &str) {
    let (_, ours) = record.split_once(&format!("test {name}\n")).unwrap();
    let ours = ours.split("test ").next().unwrap();
    assert!(ours.ends_with("\npassed\n"), "{record}");
}

/// RED-3, G3: on generated code a reduction by a value function takes at most 16 bytes a
/// key and allocates nothing for a change. One change calls a value function or a node no more
/// often than the tree has levels, and a burst calls it once for each pair above a change.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_change_calls_the_function_once_a_level() {
    let source = "module m
const fn plus(a: i64, b: i64) -> i64 => a + b
fn joined(a: i64, b: i64) -> i64 { when valid(a, b) { return a + b } }
export fn by_value(xs: dict<i64, i64>) -> i64 => reduce{associative: true, commutative: true}(plus, xs)
export fn by_node(xs: dict<i64, i64>) -> i64 => reduce{associative: true, commutative: true}(joined, xs)
export fn while_on(xs: dict<i64, i64>, on: bool) -> i64 => if on { by_value(xs) } else { 0 }
test wired {
    assert eval while_on([{1: 2, 2: 3}], [true]) == [5]
    assert eval by_node([{1: 2, 2: 3}]) == [5]
}
";
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    count_evaluations(&mut output, MODULE, "fn joined(");
    // The value function has no hook. It counts in the same place, in runs of its own.
    let text = &mut emitted(&mut output, MODULE).text;
    let from = text.find("pub fn plus(").unwrap();
    let entry = from + text[from..].find("{\n").unwrap() + 2;
    text.insert_str(
        entry,
        "crate::EVALUATIONS.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);\n",
    );
    output.files.push(File {
        path: "program/src/alloc_count.rs".into(),
        text: include_str!("../../../../../runtime/rust/alloc_count/src/lib.rs").into(),
    });
    run_probe(
        directory.path(),
        &mut output,
        include_str!("../../../tests/goldens/reductions_probe.rs"),
    );
}
