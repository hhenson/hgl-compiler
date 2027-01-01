//! OPS-18 (#5378): core asks whether the `compare_` that a type selects is its
//! own. The pinned core does not ask it yet, so these tests add the private
//! operator to it, with two operators that a program calls to see the answer.

use crate::common::{Checked, check, marked_judging};

/// What core adds: the question, and an operator for each answer. The struct
/// candidate stands in for core's own until the pin has it (OPS-14).
const ASKING: &str = r#"
impl const fn compare_<S>(lhs: S, rhs: S) -> CmpResult
    requires S in struct && !(S in abstract struct)
        && each T in field_types(S) { compare_(T, T) -> CmpResult }
{
    for name in lhs {
        let outcome = getattr_(lhs, name) <=> getattr_(rhs, name)
        if !is_equivalent(outcome) { return outcome }
    }
    return .equivalent
}

operator selects_core_compare<T>(value: T) -> bool
impl const fn selects_core_compare<T>(value: T) -> bool
    requires compare_(T, T) -> CmpResult => true

export operator by_core<T>(value: T) -> str
impl const fn by_core<T>(value: T) -> str
    requires selects_core_compare(T) -> bool => "core"

export operator by_program<T>(value: T) -> str
impl const fn by_program<T>(value: T) -> str
    requires compare_(T, T) -> CmpResult && !selects_core_compare(T) => "program"
"#;

/// Gives `read` the core that asks, with `text` as `m.hgl` beside it.
fn beside(text: &str, read: fn(&[(&str, &str)]) -> Checked) -> Checked {
    let mut files = hgl_analyser::CORE_FILES.to_vec();
    let part = files
        .iter_mut()
        .find(|(name, _)| name.ends_with("/collection_order.hgl"))
        .expect("core orders collections");
    let extended = format!("{}\n{ASKING}", part.1);
    part.1 = &extended;
    files.push(("m.hgl", text));
    read(&files)
}

/// Checks the marks of `text` beside the core that asks ([`marked_judging`]).
fn assert_marked(text: &str) {
    beside(text, marked_judging);
}

/// Checks that `text` is rejected, on its last line alone.
#[track_caller]
fn assert_last_rejected(text: &str) {
    let checked = beside(text, check);
    let last = format!("m.hgl:{}:", text.lines().count());
    assert!(checked.rejected, "{}", checked.report);
    assert!(
        checked
            .judging()
            .all(|finding| finding.at.starts_with(&last)),
        "{}",
        checked.report
    );
}

/// OPS-18, item 4: a type with a `compare_` of the program's is told from one
/// that core compares, for a struct and for a collection. The answer is of the
/// type itself, so a list of such structs is core's.
#[test]
fn the_declaration_of_the_selected_comparison_is_told() {
    assert_marked(
        "module m
enum Side { buy, sell }
struct Quote {
    bid: f64
    ask: f64
}
struct Order { side: Side }
struct Whole { value: f64 }
impl const fn compare_(a: Whole, b: Whole) -> CmpResult => (a.value // 1.0) <=> (b.value // 1.0)
struct Lot { size: i64 }
impl const fn compare_(a: list<Lot>, b: list<Lot>) -> CmpResult => .equivalent

const fn number(x: f64) -> str => by_core(x)
const fn numbers(x: list<f64>) -> str => by_core(x)
const fn quote(x: Quote) -> str => by_core(x)
const fn wholes(x: list<Whole>) -> str => by_core(x)
const fn pair(x: tuple<Whole, f64>) -> str => by_core(x)
const fn lot(x: Lot) -> str => by_core(x)
const fn whole(x: Whole) -> str => by_core(x) #! operator/operator.no_candidate GEN-5
const fn lots(x: list<Lot>) -> str => by_core(x) #! operator/operator.no_candidate GEN-5
const fn order(x: Order) -> str => by_core(x) #! operator/operator.no_candidate GEN-5

const fn own_whole(x: Whole) -> str => by_program(x)
const fn own_lots(x: list<Lot>) -> str => by_program(x)
const fn own_number(x: f64) -> str => by_program(x) #! operator/operator.no_candidate GEN-5
const fn own_quote(x: Quote) -> str => by_program(x) #! operator/operator.no_candidate GEN-5
const fn own_wholes(x: list<Whole>) -> str => by_program(x) #! operator/operator.no_candidate GEN-5
const fn own_order(x: Order) -> str => by_program(x) #! operator/operator.no_candidate GEN-5
",
    );
}

/// OPS-18, TST-1: a `compare_` that a test declares counts in that test, and
/// not in the code of its module.
#[test]
fn a_comparison_of_a_test_counts_in_the_test() {
    assert_marked(
        "module m
struct Local { value: i64 }
const fn outside(x: Local) -> str => by_core(x)
test own_order {
    impl const fn compare_(a: Local, b: Local) -> CmpResult => .equivalent
    assert by_program(Local(value: 1)) == \"program\"
    assert by_core(Local(value: 1)) == \"core\" #! operator/operator.no_candidate GEN-5
}
",
    );
}

/// OPS-18, GEN-7: a body knows the answer for its own `T` only where its
/// `requires` states it. Each call of it is then judged by its own type.
#[test]
fn an_open_type_has_the_answer_its_declaration_states() {
    assert_marked(
        "module m
struct Whole { value: f64 }
impl const fn compare_(a: Whole, b: Whole) -> CmpResult => a.value <=> b.value
const fn stated<T>(x: T) -> str requires by_core(T) -> str => by_core(x)
const fn numbers(x: list<f64>) -> str => stated(x)
const fn whole(x: Whole) -> str => stated(x) #! constraint/requires.unmet GEN-3
",
    );
    assert_last_rejected(
        "module m
const fn unstated<T>(x: T) -> str requires compare_(T, T) -> CmpResult => by_core(x)
",
    );
}

/// OPS-18, GEN-7, GEN-7b: an open size is open too. Core's candidate for a
/// list takes a `list<Lot, N>` of every size, and the program's is the one
/// selected for two lots.
#[test]
fn an_open_size_has_no_answer() {
    let lots = "module m
struct Lot { size: i64 }
impl const fn compare_(a: list<Lot, 2>, b: list<Lot, 2>) -> CmpResult => .equivalent
";
    assert_marked(&format!(
        "{lots}const fn two(x: list<Lot, 2>) -> str => by_core(x) #! operator/operator.no_candidate GEN-5
const fn three(x: list<Lot, 3>) -> str => by_core(x)
const fn own_two(x: list<Lot, 2>) -> str => by_program(x)
const fn own_three(x: list<Lot, 3>) -> str => by_program(x) #! operator/operator.no_candidate GEN-5
"
    ));
    for asked in ["by_core", "by_program"] {
        assert_last_rejected(&format!(
            "{lots}const fn unstated<const N: i64>(x: list<Lot, N>) -> str => {asked}(x)\n"
        ));
    }
}

/// CORE-11, UNIT-10: the question is core's own. An operator of that name in a
/// program asks nothing of `compare_`.
#[test]
fn a_program_declares_an_ordinary_operator_of_that_name() {
    assert_marked(
        "module m
struct Whole { value: f64 }
impl const fn compare_(a: Whole, b: Whole) -> CmpResult => a.value <=> b.value
operator selects_core_compare<T>(value: T) -> bool
impl const fn selects_core_compare<T>(value: T) -> bool
    requires compare_(T, T) -> CmpResult => true
const fn whole(x: Whole) -> bool => selects_core_compare(x)
",
    );
}
