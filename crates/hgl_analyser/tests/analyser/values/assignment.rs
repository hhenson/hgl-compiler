//! Bindings and assignment: a `var` before its first read, places inside a
//! value, loops and switches.

use super::messages;
use crate::common::{body, locals, module};
use hgl_analyser::hir::{BinaryOperator, ExprKind, Stmt};

// ---- Bindings ----

/// EXPR-3: "`let` is immutable; `var` may be assigned within the same
/// category/type. An uninitialized typed var supplies no value ...
/// every path reaching a read must assign it ... A compound assignment
/// reads its existing target." The chapter's illustration, and its
/// deliberate rejection: "reading `var total: i64` before assignment".
#[test]
fn a_var_is_assigned_before_it_is_read() {
    let checked = module(concat!(
        "const fn doubled(value: i64) -> i64 {\n",
        "    var total: i64 = value\n",
        "    total += value\n",
        "    return total\n",
        "}\n",
        "const fn unset() -> i64 {\n",
        "    var total: i64\n",
        "    return total\n",
        "}\n",
        "const fn set_later() -> i64 {\n",
        "    var total: i64\n",
        "    total = 1\n",
        "    return total\n",
        "}\n",
        "const fn compound() -> i64 {\n",
        "    var total: i64\n",
        "    total += 1\n",
        "    return total\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:12 name/binding.unassigned EXPR-3",
            "m.hgl:18:5 name/binding.unassigned EXPR-3",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`total` is read before it is given a value"
    );
}

/// EXPR-3: "`let` is immutable; `var` may be assigned within the same
/// category/type."
#[test]
fn only_a_var_is_assigned_and_with_its_own_type() {
    let checked = module(concat!(
        "const fn assign(value: i64) -> i64 {\n",
        "    let fixed = 1\n",
        "    var count = 1\n",
        "    var real = 1.5\n",
        "    fixed = 2\n",
        "    value = 2\n",
        "    count = 2\n",
        "    count = 2.5\n",
        "    count += 1.5\n",
        "    real = count\n",
        "    real += count\n",
        "    return count\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:5 name/binding.immutable EXPR-3",
            "m.hgl:7:5 name/binding.immutable EXPR-3",
            "m.hgl:9:13 type/type.mismatch EXPR-5",
            "m.hgl:10:11 operator/operator.no_candidate OPS-1",
            "m.hgl:11:12 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`fixed` is a `let` and cannot be assigned: only a `var` can",
            "`value` is a parameter and cannot be assigned: only a `var` can",
            "this is `f64`, and the type of the `var` is `i64`",
            // `count += 1.5` assigns what `count + 1.5` is, of which the
            // `var`'s type is requested.
            "`+` takes no `i64` and `f64` to give `i64`",
            "this is `i64`, and the type of the `var` is `f64`",
        ]
    );
}

/// EXPR-3: "`let` is immutable; `var` may be assigned within the same
/// category/type." EXPR-18: a compound assignment is an assignment too.
/// UNIT-13: a module constant is no `var`, so neither it nor a place
/// inside it is assigned (#1574). TYPE-14: an assigned `null` is read
/// against the constant's declared type, so only the write rejects.
#[test]
fn a_module_constant_is_not_assigned() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: i64\n",
        "}\n",
        "const k: i64 = 1\n",
        "const point: Point = Point(x: 0)\n",
        "const maybe: i64? = null\n",
        "const fn plain() -> i64 {\n",
        "    k = 2\n",
        "    return k\n",
        "}\n",
        "const fn compound() -> i64 {\n",
        "    k += 1\n",
        "    return k\n",
        "}\n",
        "const fn inside() -> i64 {\n",
        "    point.x = 1\n",
        "    return point.x\n",
        "}\n",
        "const fn nullable() -> i64? {\n",
        "    maybe = null\n",
        "    return maybe\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:5 name/binding.immutable EXPR-3",
            "m.hgl:13:5 name/binding.immutable EXPR-3",
            "m.hgl:17:5 name/binding.immutable EXPR-3",
            "m.hgl:21:5 name/binding.immutable EXPR-3",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`k` is a constant and cannot be assigned: only a `var` can",
            "`k` is a constant and cannot be assigned: only a `var` can",
            "`point` is a constant and is read-only all the way down: no field or element of it \
             is assigned",
            "`maybe` is a constant and cannot be assigned: only a `var` can",
        ]
    );
}

