//! The analyser against the rules on a graph's body: composition. Each
//! test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, module};
use hgl_analyser::hir::{Callee, ExprKind, Stmt, ValueCategory};
use hgl_analyser::{DeclarationKind, Role};

/// No lines.
const NONE: [&str; 0] = [];

/// The locals of `name` as `local: type`, with ` (connection)` after one
/// that is a connection and ` (unsettled)` after one that may be.
fn locals(checked: &Checked, name: &str) -> Vec<String> {
    body(checked, name)
        .locals
        .iter()
        .map(|local| {
            let connection = match local.category {
                ValueCategory::Connection => " (connection)",
                ValueCategory::Unsettled => " (unsettled)",
                ValueCategory::Value => "",
            };
            format!("{}: {}{connection}", local.name, local.ty)
        })
        .collect()
}

/// FN-3: "There a temporal parameter, and the result of a temporal or
/// lifted call, is a connection: the argument of a call, the operand of
/// a symbol, a condition, a bound local, or what is returned ... An
/// ordinary value of type T is accepted where composition expects a
/// connection of T, and is wired as a constant". FN-6: a value helper
/// "with temporal arguments in composition is lifted ... All-scalar
/// calls execute directly". EXPR-3: "Initialization fixes a binding's
/// value/connection category". EXPR-4: "Ordinary values and temporal
/// connections remain distinct. A graph binding denotes a connection
/// without reading a payload."
#[test]
fn a_graphs_values_are_connections_or_ordinary_values() {
    let checked = module(concat!(
        "const fn scale(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
        "fn scaled(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
        "fn priced(price: f64, const lots: i64) -> f64 {\n",
        // A value helper given a connection is lifted.
        "    let lifted = scale(price)\n",
        // Given ordinary values alone it is called while the graph is
        // built.
        "    let wired = scale(2.0, 3.0)\n",
        // A temporal function's result is a connection, and `3.0` is
        // wired to its input as a constant.
        "    let nested = scaled(lifted, 3.0)\n",
        // A symbol is its call: `add_` for two `f64`, lifted.
        "    let sum = nested + wired\n",
        "    let fixed = lots * 2\n",
        "    return sum\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "priced"),
        [
            "price: f64 (connection)",
            "lots: i64",
            "lifted: f64 (connection)",
            "wired: f64",
            "nested: f64 (connection)",
            "sum: f64 (connection)",
            "fixed: i64",
        ]
    );
}

/// FN-3: "A composition body calls any function". FN-4: "Composition
/// and eval choose the temporal definition if one exists". GEN-5: "A
/// call in composition selects among all of them ... There, a temporal
/// candidate outranks a value candidate of the same parameter types".
#[test]
fn composition_takes_the_temporal_definition_and_candidate() {
    let checked = module(concat!(
        "fn pair(value: f64) -> f64 => value\n",
        "const fn pair(value: f64) -> f64 => value\n",
        "operator smooth<V>(value: V) -> V\n",
        "impl fn smooth(value: f64) -> f64 => value\n",
        "impl const fn smooth(value: f64) -> f64 => value\n",
        "impl const fn smooth(value: i64) -> i64 => value\n",
        "fn graph(price: f64, count: i64) -> f64 {\n",
        "    let paired = pair(price)\n",
        "    let smoothed = smooth(price)\n",
        // The only candidate for an `i64` is a value one: it is lifted.
        "    let counted = smooth(count)\n",
        "    return smoothed\n",
        "}\n",
        // A value function takes the value definition and candidate.
        "const fn plain(price: f64) -> f64 {\n",
        "    let paired = pair(price)\n",
        "    return smooth(price)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    // The role of what each call of `name`'s statement `index` selects.
    let role = |name: &str, index: usize| {
        let value = match &body(&checked, name).statements[index] {
            Stmt::Declare {
                value: Some(value), ..
            } => value,
            Stmt::Return {
                value: Some(value), ..
            } => value,
            other => panic!("a statement with a value: {other:?}"),
        };
        let ExprKind::Call { callee, .. } = &value.kind else {
            panic!("a call: {:?}", value.kind);
        };
        let (module, declaration) = match callee {
            Callee::Function {
                module,
                declaration,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                ..
            } => (*module, *declaration),
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => {
                panic!("a callee")
            }
        };
        match checked.program.modules[module].declarations[declaration].kind {
            DeclarationKind::Function(role) | DeclarationKind::Implementation(role, _) => role,
            other => panic!("a function or a candidate: {other:?}"),
        }
    };
    assert_eq!(role("graph", 0), Role::Temporal);
    assert_eq!(role("graph", 1), Role::Temporal);
    assert_eq!(role("graph", 2), Role::Value);
    assert_eq!(role("plain", 0), Role::Value);
    assert_eq!(role("plain", 1), Role::Value);
    assert_eq!(
        locals(&checked, "graph")[2..],
        [
            "paired: f64 (connection)",
            "smoothed: f64 (connection)",
            "counted: i64 (connection)",
        ]
    );
}

/// FN-3: "Where a constant is required, a `switch` label, a `const`
/// parameter's argument, a generic argument, a size, or a tuple's
/// index, a connection rejects." GEN-8: what a call gives a generic
/// value parameter is a compile-time constant. EXPR-7's `tuple.index`
/// leaves a tuple's index that is a connection to FN-3 (#1611); a
/// constant outside the tuple stays `tuple.index`.
#[test]
fn a_connection_is_no_constant() {
    let checked = module(concat!(
        "fn sized(value: f64, const size: i64) -> f64 => value\n",
        "const fn window<const width: i64 = 3>(value: f64) -> f64 => value\n",
        "fn graph(price: f64, count: i64, const lots: i64, pair: tuple<f64, f64>) -> f64 {\n",
        "    let fixed = sized(price, lots)\n",
        "    let literal = sized(price, 4)\n",
        // A connection has no value while the graph is built.
        "    let moving = sized(price, count)\n",
        "    let lifted = sized(price, count + 1)\n",
        "    let wide = window(price, width: count)\n",
        "    let first = pair[count]\n",
        "    let next = pair[count + 1]\n",
        "    let past = pair[2]\n",
        // ERR-12, ERR-15: a nullable connection is not read as a tuple index.
        "    let read = pair[maybe_position(count)]\n",
        "    return fixed\n",
        "}\n",
        "fn maybe_position(i: i64) -> i64? => i\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:31 phase/connection.as_constant FN-3",
            "m.hgl:8:31 phase/connection.as_constant FN-3",
            "m.hgl:9:37 type/generic.argument_constant GEN-8",
            "m.hgl:10:22 phase/connection.as_constant FN-3",
            "m.hgl:11:21 phase/connection.as_constant FN-3",
            "m.hgl:12:21 type/tuple.index EXPR-7",
            "m.hgl:13:21 type/type.mismatch ERR-15",
        ]
    );
}

/// CTRL-1: "A wiring-time condition chooses which branch to compose. A
/// temporal condition in composition selects a child graph at runtime."
/// CTRL-13: "In composition the condition of an `if` is a `bool`, an
/// ordinary value or a connection: a `bool?` or any other type rejects.
/// An `if` whose value is used has the one type its branches' values
/// have, and two types reject. It is a connection when its condition is
/// one or either branch's value is ... With no `else`, under a temporal
/// condition it is a connection of `T` that never ticks while the
/// condition is false (CTRL-3): `T`, not `T?`. Under a wiring-time
/// condition a branch that is an ordinary value makes it a `T?` ... and
/// a branch that is a connection makes it a connection of `T`".
#[test]
fn an_if_in_a_graph_is_composed_or_selected() {
    let checked = module(concat!(
        "const fn scale(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
        "fn uses(price: f64, open: bool, const wide: bool, count: i64, maybe: bool?) -> f64 {\n",
        // A wiring-time condition: one branch is composed.
        "    let sized = if wide { scale(price) } else { price }\n",
        "    let fixed = if wide { 1.0 } else { 2.0 }\n",
        // A temporal condition selects at runtime; an ordinary value in
        // a branch is wired as a constant.
        "    let picked = if open { scale(price) } else { price }\n",
        "    let wired = if open { 1.0 } else { 2.0 }\n",
        // With no `else`.
        "    let gated = if open { price }\n",
        "    let some = if wide { 1.0 }\n",
        "    let lone = if wide { price }\n",
        // CTRL-13 and ERR-12: a connection of `bool?` rejects, as do a
        // condition of another type and mismatched branches.
        "    let bad1 = if count { price } else { price }\n",
        "    let from_nullable = if maybe { price } else { price }\n",
        "    let bad3 = if open { price } else { \"text\" }\n",
        "    return picked\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:19 type/type.mismatch CTRL-13",
            "m.hgl:12:28 type/type.mismatch CTRL-13",
            "m.hgl:13:39 type/type.mismatch CTRL-13",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[5..12],
        [
            "sized: f64 (connection)",
            "fixed: f64",
            "picked: f64 (connection)",
            "wired: f64 (connection)",
            "gated: f64 (connection)",
            "some: f64?",
            "lone: f64 (connection)",
        ]
    );
}

/// CTRL-13: with no `else` a branch that is a connection makes the `if`
/// a connection of `T`, under a temporal condition and under a
/// wiring-time one alike. So where a condition is not settled, an
/// operation the graph requires given no connection (GEN-7), the type
/// still is.
#[test]
fn an_unsettled_condition_keeps_a_connections_type() {
    let checked = module(concat!(
        "fn gates<T>(price: f64, const sample: T) -> str requires eq_(T, T) -> bool {\n",
        "    let gated = if eq_(sample, sample) { price }\n",
        "    let fixed = if eq_(sample, sample) { 1.0 }\n",
        "    return gated\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:5:12 type/type.mismatch EXPR-5"]);
    assert_eq!(
        locals(&checked, "gates")[2..],
        ["gated: f64 (connection)", "fixed: _ (unsettled)"]
    );
}

/// CTRL-14: "A `var` keeps the category of its first value (EXPR-3): a
/// connection assigned to one that holds an ordinary value, or the
/// reverse, rejects (EXPR-4). Under a temporal condition a `var`
/// declared before the `if` is assigned in a branch only where it is a
/// connection ... After the `if` the `var` is one connection: the
/// branch's binding while that branch is selected, and the binding it
/// had before for a branch that does not assign it (CTRL-4). With none
/// before, every branch that does not return assigns it."
#[test]
fn a_var_of_a_graph_keeps_its_category() {
    let checked = module(concat!(
        "const fn scale(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
        "fn adjusted(price: f64, rising: bool) -> f64 {\n",
        "    var chosen = price\n",
        "    if rising { chosen = scale(price) }\n",
        "    return chosen\n",
        "}\n",
        // With no binding before, every branch assigns it.
        "fn late(price: f64, rising: bool) -> f64 {\n",
        "    var chosen: f64\n",
        "    if rising { chosen = scale(price) } else { chosen = price }\n",
        "    return chosen\n",
        "}\n",
        "fn clashes(price: f64, rising: bool, const wide: bool) -> f64 {\n",
        "    var level = 1.0\n",
        // An ordinary value to an ordinary value, and under a
        // wiring-time condition.
        "    level = 2.0\n",
        "    if wide { level = 3.0 }\n",
        // A connection to one that holds an ordinary value, and the
        // reverse.
        "    level = price\n",
        "    var held = price\n",
        "    held = 2.0\n",
        // An ordinary value chosen at runtime.
        "    if rising { level = 4.0 }\n",
        // A `var` of the branch itself is the branch's.
        "    if rising {\n",
        "        var inner = 1.0\n",
        "        inner = 2.0\n",
        "    }\n",
        // Assigned in one branch of two, and none before.
        "    var unset: f64\n",
        "    if rising { unset = price }\n",
        "    return unset\n",
        "}\n",
        // One `if` selected at runtime inside another: a `var` of the
        // outer branch is declared before the inner `if`.
        "fn nested(price: f64, rising: bool, open: bool) -> f64 {\n",
        "    if rising {\n",
        "        var level = 1.0\n",
        "        level = 2.0\n",
        "        if open { level = 3.0 }\n",
        "        if open {\n",
        "            var deeper = 1.0\n",
        "            deeper = 2.0\n",
        "        }\n",
        "    }\n",
        "    return price\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:13 type/binding.category CTRL-14",
            "m.hgl:19:12 type/binding.category CTRL-14",
            "m.hgl:20:25 type/binding.category CTRL-14",
            "m.hgl:27:12 name/binding.unassigned EXPR-3",
            "m.hgl:33:27 type/binding.category CTRL-14",
        ]
    );
    assert_eq!(locals(&checked, "late")[2..], ["chosen: f64 (connection)"]);
}

/// EXPR-15: "In a graph, an assignment into a place of a `var` is copy
/// on write. A graph's `var` denotes a connection (EXPR-4), and a field
/// of a connection is no storage: `point.x = price` rebinds `point` to
/// a new connection, which is `point` with its `x` from `price` ... The
/// place, the type of its value, and a compound assignment are as
/// EXPR-3 has them."
///
/// It is an assignment to the `var`, and is held as one: to the `var`'s
/// category (CTRL-14), and to what a loop that makes one child for each
/// member admits (CTRL-15).
#[test]
fn a_place_assigned_in_a_graph_rebinds_its_var() {
    let checked = module(concat!(
        "struct Point {\n    x: f64\n    y: f64\n}\n",
        "fn log_tick(value: f64) {\n    when { }\n}\n",
        // A connection stays one, whatever its place is given: another
        // connection, a compound assignment, an ordinary value.
        "fn shifted(first: Point, price: f64, rising: bool) -> Point {\n",
        "    var point = first\n",
        "    point.x = price\n",
        "    point.y += price\n",
        "    point.y = 2.0\n",
        // In a branch selected at runtime, as the whole `var` is.
        "    if rising { point.x = price }\n",
        "    return point\n",
        "}\n",
        // An ordinary value: its place takes an ordinary value, and a
        // connection would make it one; so would a branch selected at
        // runtime.
        "fn fixed(price: f64, rising: bool) -> f64 {\n",
        "    var point = Point(x: 1.0, y: 2.0)\n",
        "    point.y = 3.0\n",
        "    point.x = price\n",
        "    if rising { point.y = 4.0 }\n",
        "    return price\n",
        "}\n",
        // A `let` and a parameter are read-only all the way down, and
        // the value is of the place's type.
        "fn held(first: Point, price: f64, flag: bool) -> Point {\n",
        "    let kept = first\n",
        "    kept.x = price\n",
        "    first.y = price\n",
        "    var point = first\n",
        "    point.x = flag\n",
        "    return point\n",
        "}\n",
        // An index is part of what the `var` becomes: one that is a
        // connection selects the element as the graph runs.
        "fn indexed(index: i64, const slot: i64, price: f64, levels: list<f64, 2>) -> f64 {\n",
        "    var row = [1.0, 2.0]\n",
        "    row[slot] = 3.0\n",
        "    row[index] = 3.0\n",
        "    row[index] += 1.0\n",
        "    var live = levels\n",
        "    live[index] = price\n",
        "    return price\n",
        "}\n",
        // Members that change: the loop rejects, and its body adds nothing.
        "fn each(first: Point, growing: list<f64>) -> Point {\n",
        "    var point = first\n",
        "    for item in growing {\n",
        "        point.x = item\n",
        "        var inner = first\n",
        "        inner.x = item\n",
        "        log_tick(inner.x)\n",
        "    }\n",
        "    return point\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:20:15 type/binding.category CTRL-14",
            "m.hgl:21:27 type/binding.category CTRL-14",
            "m.hgl:26:5 name/binding.immutable EXPR-3",
            "m.hgl:27:5 name/binding.immutable EXPR-3",
            "m.hgl:29:15 type/type.mismatch EXPR-5",
            // The index that is a connection, and the compound
            // assignment that reads the place it selects.
            "m.hgl:35:9 type/binding.category CTRL-14",
            "m.hgl:36:5 type/binding.category CTRL-14",
            "m.hgl:43:17 type/for.sequence CTRL-15",
        ]
    );
    // The `var` is a connection before and after, and the assignment is
    // kept as one into its place.
    assert_eq!(
        locals(&checked, "shifted")[3..],
        ["point: Point (connection)"]
    );
    let places = body(&checked, "shifted")
        .statements
        .iter()
        .filter(|statement| matches!(statement, Stmt::AssignPlace { .. }))
        .count();
    assert_eq!(places, 3);
}

/// EXPR-15 and CTRL-14: a write through a nullable checks every index
/// along the place. GEN-20g: a result payload is read-only at either index.
#[test]
fn projected_writes_check_nullable_indices_and_reject_result_payloads() {
    let checked = module(concat!(
        "struct Point { x: f64 }\n",
        "const fn maybe() -> list<Point?> => [Point(x: 1.0)]\n",
        "const fn results() -> list<result<Point, error>> => [ok(Point(x: 1.0))]\n",
        "fn indexed(index: i64) -> f64 {\n",
        "    var nullable_rows = maybe()\n",
        "    nullable_rows[0].x = 9.0\n",
        "    nullable_rows[index].x = 9.0\n",
        "    var result_rows = results()\n",
        "    result_rows[0].x = 9.0\n",
        "    result_rows[index].x = 9.0\n",
        "    return 1.0\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:19 type/binding.category CTRL-14",
            "m.hgl:10:5 name/binding.immutable GEN-20g",
            "m.hgl:11:5 name/binding.immutable GEN-20g",
            "m.hgl:11:5 type/type.mismatch ERR-15",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 and CTRL-14: instance checking follows implicit reads back to
/// the ordinary local whose index becomes a connection.
#[test]
fn graph_instances_recheck_indices_below_nullable_reads() {
    let checked = module(concat!(
        "struct Point { x: f64 }\n",
        "operator live<T>(value: T) -> i64\n",
        "impl const fn live<T>(value: T) -> i64 => 0\n",
        "impl fn live(value: i64) -> i64 { when { return value } }\n",
        "fn indexed<T>(const input: T) -> f64 {\n",
        "    var rows: list<Point?> = [Point(x: 1.0)]\n",
        "    rows[live(input)].x = 9.0\n",
        "    return 1.0\n",
        "}\n",
        "fn ordinary() -> f64 => indexed(\"s\")\n",
        "fn connected() -> f64 => indexed(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:26 type/binding.category CTRL-14"],
        "{}",
        checked.report
    );
}

/// CTRL-14: "A `return value` in a branch of a temporal `if` makes the
/// graph's result that value while the branch is selected and the
/// continuation's otherwise (CTRL-5): the continuation returns a value
/// too, and one that can reach its end with none rejects."
#[test]
fn a_return_selected_at_runtime_needs_its_continuation() {
    let checked = module(concat!(
        "fn early(price: f64, open: bool) -> f64 {\n",
        "    if open { return price }\n",
        "    return price * 2.0\n",
        "}\n",
        "fn both(price: f64, open: bool) -> f64 {\n",
        "    if open { return price } else { return price * 2.0 }\n",
        "}\n",
        "fn falls(price: f64, open: bool) -> f64 {\n",
        "    if open { return price }\n",
        "}\n",
        // CTRL-10: a branch that returns gives the `if` no value, and so
        // takes no part in what it is: `level` is the ordinary 1.0.
        "fn sized(value: f64, const size: f64) -> f64 => value\n",
        "fn picks(price: f64, open: bool, const wide: bool) -> f64 {\n",
        "    let level = if wide { if open { return price } else { return price } } else { 1.0 }\n",
        "    return sized(price, level)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:9:4 type/return.missing FN-7"]);
    assert_eq!(locals(&checked, "picks")[3..], ["level: f64"]);
}

/// FN-7, CTRL-14, TYPE-8: a graph whose result is `any` needs that
/// continuation too, where the branch is seen to be temporal in the
/// source and where only an instance says so.
#[test]
fn a_temporal_return_of_any_needs_its_continuation() {
    let checked = module(concat!(
        "fn falls(price: f64, open: bool) -> any {\n",
        "    if open { return price }\n",
        "}\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn partial<T>(const input: T) -> any {\n",
        "    if predicate(input) { return 1 }\n",
        "}\n",
        "fn live_partial() -> any => partial(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:4 type/return.missing FN-7",
            "m.hgl:8:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// FN-7: a graph that declares a result ends every path with a value,
/// as a value function does, also where the path is chosen while the
/// graph is built. Owner on hgl_spec#61, 2026-11-16: "a path that ends
/// with no value is `return.missing`" (hgl-compiler#2311).
#[test]
fn a_graph_that_can_end_with_no_value_rejects() {
    let checked = module(concat!(
        "fn branch(x: i64, const wide: bool) -> i64 {\n",
        "    if wide { return x * 2 }\n",
        "}\n",
        "fn empty(x: i64) -> i64 {}\n",
        "fn local(x: i64) -> i64 { let y = x }\n",
        "fn each(x: i64, const xs: list<i64>) -> i64 {\n",
        "    for e in xs { return x + e }\n",
        "}\n",
        "fn cases(x: i64, const mode: i64) -> i64 {\n",
        "    switch mode { case 1: return x }\n",
        "}\n",
        "fn unused<T>(x: T, const wide: bool) -> T {\n",
        "    if wide { return x }\n",
        "}\n",
        // Every path has a value, or there is no result to give.
        "fn both(x: i64, const wide: bool) -> i64 {\n",
        "    if wide { return x * 2 } else { return x }\n",
        "}\n",
        "fn after(x: i64, const wide: bool) -> i64 {\n",
        "    if wide { return x * 2 }\n",
        "    x\n",
        "}\n",
        "fn covered(x: i64, const mode: bool) -> i64 {\n",
        "    switch mode {\n",
        "        case true: return x\n",
        "        case false: return x + 1\n",
        "    }\n",
        "}\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn settled<T>(const input: T) -> i64 {\n",
        "    let side = if predicate(input) { true }\n",
        "    switch side {\n",
        "        case true: return 1\n",
        "        case false: return 2\n",
        "    }\n",
        "}\n",
        "fn live_settled() -> i64 => settled(1)\n",
        "fn silent(x: i64) { let y = x }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:4 type/return.missing FN-7",
            "m.hgl:5:4 type/return.missing FN-7",
            "m.hgl:6:4 type/return.missing FN-7",
            "m.hgl:7:4 type/return.missing FN-7",
            "m.hgl:10:4 type/return.missing FN-7",
            "m.hgl:13:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-14: a `return` with no value ends a graph's path: the result is
/// never valid while that path is selected (HPH, 2026-12-01: "an empty
/// return implies invalid return output", hgl-compiler#2378). A value
/// function always gives a value (FN-7), one written for a parameter of
/// a value function's type included.
#[test]
fn a_graph_may_return_with_no_value() {
    let checked = module(concat!(
        "fn gate(open: bool, x: i64) -> i64 {\n",
        "    if open { return }\n",
        "    return x\n",
        "}\n",
        "fn both(open: bool, x: i64) -> i64 {\n",
        "    if open { return } else { return x }\n",
        "}\n",
        "fn cases(k: i64, x: i64) -> i64 {\n",
        "    switch k {\n",
        "        case 1: return x\n",
        "        default: return\n",
        "    }\n",
        "}\n",
        "fn built(const wide: bool, x: i64) -> i64? {\n",
        "    if wide { return }\n",
        "    return x\n",
        "}\n",
        "fn generic<T>(open: bool, x: T) -> T {\n",
        "    if open { return }\n",
        "    return x\n",
        "}\n",
        "fn called(open: bool, x: i64) -> i64 => generic(open, x)\n",
        "fn given(x: i64) -> i64 => (fn(v: i64) -> i64 {\n",
        "    if v > 1 { return }\n",
        "    return v\n",
        "})(x)\n",
        "fn apply_live<T>(f: fn(v: i64) -> T, x: i64) -> T => f(x)\n",
        "fn applied_live(x: i64) -> i64 => apply_live(fn(v) {\n",
        "    if v > 1 { return }\n",
        "    return v\n",
        "}, x)\n",
        "fn sink(open: bool) { if open { return } }\n",
        // The end is still reached with no value (hgl-compiler#2311).
        "fn ends(open: bool) -> i64 {\n",
        "    if open { return }\n",
        "}\n",
        "const fn value(open: bool, x: i64) -> i64 {\n",
        "    if open { return }\n",
        "    return x\n",
        "}\n",
        "const fn apply(f: const fn(v: i64) -> i64, x: i64) -> i64 => f(x)\n",
        "fn applied(const x: i64) -> i64 => apply(fn(v) {\n",
        "    if v > 1 { return }\n",
        "    return v\n",
        "}, x)\n",
        "const fn apply_inferred<T>(f: const fn(v: i64) -> T, x: i64) -> T => f(x)\n",
        "fn applied_inferred(const x: i64) -> i64 => apply_inferred(fn(v) {\n",
        "    if v > 1 { return }\n",
        "    return v\n",
        "}, x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:34:4 type/return.missing FN-7",
            "m.hgl:38:15 type/type.mismatch FN-7",
            "m.hgl:43:16 type/type.mismatch FN-7",
            "m.hgl:48:16 type/type.mismatch FN-7",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, CTRL-11: a `switch` on a `bool` with both labels leaves no
/// value out, as one that names every member of an enum does, whether
/// its cases return or assign (hgl-compiler#2389).
#[test]
fn a_switch_on_both_values_of_a_bool_is_complete() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn returned(b: bool) -> i64 {\n",
        "    switch b {\n        case true: return 1\n        case false: return 2\n    }\n",
        "}\n",
        "const fn assigned(b: bool) -> i64 {\n",
        "    var x: i64\n",
        "    switch b {\n        case true: x = 1\n        case !true: x = 2\n    }\n",
        "    return x\n",
        "}\n",
        "fn returned_live(b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case true: return x\n        case false: return -x\n    }\n",
        "}\n",
        "fn assigned_live(b: bool, x: i64) -> i64 {\n",
        "    var y: i64\n",
        "    switch b {\n        case true: y = x\n        case false: y = -x\n    }\n",
        "    return y\n",
        "}\n",
        "fn node(b: bool, x: i64) -> i64 {\n",
        "    when {\n",
        "        var y: i64\n",
        "        switch b {\n            case !false: y = x\n            case false: y = -x\n        }\n",
        "        return y\n",
        "    }\n",
        "}\n",
        // Controls: enum covering every member, and bool with default.
        "const fn enum_all(s: Side) -> i64 {\n",
        "    switch s {\n        case .buy: return 1\n        case .sell: return 2\n    }\n",
        "}\n",
        "const fn with_default(b: bool) -> i64 {\n",
        "    switch b {\n        case true: return 1\n        default: return 2\n    }\n",
        "}\n",
        // One label leaves the other value out.
        "const fn half(b: bool) -> i64 {\n",
        "    switch b { case true: return 1 }\n",
        "}\n",
        "const fn half_assigned(b: bool) -> i64 {\n",
        "    var x: i64\n",
        "    switch b { case true: x = 1 }\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:53:10 type/return.missing FN-7",
            "m.hgl:59:12 name/binding.unassigned EXPR-3",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, GEN-7: a `switch` on a `bool` or enum whose labels name a
/// generic value parameter is judged after placement in each instance, a
/// repeat reported at the call that makes it (GEN-7p, #1355), while a `switch` with too few cases rejects at its declaration.
#[test]
fn a_generic_switch_with_value_parameter_labels_is_judged_after_placement() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "fn pick<const Key: bool>(const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case Key: return x\n        case !Key: return -x\n    }\n",
        "}\n",
        "fn use_pick_true(x: i64) -> i64 => pick<true>(false, x)\n",
        "fn use_pick_false(x: i64) -> i64 => pick<false>(false, x)\n",
        "fn pick_live<const Key: bool>(b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case Key: return x\n        case !Key: return -x\n    }\n",
        "}\n",
        "fn use_live_true(b: bool, x: i64) -> i64 => pick_live<true>(b, x)\n",
        "fn use_live_false(b: bool, x: i64) -> i64 => pick_live<false>(b, x)\n",
        "fn pair_keys<const A: bool, const B: bool>(const b: bool, x: i64) -> i64 {\n",
        "    switch b {\n        case A: return x\n        case B: return -x\n    }\n",
        "}\n",
        "fn ok_pair(x: i64) -> i64 => pair_keys<true, false>(false, x)\n",
        "fn bad_pair(x: i64) -> i64 => pair_keys<true, true>(false, x)\n",
        "fn single_key<const Key: bool>(const b: bool, x: i64) -> i64 {\n",
        "    switch b { case Key: return x }\n",
        "}\n",
        "fn pick_side<const A: Side, const B: Side>(const s: Side, x: i64) -> i64 {\n",
        "    switch s {\n        case A: return x\n        case B: return -x\n    }\n",
        "}\n",
        "fn ok_side(x: i64) -> i64 => pick_side<Side.buy, Side.sell>(Side.buy, x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:26:31 type/switch.duplicate_label CTRL-6",
            "m.hgl:27:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// FN-7, CTRL-14: a non-generic graph, or a `switch` on `any` or with
/// non-coverable labels, has no instance that can prove coverage and
/// reports `return.missing` at its declaration. CTRL-15, TYPE-8: the
/// selector type `any` also rejects in both graphs, even with an integer label.
#[test]
fn a_non_generic_or_any_switch_does_not_defer_missing_return() {
    let checked = module(concat!(
        "fn partial(ready: bool, const k: any) -> i64 {\n",
        "    if ready { return 1 }\n",
        "    switch k { case 1: return 2 }\n",
        "}\n",
        "fn partial_gen<T>(x: T, ready: bool, const k: any) -> i64 {\n",
        "    if ready { return 1 }\n",
        "    switch k { case 1: return 2 }\n",
        "}\n",
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn partial_int<T>(const input: T) -> i64 {\n",
        "    let k = if predicate(input) { 1 }\n",
        "    switch k { case 1: return 2 }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:4 type/return.missing FN-7",
            "m.hgl:4:12 type/type.mismatch CTRL-15",
            "m.hgl:6:4 type/return.missing FN-7",
            "m.hgl:8:12 type/type.mismatch CTRL-15",
            "m.hgl:13:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 and CTRL-14: a graph whose condition an instance settles needs
/// a value on its continuation where it is declared, called or not.
#[test]
fn a_generic_graph_needs_its_continuation_where_it_is_declared() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn partial<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "}\n",
        "fn continued<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    return 2\n",
        "}\n",
        "fn both<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 } else { return 2 }\n",
        "}\n",
        "fn checked_in_source<T>(const input: T, ready: bool) -> i64 {\n",
        "    let chosen = predicate(input)\n",
        "    if ready { return 1 }\n",
        "}\n",
        "fn node_control(ready: bool) -> i64 {\n",
        "    when { if ready { return 1 } }\n",
        "}\n",
        "fn live_partial() -> i64 => partial(1)\n",
        "fn wiring_partial() -> i64 => partial(\"s\")\n",
        "fn live_continued() -> i64 => continued(1)\n",
        "fn live_both() -> i64 => both(1)\n",
        "fn direct_once() -> i64 => checked_in_source(1, true)\n",
        "fn unused<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:4 type/return.missing FN-7",
            "m.hgl:15:4 type/return.missing FN-7",
            "m.hgl:27:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6 and CTRL-14: a returning final switch can complete a graph
/// when its selector settles to an enum whose members it covers. Labels
/// that name too few of them do so in no instance, and the graph rejects
/// where it is declared (GEN-7a).
#[test]
fn an_instance_can_complete_its_return_in_a_final_switch() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "enum Side { left, right }\n",
        "fn covered<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    let side = if predicate(input) { Side.left }\n",
        "    switch side {\n",
        "        case Side.left: return 2\n",
        "        case Side.right: return 3\n",
        "    }\n",
        "}\n",
        "fn uncovered<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    let side = if predicate(input) { Side.left }\n",
        "    switch side { case Side.left: return 2 }\n",
        "}\n",
        "fn falls_through<T>(const input: T) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    let side = if predicate(input) { Side.left }\n",
        "    switch side {\n",
        "        case Side.left: return 2\n",
        "        case Side.right: let unused = 3\n",
        "    }\n",
        "}\n",
        "fn live_covered() -> i64 => covered(1)\n",
        "fn live_uncovered() -> i64 => uncovered(1)\n",
        "fn live_falls_through() -> i64 => falls_through(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:4 type/return.missing FN-7",
            "m.hgl:19:4 type/return.missing FN-7",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6 and CTRL-14: every arm of the final `if` must complete the
/// continuation, including arms which end in a deferred switch.
#[test]
fn an_instance_can_complete_its_return_in_both_tail_branches() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "enum Side { left, right }\n",
        "fn covered<T>(const input: T, const use_switch: bool) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    let side = if predicate(input) { Side.left }\n",
        "    if use_switch {\n",
        "        switch side {\n",
        "            case Side.left: return 2\n",
        "            case Side.right: return 3\n",
        "        }\n",
        "    } else { return 4 }\n",
        "}\n",
        "fn falls_through<T>(const input: T, const use_switch: bool) -> i64 {\n",
        "    if predicate(input) { return 1 }\n",
        "    let side = if predicate(input) { Side.left }\n",
        "    if use_switch {\n",
        "        switch side {\n",
        "            case Side.left: return 2\n",
        "            case Side.right: return 3\n",
        "        }\n",
        "    } else { let unused = 4 }\n",
        "}\n",
        "fn live_covered() -> i64 => covered(1, true)\n",
        "fn live_falls_through() -> i64 => falls_through(1, false)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:4 type/return.missing FN-7"],
        "{}",
        checked.report
    );
}

/// CTRL-15: "`for item in items` over an ordinary list, set, or
/// dictionary composes its body once for each element, with ordinary
/// values bound, and may carry a `var` from one pass to the next. Over a
/// connection of `list<T, N>` it composes its body `N` times, `item` a
/// connection of `T`; over a connection of a tuple it rejects. Over a
/// connection of `list<T>`, `set<T>`, or `dict<K, V>` it makes one child
/// for each member (CTRL-7): `item` is a connection of `T` for a list
/// and an ordinary `T`, the member itself, for a set; `key` is an
/// ordinary `K` and `value` a connection of `V` for a dictionary. In
/// such a loop an assignment to a `var` declared outside it rejects
/// (CTRL-8), and so does a `return`."
#[test]
fn a_loop_in_a_graph_binds_values_or_connections() {
    let checked = module(concat!(
        "fn log_tick(value: f64) {\n",
        "    when { }\n",
        "}\n",
        "fn loops(\n",
        "    price: f64,\n",
        "    const factors: list<f64>,\n",
        "    fixed: list<f64, 3>,\n",
        "    growing: list<f64>,\n",
        "    names: set<str>,\n",
        "    book: dict<str, f64>,\n",
        "    pair: tuple<f64, f64>,\n",
        ") -> f64 {\n",
        "    var running = price\n",
        // Ordinary data: unrolled while the graph is built.
        "    for factor in factors {\n",
        "        running = running * factor\n",
        "    }\n",
        // A fixed list of connections: composed three times.
        "    for slot in fixed {\n",
        "        running = running + slot\n",
        "    }\n",
        // Members that change, and a tuple: each rejects, once.
        "    for item in growing {\n",
        "        var scaled = item\n",
        "        scaled = scaled * 2.0\n",
        "        log_tick(scaled)\n",
        "        running = running + item\n",
        "        return item\n",
        "    }\n",
        "    for name in names {\n",
        "        log_tick(price)\n",
        "    }\n",
        "    for key, value in book {\n",
        "        log_tick(value)\n",
        "    }\n",
        "    for piece in pair {\n",
        "        log_tick(price)\n",
        "    }\n",
        "    return running\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:17 type/for.sequence CTRL-15",
            "m.hgl:28:17 type/for.sequence CTRL-15",
            "m.hgl:31:23 type/for.sequence CTRL-15",
            "m.hgl:34:18 type/for.sequence CTRL-15",
        ]
    );
    // Each nested loop is judged by what it loops over.
    let nested = module(concat!(
        "fn nested(rows: list<f64>, columns: list<f64>, const weights: list<f64>) {\n",
        "    for row in rows {\n",
        "        var total = row\n",
        "        for weight in weights {\n",
        "            total = total * weight\n",
        "        }\n",
        "        for column in columns {\n",
        "            var inner = column\n",
        "            inner = inner + row\n",
        "            total = total + column\n",
        "        }\n",
        "        total = total + row\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        nested.summary(),
        [
            "m.hgl:3:16 type/for.sequence CTRL-15",
            "m.hgl:8:23 type/for.sequence CTRL-15",
        ]
    );
    let bound: Vec<String> = locals(&checked, "loops")
        .into_iter()
        .filter(|local| {
            ["factor", "slot", "item", "name", "key", "value"]
                .iter()
                .any(|name| local.starts_with(&format!("{name}:")))
        })
        .collect();
    assert_eq!(
        bound,
        [
            "factor: f64",
            "slot: f64 (connection)",
            "item: f64 (unsettled)",
            "name: str (unsettled)",
            "key: str (unsettled)",
            "value: f64 (unsettled)",
        ]
    );
}

/// CTRL-15: "In composition a `switch` over an ordinary value composes
/// the one case selected, and over a connection each case is a child
/// graph selected at runtime. The selector is a `bool`, `i64`, `str`, or
/// enum value and each label a constant (CTRL-12); a case's assignments
/// and returns follow CTRL-14." FN-3: "Where a constant is required, a
/// `switch` label ... a connection rejects."
#[test]
fn a_switch_in_a_graph_composes_or_selects() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "fn picks(price: f64, side: Side, const mode: i64, level: i64) -> f64 {\n",
        "    var chosen = price\n",
        "    var size = 1.0\n",
        // An ordinary selector: one case is composed.
        "    switch mode {\n",
        "        case 1: size = 2.0\n",
        "        default: size = 3.0\n",
        "    }\n",
        // A connection: each case is selected at runtime.
        "    switch side {\n",
        "        case .buy: chosen = price * 2.0\n",
        "        case .sell: size = 4.0\n",
        "    }\n",
        // A label that is a connection, and a selector that is no
        // `bool`, `i64`, `str` or enum.
        "    switch mode {\n",
        "        case level: chosen = price\n",
        "        default: chosen = price\n",
        "    }\n",
        "    switch price {\n",
        "        default: chosen = price\n",
        "    }\n",
        "    return chosen\n",
        "}\n",
        // CTRL-14: a `return` in a case selected at runtime needs the
        // continuation to return too.
        "fn early(price: f64, side: Side) -> f64 {\n",
        "    switch side {\n",
        "        case .buy: return price\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:28 type/binding.category CTRL-14",
            "m.hgl:15:14 phase/connection.as_constant FN-3",
            "m.hgl:18:12 type/type.mismatch CTRL-15",
            "m.hgl:23:4 type/return.missing FN-7",
        ]
    );
}

/// CTRL-15: "The condition of a `while` is an ordinary `bool`, tested
/// while the graph is built: a connection there rejects (FN-3), and the
/// form with no condition is a source's (SOURCE-4)."
#[test]
fn a_while_in_a_graph_takes_an_ordinary_condition() {
    let checked = module(concat!(
        "fn repeats(price: f64, open: bool, const count: i64) -> f64 {\n",
        "    var running = price\n",
        "    var left = count\n",
        "    while left > 0 {\n",
        "        running = running * 2.0\n",
        "        left -= 1\n",
        "    }\n",
        "    while open {\n",
        "        running = running * 2.0\n",
        "    }\n",
        "    while {\n",
        "        running = running * 2.0\n",
        "    }\n",
        "    return running\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:11 phase/connection.as_constant FN-3",
            "m.hgl:12:5 phase/while.condition CTRL-15",
        ]
    );
}

/// EXPR-3, FN-3/4 and GEN-5: a clean by-place reading keeps the category it
/// settled on an existing local, so a later argument does not make the call
/// temporal and its result remains valid for a const parameter.
#[test]
fn a_retried_argument_preserves_the_category_of_an_existing_local() {
    let checked = module(
        r#"operator choose(a: f64, b: i64) -> i64
impl const fn choose(a: f64, b: i64) -> i64 => b
impl fn choose(a: f64, b: i64) -> i64 => b
fn sink(stream: f64, const k: i64) -> i64 => k
fn settled(stream: f64) -> i64 {
    var x: i64
    let y = choose({
        x = 1
        2
    }, x)
    return sink(stream, y)
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(locals(&checked, "settled")[1..], ["x: i64", "y: i64"]);
}

/// EXPR-3, CTRL-14 and GEN-5: sibling by-place arguments retain the first
/// assignment's category. The later connection assignment is the rejection,
/// not the earlier ordinary assignment, and the operator still has a candidate.
#[test]
fn sibling_arguments_report_the_assignment_that_changes_a_locals_category() {
    let checked = module(
        r#"operator pair(a: f64, b: bool) -> f64
impl const fn pair(a: f64, b: bool) -> f64 => a
fn diagnostic(stream: f64) -> f64 {
    var x: f64
    let picked = pair({
        x = 1
        2
    }, {
        x = stream
        true
    })
    return stream
}
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:13 type/binding.category CTRL-14"],
        "{}",
        checked.report
    );
}

/// EXPR-9 and FN-7: probing a list entry containing a direct anonymous call
/// takes back its immediate-call record before the committed reading adds one.
#[test]
fn a_discarded_direct_anonymous_reading_restores_immediate_calls() {
    let checked = module(
        r#"fn direct_calls(stream: f64) -> f64 {
    let values = (fn() => [(fn() -> f64 => 1.0)(), { 2.0 }])()
    return stream
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// CTRL-15: "Over a connection of a tuple a `for` rejects, and so it does
/// over one of `list<T>`, `set<T>`, or `dict<K, V>`, whose members change
/// while the program runs (CTRL-7)". Each is `for.sequence` alone, at the
/// sequence, whatever number of names it has and whatever its body does,
/// and so is a loop form over the same (EXPR-17).
#[test]
fn a_loop_over_a_connection_whose_members_change_rejects() {
    for (sequence, looped) in [
        ("dict<str, i64>", "for name, price in xs { seen(price) }"),
        ("dict<str, i64>", "for name in xs { seen(1) }"),
        ("list<i64>", "for item in xs { seen(item) }"),
        ("list<i64>", "for index, item in xs { seen(item) }"),
        ("list<i64, unbounded>", "for item in xs { seen(item) }"),
        ("list<i64>?", "for item in xs { seen(item) }"),
        ("set<i64>", "for member in xs { seen(member) }"),
        ("set<i64>", "for index, member in xs { seen(member) }"),
        ("tuple<i64, i64>", "for item in xs { seen(item) }"),
        ("tuple<i64, i64>", "for index, item in xs { seen(item) }"),
        ("list<i64>", "for item in xs { last = item }"),
        ("dict<str, i64>", "for name, price in xs { last = price }"),
        ("set<i64>", "for member in xs { last = member }"),
        ("tuple<i64, i64>", "for item in xs { last = item }"),
        ("list<i64>", "for item in xs { return item }"),
        ("tuple<i64, i64>", "for item in xs { return item }"),
        ("list<i64>", "let made = [for item in xs: item]"),
        ("set<i64>", "let made = [for member in xs: member]"),
        ("dict<str, i64>", "let made = [for item in xs: item]"),
        (
            "dict<str, i64>",
            "let made = [for name, price in xs: price]",
        ),
        ("tuple<i64, i64>", "let made = [for item in xs: item]"),
        (
            "list<i64>",
            "let made: list<i64, 2> = [for item in xs: item]",
        ),
    ] {
        let checked = module(&format!(
            "fn seen(price: i64) {{ when {{ }} }}\n\
             fn looped(first: i64, xs: {sequence}) -> i64 {{\n\
             var last = first\n\
             {looped}\n\
             return last\n\
             }}\n"
        ));
        let column = looped.find("xs").unwrap() + 1;
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:5:{column} type/for.sequence CTRL-15")],
            "{sequence}: {looped}\n{}",
            checked.report
        );
    }
}

/// CTRL-15: a loop over a connection of `list<T, N>` is unrolled, and so
/// is one over an ordinary collection. In a hook a `for` reads the value
/// an input holds (CTRL-12), of whatever collection.
#[test]
fn a_loop_whose_members_are_fixed_or_ordinary_is_accepted() {
    let checked = module(concat!(
        "fn fixed(xs: list<f64, 2>, first: f64) -> f64 {\n",
        "    var last = first\n",
        "    for item in xs { last = last + item }\n",
        "    let made = [for item in xs: item]\n",
        "    return last\n",
        "}\n",
        "fn sized<const N: i64>(xs: list<f64, N>, first: f64) -> f64 {\n",
        "    var last = first\n",
        "    for item in xs { last = last + item }\n",
        "    return last\n",
        "}\n",
        "fn ordinary(const xs: list<f64>, const ds: dict<str, f64>, first: f64) -> f64 {\n",
        "    var last = first\n",
        "    for item in xs { last = last + item }\n",
        "    for name, price in ds { last = last + price }\n",
        "    return last\n",
        "}\n",
        "fn held(xs: list<f64>, ds: dict<str, f64>) -> f64 {\n",
        "    when {\n",
        "        var last = 0.0\n",
        "        for item in xs { last = last + item }\n",
        "        for name, price in ds { last = last + price }\n",
        "        return last\n",
        "    }\n",
        "}\n",
        "fn calls(xs: list<f64, 2>, first: f64) -> f64 => sized(xs, first)\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// GEN-7, CTRL-15: a sequence whose candidate only an instance selects is
/// judged there, at the call, and once: a candidate that is a connection
/// rejects whatever the number of names, in a statement and in a loop
/// form, and an ordinary one is counted as before. One that rejects where
/// it is written is not reported again at a call.
#[test]
fn an_instance_judges_a_sequence_it_selects() {
    let checked = module(concat!(
        "operator book<T>(input: T) -> dict<str, i64>\n",
        "impl const fn book<T>(input: T) -> dict<str, i64> => {\"a\": 1}\n",
        "impl fn book(input: i64) -> dict<str, i64> { when { return {\"a\": input} } }\n",
        "fn seen(item: i64) { when { } }\n",
        "fn stated<T>(const input: T, pulse: f64) -> f64 {\n",
        "    for key, item in book(input) { seen(item) }\n",
        "    return pulse\n",
        "}\n",
        "fn formed<T>(const input: T, pulse: f64) -> f64 {\n",
        "    let made = [for key, item in book(input): item]\n",
        "    return pulse\n",
        "}\n",
        "fn written<T>(const input: T, xs: list<f64>, pulse: f64) -> f64 {\n",
        "    for item in xs { let read = item }\n",
        "    return pulse\n",
        "}\n",
        "fn miscounted<T>(const input: T, pulse: f64) -> f64 {\n",
        "    for item in book(input) { let read = item }\n",
        "    return pulse\n",
        "}\n",
        "fn a(pulse: f64) -> f64 => stated(1, pulse)\n",
        "fn b(pulse: f64) -> f64 => stated(\"s\", pulse)\n",
        "fn c(pulse: f64) -> f64 => formed(1, pulse)\n",
        "fn d(pulse: f64) -> f64 => formed(\"s\", pulse)\n",
        "fn e(xs: list<f64>, pulse: f64) -> f64 => written(1, xs, pulse)\n",
        "fn f(pulse: f64) -> f64 => miscounted(1, pulse)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:17 type/for.sequence CTRL-15",
            "m.hgl:19:17 type/type.mismatch CTRL-15",
            "m.hgl:22:28 type/for.sequence CTRL-15",
            "m.hgl:24:28 type/for.sequence CTRL-15",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7 and CTRL-15: once the sequence is a connection whose members
/// change the loop rejects, and what its body assigns or returns adds
/// nothing.
#[test]
fn graph_instances_reject_a_loop_whose_sequence_settles_to_change() {
    let checked = module(concat!(
        "operator items<T>(input: T) -> list<i64>\n",
        "impl const fn items<T>(input: T) -> list<i64> => [1]\n",
        "impl fn items(input: i64) -> list<i64> { when { return [input] } }\n",
        "const fn bump(var output: i64) { output = 1 }\n",
        "fn writes<T>(const input: T) -> i64 {\n",
        "    var output = 0\n",
        "    var row = [0]\n",
        "    for item in items(input) {\n",
        "        output = 1\n",
        "        row[0] = 2\n",
        "        bump(output)\n",
        "        var inside = 0\n",
        "        bump(inside)\n",
        "    }\n",
        "    return output\n",
        "}\n",
        "fn early<T>(const input: T) -> i64 {\n",
        "    for item in items(input) { return 1 }\n",
        "    return 0\n",
        "}\n",
        "fn ordinary() -> i64 => writes(\"s\") + early(\"s\")\n",
        "fn bad_write() -> i64 => writes(1)\n",
        "fn bad_return() -> i64 => early(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:26 type/for.sequence CTRL-15",
            "m.hgl:24:27 type/for.sequence CTRL-15",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-6, CTRL-11, FN-7: a covered default contributes no exit.
#[test]
fn only_reachable_switch_arms_have_to_return_or_assign() {
    let checked = module(
        "enum Side { buy, sell }
const fn pick(b: bool) -> i64 {
    switch b {
        case true: return 1
        case false: return 0
        default: {}
    }
}
const fn sign(s: Side) -> i64 {
    var x: i64
    switch s {
        case .buy: x = 1
        case .sell: x = -1
        default: {}
    }
    return x
}
",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// CTRL-15, CTRL-17: the graph loop retains the original receiver.
#[test]
fn graph_struct_passes() {
    use hgl_analyser::hir::{Node, walk_statement_nodes};
    for ty in ["Quote", "atomic<Quote>"] {
        for names in ["name", "name, value"] {
            let read = if names == "name" {
                "getattr_(held, name)"
            } else {
                "value"
            };
            let checked = module(&format!(
                "struct Quote {{ bid: f64\n    ask: f64 }}
fn sum(quote: {ty}, other: {ty}, price: f64) -> f64 {{
    var held = quote
    var total = price
    for {names} in held {{
        held = other
        total = total + {read}
    }}
    return total
}}
"
            ));
            assert_eq!(checked.summary(), NONE, "{ty} {names}: {}", checked.report);
            let graph = body(&checked, "sum");
            let mut fields = Vec::new();
            walk_statement_nodes(&graph.statements, &mut |node| {
                if let Node::Expression(expr) = node
                    && let ExprKind::Field { base, member } = &expr.kind
                    && let ExprKind::Local(id) = base.kind
                {
                    assert_eq!(expr.category, ValueCategory::Connection);
                    fields.push((id, *member));
                }
            });
            let held = graph
                .locals
                .iter()
                .position(|local| local.name == "held")
                .unwrap();
            let [(first, 0), (second, 1)] = fields.as_slice() else {
                panic!("expected bid then ask, got {fields:?}");
            };
            assert_eq!(first, second);
            assert_eq!(*first == held, names == "name");
        }
    }
}

/// TYPE-14, CTRL-15: omission leaves the published atomic fields intact.
#[test]
fn graph_struct_passes_over_an_omissible_input() {
    for (names, read) in [("name", "getattr_(q, name)"), ("name, value", "value")] {
        let checked = module(&format!(
            "struct Quote {{ bid: i64 }}
fn price(q: atomic<Quote>?) -> i64 {{
    for {names} in q {{ let projected = {read} }}
    return q.bid
}}
"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert!(locals(&checked, "price").contains(&"projected: i64 (connection)".to_string()));
    }
}

/// CTRL-14, CTRL-15, GEN-19b: before the field name is known, a read by
/// that name and the second binder are already connections of the same type.
#[test]
fn generic_field_reads_keep_the_receiver_category() {
    for receiver in ["S", "atomic<S>"] {
        let checked = module(&format!(
            "fn inspect<S>(row: {receiver}) -> i64 requires S in struct {{
    for name, value in row {{
        var held = value
        held = getattr_(row, name)
        var projected = getattr_(row, name)
        projected = value
    }}
    return 0
}}
"
        ));
        assert_eq!(checked.summary(), NONE, "{receiver}: {}", checked.report);
    }
}

/// CTRL-15, GEN-7 I6: the instance supplies the layout.
#[test]
fn generic_graph_struct_passes() {
    let checked = module(concat!(
        "struct Quote { bid: f64\n    ask: f64 }\n",
        "fn count<S>(row: S, price: f64) -> f64 requires S in struct {\n",
        "    var total = price\n",
        "    for name in row { total = total + price }\n",
        "    return total\n",
        "}\n",
        "fn count_quote(q: Quote, p: f64) -> f64 => count(q, p)\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// CTRL-15, CTRL-16, EXPR-7: each pass checks the selected branch with
/// the field type that a direct projection would have.
#[test]
fn graph_struct_passes_select_by_inherited_name() {
    let checked = module(
        r#"abstract struct Tagged { tag: str }
struct Row : Tagged { cells: list<i64> }
fn inspect(row: atomic<Row>, base: i64) -> i64 {
    var total = base
    for name, value in row {
        if name == "cells" { let cells = value }
        else { let tag: str = value }
    }
    return total
}
fn ordinary(const row: Row) -> str {
    var label = ""
    for name in row { label = label + name }
    return label
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let values: Vec<_> = locals(&checked, "inspect")
        .into_iter()
        .filter(|item| item.starts_with("value:"))
        .collect();
    assert_eq!(
        values,
        [
            "value: str (connection)",
            "value: atomic<list<i64>> (connection)"
        ]
    );
}

/// EXPR-3, MESH-1, EXPR-18. A mesh is immutable. A connection is read
/// before the right operand, even when that operand first assigns it.
#[test]
fn mesh_writes_and_unassigned_connection_reads_are_rejected() {
    let checked = module(
        r#"mesh quotes(sym: str) -> result<i64, error> => ok(1)
const fn write_mesh() -> i64 {
    quotes = 2
    quotes += 3
    return 0
}
fn live(input: i64) -> i64 {
    var count: i64
    count += { count = input
        2 }
    return count
}
fn ordinary() -> i64 {
    var count: i64
    count += { count = 1
        2 }
    return count
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:5 name/binding.immutable EXPR-3",
            "m.hgl:5:5 name/binding.immutable EXPR-3",
            "m.hgl:10:5 name/binding.unassigned EXPR-3",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-3, EXPR-18, GEN-7. The same first assignment is legal when
/// selection makes it ordinary work and too late for a connection.
#[test]
fn placement_decides_when_a_compound_assignment_reads_its_var() {
    let declarations = r#"operator initial<T>(x: T) -> i64
impl const fn initial<T>(x: T) -> i64 => 1
impl fn initial(x: i64) -> i64 { when { return x } }
fn apply_count(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
"#;
    // FN-7, FN-14: both a direct graph and a callback capture the
    // selected result. The count slot belongs to the anonymous body.
    let update = r#"var count: i64
        count += {
            count = seed
            2
        }
        return count"#;
    let callback = format!("fn(y: i64) -> i64 {{\n        {update}\n    }}");
    for body in [
        update.replace("seed", "initial(input)"),
        format!("let seed = initial(input)\n    return ({callback})(x)"),
        format!("let seed = initial(input)\n    return apply_count({callback}, x)"),
    ] {
        let source = format!(
            r#"{declarations}fn total<T>(const input: T, x: i64) -> i64 {{
    {body}
}}
fn ordinary(x: i64) -> i64 => total("a", x)
"#
        );
        let ordinary = module(&source);
        assert_eq!(ordinary.summary(), NONE, "{body}\n{}", ordinary.report);
        let live = module(&format!("{source}fn live(x: i64) -> i64 => total(1, x)\n"));
        assert_eq!(live.findings.len(), 1, "{body}\n{}", live.report);
        assert_eq!(
            live.findings[0].code, "name/binding.unassigned",
            "{body}\n{}",
            live.report
        );
    }
}