/// EXPR-3: declaration names cannot be assigned, and the rest of the
/// body still has to give the declared result.
#[test]
fn assignments_to_declarations_keep_checking_the_body() {
    let checked = module(concat!(
        "const fn total(x: i64) -> i64 {\n",
        "    total += x\n",
        "    total.status = x\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:10 type/return.missing FN-7",
            "m.hgl:3:5 name/binding.immutable EXPR-3",
            "m.hgl:4:5 name/binding.immutable EXPR-3",
        ],
        "{}",
        checked.report
    );
}

/// EXPR-18 and EXPR-10: the operator supplies a keyed operand's schema
/// for both a local and a field.
#[test]
fn compound_assignments_take_keyed_operands() {
    let checked = module(concat!(
        "struct Point { x: f64 }\n",
        "struct Held { point: Point }\n",
        "impl const fn add_(lhs: Point, rhs: Point) -> Point => Point(x: lhs.x + rhs.x)\n",
        "const fn moved(origin: Point, held: Held) -> Point {\n",
        "    var point = origin\n",
        "    point += ({x: 1.0})\n",
        "    var copy = held\n",
        "    copy.point += ({x: 2.0})\n",
        "    return point\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-18: a right operand can initialize the local before the update
/// reads it. Any read still requires an assigned local (EXPR-3).
#[test]
fn compound_assignments_read_locals_after_the_operand() {
    let checked = module(concat!(
        "const fn initialized() -> i64 {\n",
        "    var count: i64\n",
        "    count += {\n",
        "        count = 10\n",
        "        2\n",
        "    }\n",
        "    return count\n",
        "}\n",
        "const fn uninitialized() -> i64 {\n",
        "    var count: i64\n",
        "    count += 2\n",
        "    return count\n",
        "}\n",
        "const fn early_read() -> i64 {\n",
        "    var count: i64\n",
        "    count += {\n",
        "        let old = count\n",
        "        count = 10\n",
        "        old\n",
        "    }\n",
        "    return count\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:5 name/binding.unassigned EXPR-3",
            "m.hgl:18:19 name/binding.unassigned EXPR-3",
        ],
        "{}",
        checked.report
    );
}

// ---- Control flow ----

/// CTRL-11: "a `var` declared with no value is assigned after an `if`
/// when every branch that does not return assigns it, so not by an `if`
/// with no `else`; after a `switch` when every case that does not return
/// assigns it and the cases leave no value out, with a `default` or by
/// covering an enum (CTRL-6); and never by a loop's body, which may run
/// no times. A `var` whose type is written `T?` is null where it is
/// declared with no value".
#[test]
fn a_var_is_assigned_by_every_path_that_reaches_its_read() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn paths(c: bool, side: Side, items: list<i64>) -> i64 {\n",
        "    var a: i64\n",
        "    if c { a = 1 } else { a = 2 }\n",
        "    let got = a\n",
        "    var b: i64\n",
        "    if c { b = 1 }\n",
        "    let unset = b\n",
        // CTRL-5: a branch that returns assigns nothing it needs to.
        "    var d: i64\n",
        "    if c { d = 1 } else { return 0 }\n",
        "    let fine = d\n",
        "    var e: i64\n",
        "    for item in items { e = item }\n",
        "    let maybe = e\n",
        "    var f: i64\n",
        "    switch side {\n        case .buy: f = 1\n        case .sell: f = 2\n    }\n",
        "    let covered = f\n",
        "    var g: i64\n",
        "    switch side {\n        case .buy: g = 1\n    }\n",
        "    let partial = g\n",
        "    var h: i64\n",
        "    switch side {\n        case .buy: h = 1\n        default: h = 2\n    }\n",
        "    let defaulted = h\n",
        "    var k: i64?\n",
        "    while c { k = 1 }\n",
        "    let or_null = k\n",
        // EXPR-6: the right operand of `&&` is not evaluated when the
        // left is false, so what it assigns is not assigned after.
        "    var m: i64\n",
        "    let both = c && {\n        m = 1\n        true\n    }\n",
        "    let skipped = m\n",
        // UNIT-12: a case's local is in scope after the `switch`, and is
        // not assigned on a path that did not declare it.
        "    switch side {\n        case .buy: var n: i64 = 1\n    }\n",
        "    let outside = n\n",
        "    return a\n",
        "}\n",
        // Arguments are read in the order written: a block in one may
        // assign what a later one reads, and not what an earlier one
        // does (CTRL-10).
        "struct Two<T> {\n    first: i64\n    second: T\n}\n",
        "const fn ordered() {\n",
        "    var x: i64\n",
        "    let early = Two(first: x, second: {\n        x = 1\n        2\n    })\n",
        "    var y: i64\n",
        "    let late = Two(second: {\n        y = 1\n        2\n    }, first: y)\n",
        "}\n",
        // A `return` in an operand that may be skipped ends no path.
        "const fn skips(c: bool) -> i64 {\n",
        "    let done = c || {\n        return 1\n    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:17 name/binding.unassigned EXPR-3",
            "m.hgl:15:17 name/binding.unassigned EXPR-3",
            "m.hgl:26:19 name/binding.unassigned EXPR-3",
            "m.hgl:41:19 name/binding.unassigned EXPR-3",
            "m.hgl:45:19 name/binding.unassigned EXPR-3",
            "m.hgl:54:28 name/binding.unassigned EXPR-3",
            "m.hgl:64:10 type/return.missing FN-7",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`b` is read before it is given a value",
            "`e` is read before it is given a value",
            "`g` is read before it is given a value",
            "`m` is read before it is given a value",
            "`n` is read before it is given a value",
            "`x` is read before it is given a value",
            "`skips` declares a result of `i64`, and can reach its end with no value",
        ]
    );
}

/// CTRL-12: "`for item in items` runs its body for each element of a
/// list, in index order, or of a set, and `for key, value in entries`
/// for each key and value of a dictionary. One name over a dictionary,
/// two over a list or a set, and any other type after `in` reject.
/// `while condition { ... }` repeats its body while the condition holds;
/// the form with no condition is a source's (SOURCE-4) and rejects
/// there. A `switch` there selects on a `bool`, `i64`, `str`, or enum
/// value. Each label is a constant of the selector's type (CTRL-6)".
/// CTRL-6: "Duplicate values reject, including differently spelled equal
/// enum members."
#[test]
fn a_value_function_loops_and_switches() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn loops(items: list<i64>, names: set<str>, entries: dict<str, f64>, pair: tuple<i64, i64>, n: i64, side: Side, text: str, real: f64) -> i64 {\n",
        "    var total = 0\n",
        "    for item in items { total += item }\n",
        "    for name in names { total += 1 }\n",
        "    for key, value in entries { total += 1 }\n",
        "    for key2 in entries { }\n",
        "    for a, b in items { }\n",
        "    for x in pair { }\n",
        "    for y in n { }\n",
        "    while total > 10 { total = total // 2 }\n",
        "    while n { }\n",
        "    while { }\n",
        "    switch n {\n        case 1: total += 1\n        case 2: total += 2\n        case 1: total += 3\n        case \"x\": total += 4\n        default: total = 0\n    }\n",
        "    switch side {\n        case .buy: total += 1\n        case Side.buy: total += 2\n    }\n",
        "    switch text {\n        case \"a\": total += 1\n    }\n",
        "    switch real {\n        case 1.5: total += 1\n    }\n",
        "    return total\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:17 type/type.mismatch CTRL-12",
            "m.hgl:9:17 type/type.mismatch CTRL-12",
            "m.hgl:10:14 type/type.mismatch CTRL-12",
            "m.hgl:11:14 type/type.mismatch CTRL-12",
            "m.hgl:13:11 type/type.mismatch CTRL-10",
            "m.hgl:14:5 phase/while.condition CTRL-12",
            "m.hgl:18:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:19:14 type/type.mismatch EXPR-5",
            "m.hgl:24:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:29:12 type/type.mismatch CTRL-12",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `dict<str, f64>`, and `for` with one name loops over a list or a set",
            "this is `list<i64>`, and `for` with two names loops over a dictionary",
            "this is `tuple<i64, i64>`, and `for` with one name loops over a list or a set",
            "this is `i64`, and `for` with one name loops over a list or a set",
            "this is `i64`, and a condition is a `bool`",
            "a `while` with no condition is for a source that yields: in a value function it has one",
            "this label has the value of an earlier one",
            "this is `str`, and the selector is `i64`",
            "this label has the value of an earlier one",
            "this is `f64`, and a `switch` selects on a `bool`, `i64`, `str` or enum value",
        ]
    );
    assert_eq!(
        locals(&checked, "loops"),
        [
            "items: list<i64>",
            "names: set<str>",
            "entries: dict<str, f64>",
            "pair: tuple<i64, i64>",
            "n: i64",
            "side: Side",
            "text: str",
            "real: f64",
            "total: i64",
            "item: i64",
            "name: str",
            "key: str",
            "value: f64",
            "key2: _",
            "a: _",
            "b: _",
            "x: _",
            "y: _",
        ]
    );
}

/// EXPR-17: "One name over a list, a set or a range, two names over a
/// dictionary (CTRL-12); the wrong number of names rejects with
/// `type.mismatch`." A loop form binds its names as a `for` statement
/// does, and rejects at the same place with the same message.
#[test]
fn a_loop_form_binds_its_names_as_a_for_statement_does() {
    let checked = module(concat!(
        "const fn forms(prices: dict<str, f64>, xs: list<i64>, tags: set<str>, n: i64) {\n",
        "    let doubled = [for key, price in prices: price * 2.0]\n",
        "    let names = [for key, price in prices: key]\n",
        "    let wrong_list = [for i, x in xs: x]\n",
        "    let wrong_set = [for i, tag in tags: tag]\n",
        "    let wrong_range = [for i, j in 0..<3: i]\n",
        "    let one_name = [for price in prices: price]\n",
        "    let scalar = [for i in n: i]\n",
        "    let from_list = [for x in xs: x + 1]\n",
        "    let from_set = [for tag in tags: tag]\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:35 type/type.mismatch CTRL-12",
            "m.hgl:6:36 type/type.mismatch CTRL-12",
            "m.hgl:7:36 type/type.mismatch CTRL-12",
            "m.hgl:8:34 type/type.mismatch CTRL-12",
            "m.hgl:9:28 type/type.mismatch CTRL-12",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `list<i64>`, and `for` with two names loops over a dictionary",
            "this is `set<str>`, and `for` with two names loops over a dictionary",
            "a range gives one iteration binding",
            "this is `dict<str, f64>`, and `for` with one name loops over a list or a set",
            "this is `i64`, and `for` with one name loops over a list or a set",
        ]
    );
}

/// EXPR-17: a loop form over a dictionary literal with written keys makes
/// as many passes as it has entries, so it takes a fixed list type.
#[test]
fn a_loop_form_over_a_dictionary_literal_has_its_extent() {
    let checked = module(concat!(
        "const low: i64 = 0\n",
        "const fn fixed() -> list<i64, 2> => [for k, v in {0: 10, 1: 20}: v]\n",
        "const fn named() -> list<i64, 2> => [for k, v in {low: 10, 1: 20}: v]\n",
        "const fn wrong() -> list<i64, 3> => [for k, v in {0: 10, 1: 20}: v]\n",
        "const fn named_wrong() -> list<i64, 3> => [for k, v in {low: 10, 1: 20}: v]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:37 type/type.mismatch EXPR-5",
            "m.hgl:6:43 type/type.mismatch EXPR-5"
        ]
    );
}

/// EXPR-17, UNIT-13: a constant read by its name makes the passes of the
/// value it is written with, through each constant that only names it.
#[test]
fn a_loop_form_over_a_named_constant_has_its_extent() {
    let checked = module(concat!(
        "const book: dict<i64, i64> = {0: 10, 1: 20}\n",
        "const alias: dict<i64, i64> = book\n",
        "const fn fixed() -> list<i64, 2> => [for k, v in book: v]\n",
        "const fn aliased() -> list<i64, 2> => [for k, v in alias: v]\n",
        "const fn wrong() -> list<i64, 3> => [for k, v in book: v]\n",
        "const fn named_wrong() -> list<i64, 3> => [for k, v in alias: v]\n",
        "const items: list<i64> = [1, 2]\n",
        "const tags: set<i64> = {1, 2}\n",
        "const fn listed() -> list<i64, 2> => [for x in items: x]\n",
        "const fn members() -> list<i64, 2> => [for x in tags: x]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:37 type/type.mismatch EXPR-5",
            "m.hgl:7:43 type/type.mismatch EXPR-5"
        ]
    );
}

/// EXPR-17, UNIT-13: a constant's own initializer can loop over another
/// constant, whichever of the two is written first.
#[test]
fn a_loop_form_in_a_constant_has_the_extent_of_the_constant_it_names() {
    let checked = module(concat!(
        "const early: list<i64, 2> = [for k, v in alias: v]\n",
        "const wrong: list<i64, 3> = [for k, v in book: v]\n",
        "const alias: dict<i64, i64> = book\n",
        "const book: dict<i64, i64> = {0: 10, 1: 20}\n",
        "const later: list<i64, 2> = [for k, v in book: v]\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:3:29 type/type.mismatch EXPR-5"]);
}

/// EXPR-9, EXPR-17, TYPE-10: keys whose identities are not known can be one key,
/// so the entries written do not say how many passes there are.
/// The list has no size, which a fixed-size place rejects.
#[test]
fn a_loop_form_over_a_constant_with_an_unread_key_has_no_extent() {
    let checked = module(concat!(
        "const fn same<T>(x: T) -> T => x\n",
        "const book: dict<i64, i64> = {same(0): 10, 0: 20}\n",
        "const fn fixed() -> list<i64, 2> => [for k, v in book: v]\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:4:37 type/type.mismatch TYPE-10"]);
}

// ---- Places inside a value ----

/// EXPR-3: "An assignment may name a place inside a value, at any
/// depth: a field, `point.x = 1`, or an element, `row[0] = 1`,
/// `book["a"] = 1`. The place's root is a `var` ... A `let`, a
/// parameter, and an iteration binding are read-only all the way down.
/// The value is of the field's type; of a list's element type, under an
/// `i64` index; of a dictionary's value type, under a key of its key
/// type; or of a tuple's position, under a constant index ... A set has
/// no place to assign." A compound assignment reads the selected place
/// after its right operand (EXPR-18).
#[test]
fn a_place_inside_a_value_is_assigned() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: f64\n",
        "    y: f64\n",
        "}\n",
        "struct Line {\n",
        "    first: Point\n",
        "    last: Point\n",
        "}\n",
        "const fn moved(origin: Point, by: f64, rows: list<i64>) -> Point {\n",
        // A field, with an integer literal an `f64` there; a field of
        // a field; a dictionary's value, a list's element, a tuple's
        // position.
        "    var point = origin\n",
        "    point.x += by\n",
        "    point.y = 2\n",
        "    var line = Line(first: origin, last: point)\n",
        "    line.last.x = by\n",
        "    var counts: dict<str, i64> = {:}\n",
        "    counts[\"a\"] = 1\n",
        "    counts[\"a\"] += 1\n",
        "    var row = rows\n",
        "    row[0] = 7\n",
        "    var pair = (1, \"a\")\n",
        "    pair[1] = \"b\"\n",
        // A field of a parameter and of a `let`: read-only all the way
        // down.
        "    origin.x = by\n",
        "    let fixed = line\n",
        "    fixed.last.x = by\n",
        // A value of another type than the place's; a key of another
        // type than the dictionary's; a position the tuple has not.
        "    point.x = \"a\"\n",
        "    counts[1] = 1\n",
        "    pair[2] = 1\n",
        "    point.x += \"a\"\n",
        // A set has no place.
        "    var members: set<i64> = {1,}\n",
        "    members[0] = 2\n",
        "    return point\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:5 name/binding.immutable EXPR-3",
            "m.hgl:25:5 name/binding.immutable EXPR-3",
            "m.hgl:26:15 type/type.mismatch EXPR-5",
            "m.hgl:27:12 type/type.mismatch EXPR-5",
            "m.hgl:28:10 type/tuple.index EXPR-7",
            "m.hgl:29:13 operator/operator.no_candidate OPS-1",
            "m.hgl:31:5 type/type.mismatch EXPR-7",
        ]
    );
    // `point.x += by`: the place, an `f64`, and what it becomes, the
    // sum of the place and `by`.
    let Stmt::AssignPlace {
        place,
        operator,
        value,
        ..
    } = &body(&checked, "moved").statements[1]
    else {
        panic!("the second statement assigns into a place");
    };
    assert_eq!(place.ty.to_string(), "f64");
    assert!(matches!(place.kind, ExprKind::Field { .. }));
    assert_eq!(*operator, Some(BinaryOperator::Add));
    assert_eq!(value.ty.to_string(), "f64");

    // NATIVE-6: "None is assigned." A property of a native type is
    // read-only however the native value is reached: as an element of
    // a `var`'s list, and under a field of it.
    let native = module(concat!(
        "native type Handle {\n",
        "    size: i64\n",
        "}\n",
        "struct Held {\n",
        "    handle: Handle\n",
        "    count: i64\n",
        "}\n",
        "const fn resized(handles: list<Handle>, held: Held) -> i64 {\n",
        "    var items = handles\n",
        "    items[0].size = 2\n",
        "    var keeper = held\n",
        "    keeper.handle.size += 1\n",
        "    keeper.count = 3\n",
        "    return keeper.count\n",
        "}\n",
    ));
    assert_eq!(
        native.summary(),
        [
            "m.hgl:11:5 name/binding.immutable NATIVE-6",
            "m.hgl:13:5 name/binding.immutable NATIVE-6",
        ]
    );
}
