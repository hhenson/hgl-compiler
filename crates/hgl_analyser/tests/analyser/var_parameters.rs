//! The analyser against FN-15, the `var` parameter. Each test cites
//! the rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, module};
use hgl_analyser::{Detail, LocalKind};

/// No lines.
const NONE: [&str; 0] = [];

/// The functions the tests call.
const DECLARED: &str = concat!(
    "const fn bump(var count: i64, by: i64) {\n",
    "    count += by\n",
    "}\n",
    "const fn set_first(var items: list<i64>, value: i64) {\n",
    "    items[0] = value\n",
    "}\n",
    "const fn clear(var value: i64?) { value = null }\n",
);

/// FN-15: "A value function, a `const fn` or a native one, may mark a
/// parameter `var` ... A call gives a `var` parameter a place, as the
/// left of an assignment is (EXPR-3): a `var`, a `state`, or a `cache`,
/// or a place inside one ... In the function the parameter is a `var`
/// ... A `var` parameter may be given on to a `var` parameter of a
/// function the body calls ... a call of it stands in a value function,
/// in a runtime hook, or in composition where the place holds an
/// ordinary value."
#[test]
fn a_var_parameter_takes_a_place() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            "struct Book {\n",
            "    orders: list<i64>\n",
            "    name: str\n",
            "}\n",
            "native const fn grow<V>(var values: list<V>, item: V)\n",
            "const fn through(var count: i64) { bump(count, 1) }\n",
            "const fn total(values: list<i64>) -> i64 {\n",
            "    var sum: i64 = 0\n",
            "    for value in values {\n",
            "        bump(sum, value)\n",
            "    }\n",
            "    return sum\n",
            "}\n",
            // A field and an element of a `var` are places.
            "const fn nested() -> i64 {\n",
            "    var book: Book = Book(orders: [1, 2], name: \"a\")\n",
            "    set_first(book.orders, 5)\n",
            "    bump(book.orders[1], 3)\n",
            "    grow(book.orders, 4)\n",
            "    return book.orders[0]\n",
            "}\n",
            // A `state` and a `cache` of a node are.
            "fn counted(value: i64) -> i64 {\n",
            "    state seen: i64 = 0\n",
            "    cache held: i64 = 0\n",
            "    when {\n",
            "        bump(seen, 1)\n",
            "        bump(held, value)\n",
            "        return seen\n",
            "    }\n",
            "}\n",
            // A `var` of a test that holds an ordinary value is.
            "test in_composition {\n",
            "    var count: i64 = 1\n",
            "    bump(count, 4)\n",
            "    assert count == 5\n",
            "}\n",
        )
    ));
    assert_eq!(checked.summary(), NONE);
    // The parameter is a `var` of the body, and the other is not.
    let locals: Vec<(String, LocalKind)> = body(&checked, "bump")
        .locals
        .iter()
        .map(|local| (local.name.clone(), local.kind))
        .collect();
    assert_eq!(
        locals,
        [
            ("count".to_string(), LocalKind::Var),
            ("by".to_string(), LocalKind::Parameter)
        ]
    );
    let module = checked.program.module("m").expect("module m exists");
    let bump = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "bump")
        .expect("it is declared");
    let Detail::Callable(signature) = &module.details[bump] else {
        panic!("`bump` is a function");
    };
    assert_eq!(
        signature
            .parameters
            .iter()
            .map(|parameter| parameter.var)
            .collect::<Vec<_>>(),
        [true, false]
    );
}

/// FN-15: "What is read-only rejects, a `let`, a parameter that is not
/// `var`, a constant, or an iteration binding (`binding.immutable`); so
/// does what is no place, a literal or what a call gives
/// (`argument.place`) ... It is always given: it has no default, and is
/// not left out where its type is written `T?` (UNIT-8)."
#[test]
fn what_is_no_place_is_not_given_to_a_var_parameter() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            "const LIMIT: i64 = 3\n",
            "const fn made() -> i64 => 1\n",
            // Line 11.
            "const fn literal() -> i64 {\n",
            "    bump(1, 2)\n",
            "    return 1\n",
            "}\n",
            "const fn called() -> i64 {\n",
            "    bump(made(), 2)\n",
            "    return 1\n",
            "}\n",
            "const fn summed() -> i64 {\n",
            "    var n: i64 = 1\n",
            "    bump(n + 1, 2)\n",
            "    return n\n",
            "}\n",
            "const fn fixed() -> i64 {\n",
            "    let held = 0\n",
            "    bump(held, 2)\n",
            "    return held\n",
            "}\n",
            "const fn parameter(count: i64) -> i64 {\n",
            "    bump(count, 2)\n",
            "    return count\n",
            "}\n",
            "const fn constant() -> i64 {\n",
            "    bump(LIMIT, 2)\n",
            "    return 1\n",
            "}\n",
            "const fn iterated(values: list<i64>) -> i64 {\n",
            "    for value in values { bump(value, 1) }\n",
            "    return 1\n",
            "}\n",
            // A field of a `let` is read-only all the way down.
            "const fn inside(values: list<i64>) -> i64 {\n",
            "    let held = values\n",
            "    bump(held[0], 1)\n",
            "    return 1\n",
            "}\n",
            // UNIT-8: a `var` parameter is given though it is nullable.
            "const fn omitted() -> i64 {\n",
            "    clear()\n",
            "    return 1\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:10 type/argument.place FN-15",
            "m.hgl:16:10 type/argument.place FN-15",
            "m.hgl:21:10 type/argument.place FN-15",
            "m.hgl:26:10 name/binding.immutable FN-15",
            "m.hgl:30:10 name/binding.immutable FN-15",
            "m.hgl:34:10 name/binding.immutable FN-15",
            "m.hgl:38:32 name/binding.immutable FN-15",
            "m.hgl:43:10 name/binding.immutable FN-15",
            "m.hgl:47:5 type/argument.missing EXPR-2",
        ]
    );
}

/// FN-15: "Its type is an ordinary value type or `endpoint<T>`, and no
/// capability's (TIME-8), which no place holds (`parameter.var`) ... A
/// temporal `fn` and a temporal candidate declare none (`parameter.var`)
/// ... An operator may mark a parameter `var`".
#[test]
fn no_temporal_function_declares_a_var_parameter() {
    let checked = module(concat!(
        "fn ticking(var value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "fn wired(var value: i64) -> i64 => value\n",
        "operator joined(var lhs: i64, rhs: i64) -> i64\n",
        "operator plain(lhs: i64, rhs: i64) -> i64\n",
        // Line 8: a value candidate may where its operator marks none.
        "impl const fn plain(var lhs: i64, rhs: i64) -> i64 => lhs\n",
        "native fn outside(var value: i64) -> i64\n",
        "const fn logged(var logger: Logger) -> i64 => 1\n",
        // A value function, and a native one, may.
        "const fn fine(var value: i64) { value = 1 }\n",
        "native const fn grown(var values: list<i64>, item: i64)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:12 function-kind/parameter.var FN-15",
            "m.hgl:5:10 function-kind/parameter.var FN-15",
            "m.hgl:9:19 function-kind/parameter.var FN-15",
            "m.hgl:10:17 function-kind/parameter.var FN-15",
        ]
    );
}

/// FN-15: "A function that declares one is not lifted (FN-6) ... No
/// argument of such a call is a connection (`connection.as_constant`),
/// and the function is no target of an `eval` (`eval.target`)."
#[test]
fn a_function_with_a_var_parameter_is_not_lifted() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            // Line 9: `value` is a connection in a graph.
            "fn wired(value: i64) -> i64 {\n",
            "    var sum: i64 = 0\n",
            "    bump(sum, value)\n",
            "    return value\n",
            "}\n",
            "test evaluated {\n",
            "    eval clear(value: [1])\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:15 phase/connection.as_constant FN-15",
            "m.hgl:15:10 type/eval.target FN-15",
        ]
    );
}

/// FN-15: a place "holds an ordinary value of the parameter's type".
/// The call gives the place what the parameter holds when the function
/// returns, so a place of a narrower type takes none: an `i64` place
/// is given to no `i64?` parameter, though an `i64` is a value of an
/// `i64?`, nor a struct's place to a parameter of its abstract parent.
#[test]
fn a_place_is_of_the_var_parameters_type() {
    let checked = module(&format!(
        "{DECLARED}{}",
        concat!(
            "abstract struct Shape {\n",
            "    name: str\n",
            "}\n",
            "struct Circle: Shape {\n",
            "    radius: f64\n",
            "}\n",
            "const fn reshape(var shape: Shape, other: Shape) {{ shape = other }}\n",
            "native const fn grow<V>(var values: list<V>, item: V)\n",
            // Line 17.
            "const fn narrower() -> i64 {{\n",
            "    var n: i64 = 1\n",
            "    clear(n)\n",
            "    return n\n",
            "}}\n",
            "const fn inherited(other: Shape) -> f64 {{\n",
            "    var circle: Circle = Circle(name: \"c\", radius: 1.0)\n",
            "    reshape(circle, other)\n",
            "    return circle.radius\n",
            "}}\n",
            "const fn element() -> i64 {{\n",
            "    var items: list<i64> = [1]\n",
            "    clear(items[0])\n",
            "    return items[0]\n",
            "}}\n",
            // Each of these is of the parameter's type.
            "const fn same(other: Shape) -> i64 {{\n",
            "    var n: i64? = 1\n",
            "    clear(n)\n",
            "    var shape: Shape = other\n",
            "    reshape(shape, other)\n",
            "    var names: list<str> = []\n",
            "    grow(names, \"a\")\n",
            "    var maybe: list<i64?> = []\n",
            "    grow(maybe, 1)\n",
            "    return 1\n",
            "}}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:11 type/type.mismatch FN-15",
            "m.hgl:24:13 type/type.mismatch FN-15",
            "m.hgl:29:11 type/type.mismatch FN-15",
        ]
    );
}

/// FN-15: "A call assigns the place". So a call is held to what an
/// assignment of the place is. NATIVE-6, TYPE-16: a property of a
/// native value or of a delta is read and not assigned, whatever holds
/// the value. CTRL-14: in a graph a `var` that holds an ordinary value
/// is not assigned in a branch selected at runtime. CTRL-15: one
/// declared outside a loop that makes a child for each member is not
/// carried into it.
#[test]
fn a_call_that_assigns_a_place_is_held_to_what_an_assignment_is() {
    let checked = module(concat!(
        "native type Handle {\n",
        "    size: i64\n",
        "}\n",
        "native const fn made() -> Handle\n",
        "const fn bump(var count: i64, by: i64) { count += by }\n",
        "const fn property() -> i64 {\n",
        "    var handle: Handle = made()\n",
        "    bump(handle.size, 1)\n",
        "    return 1\n",
        "}\n",
        "const fn keep(var members: set<i64>) { let one = 1 }\n",
        // Inside a list, and a delta's own property.
        "const fn changed(change: delta<set<i64>>) -> i64 {\n",
        "    var held: delta<set<i64>> = change\n",
        "    var handles: list<Handle> = [made()]\n",
        "    bump(handles[0].size, 1)\n",
        "    keep(held.added)\n",
        "    return 1\n",
        "}\n",
        "fn passes(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        // Line 23: assigned where the graph is built, which is fine.
        "fn built(value: i64) -> i64 {\n",
        "    var n: i64 = 0\n",
        "    bump(n, 1)\n",
        "    return passes(value)\n",
        "}\n",
        "fn branched(rising: bool, value: i64) -> i64 {\n",
        "    var n: i64 = 0\n",
        "    var rows: list<i64> = [0]\n",
        "    if rising {\n",
        "        bump(n, 1)\n",
        "        bump(rows[0], 1)\n",
        "    }\n",
        "    return passes(value)\n",
        "}\n",
        "fn looped(values: set<i64>, value: i64) -> i64 {\n",
        "    var n: i64 = 0\n",
        "    for member in values { bump(n, 1) }\n",
        "    return passes(value)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:10 name/binding.immutable NATIVE-6",
            "m.hgl:16:10 name/binding.immutable NATIVE-6",
            "m.hgl:17:10 name/binding.immutable TYPE-16",
            "m.hgl:32:14 type/binding.category CTRL-14",
            "m.hgl:33:14 type/binding.category CTRL-14",
            "m.hgl:39:19 type/for.sequence CTRL-15",
        ]
    );
}

/// Core's LIST-1 and LIST-2: `append` and `extend` are core's native
/// functions, bound in every module (UNIT-11), and each takes its list
/// as a `var` parameter (LIST-3, FN-15): the list is a place, of the
/// list type the item is of.
#[test]
fn cores_append_and_extend_take_a_place() {
    let checked = module(concat!(
        "const fn grown() -> list<i64> {\n",
        "    var entries: list<i64> = [1]\n",
        "    append(entries, 2)\n",
        "    extend(entries, [3, 4])\n",
        "    return entries\n",
        "}\n",
        "fn gathered(value: i64) -> i64 {\n",
        "    cache seen: list<i64> = []\n",
        "    when {\n",
        "        append(seen, value)\n",
        "        return seen[0]\n",
        "    }\n",
        "}\n",
        // Line 15: no place, a read-only one, and an item of another
        // type.
        "const fn literal() -> i64 {\n",
        "    append([1], 2)\n",
        "    return 1\n",
        "}\n",
        "const fn fixed() -> i64 {\n",
        "    let entries = [1]\n",
        "    extend(entries, [2])\n",
        "    return 1\n",
        "}\n",
        "const fn mixed() -> i64 {\n",
        "    var entries: list<i64> = [1]\n",
        "    append(entries, \"two\")\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:12 type/argument.place FN-15",
            "m.hgl:21:12 name/binding.immutable FN-15",
            "m.hgl:26:21 type/type.mismatch EXPR-5",
        ]
    );
}

/// FN-15: "So may a value candidate of an operator (GEN-6) ... A
/// temporal `fn` and a temporal candidate declare none (`parameter.var`)
/// ... One the operator leaves unmarked a value candidate may mark. The
/// mark ranks no candidate ... a call of an operator is resolved as any
/// other, and the candidate it resolves to says which of its arguments
/// are places." GEN-16b, condition 3: "A
/// requirement gives no connection, so a `var` mark drops no value
/// candidate", and GEN-16g: "A body is still checked against the candidate
/// its instance selects (GEN-7, I2): where that one marks a parameter
/// `var`, the argument given is a place".
#[test]
fn a_value_candidate_says_which_of_its_arguments_are_places() {
    let checked = module(concat!(
        "operator push<C, V>(values: C, item: V)\n",
        "impl const fn push(var values: list<i64>, item: i64) { append(values, item) }\n",
        "impl const fn push(var values: dict<str, i64>, item: str) { values[item] = 1 }\n",
        "const fn used() -> i64 {\n",
        "    var entries: list<i64> = [1]\n",
        "    push(entries, 2)\n",
        "    var seen: dict<str, i64> = {:}\n",
        "    push(seen, \"a\")\n",
        "    return entries[1]\n",
        "}\n",
        // Line 12: the candidate is selected by the types of the
        // arguments, and then says its first is a place.
        "const fn refused() -> i64 {\n",
        "    let fixed = [1]\n",
        "    push([1], 2)\n",
        "    push(fixed, 2)\n",
        "    return 1\n",
        "}\n",
        // Line 18: a temporal candidate declares none.
        "operator tick<T>(value: T) -> T\n",
        "impl fn tick(var value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        // Line 22: the requirement holds, and the body gives a place.
        "const fn filled<C>(values: C) -> C requires push(C, i64) {\n",
        "    var held = values\n",
        "    push(held, 1)\n",
        "    return held\n",
        "}\n",
        "const fn asks() -> list<i64> => filled([1])\n",
        // Line 28: a `var` parameter is always given, though its type
        // is written `T?`, so omission excludes this candidate (GEN-6g).
        "operator clear(value: i64?)\n",
        "impl const fn clear(var value: i64?) { value = null }\n",
        "const fn cleared() -> i64 {\n",
        "    var count: i64? = 1\n",
        "    clear(count)\n",
        "    clear()\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:10 type/argument.place FN-15",
            "m.hgl:15:10 name/binding.immutable FN-15",
            "m.hgl:19:14 function-kind/parameter.var FN-15",
            "m.hgl:33:5 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// Each finding of `checked` as its line and code: what these tests say of
/// it, and not where in the line it stands.
fn lines(checked: &common::Checked) -> Vec<String> {
    checked
        .judging()
        .map(|finding| {
            let line = finding.at.split(':').nth(1).expect("a line");
            format!("{line} {}", finding.code)
        })
        .collect()
}

/// FN-15, GEN-6c: "An operator may mark a parameter `var` ... every
/// candidate then marks it". A call of it gives a place, as a call of any
/// candidate that marks one does.
#[test]
fn a_call_of_an_operator_that_marks_a_parameter_gives_a_place() {
    let checked = module(concat!(
        "operator bump<T>(var value: T, by: T)\n",
        "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
        "const fn used() -> i64 {\n",
        "    var n = 5\n",
        "    bump(n, 2)\n",
        "    return n\n",
        "}\n",
        // Line 9.
        "const fn refused(given: i64) {\n",
        "    bump(3, 2)\n",
        "    let fixed = 1\n",
        "    bump(fixed, 2)\n",
        "    bump(given, 2)\n",
        "}\n",
        // Line 15: a node's state is a place too, and an input is none.
        "fn counted(by: i64) -> i64 {\n",
        "    state total: i64 = 0\n",
        "    when {\n",
        "        bump(total, by)\n",
        "        bump(by, total)\n",
        "        return total\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "10 type/argument.place",
            "12 name/binding.immutable",
            "13 name/binding.immutable",
            "19 name/binding.immutable",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6c, GEN-23: "A candidate that leaves one out rejects where it is
/// declared", a temporal one among them, which may not mark it either
/// (FN-15): "the operator has value candidates alone".
#[test]
fn every_candidate_keeps_the_var_of_its_operator() {
    let checked = module(concat!(
        "operator bump<T>(var value: T, by: T)\n",
        "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
        "impl const fn bump(value: f64, by: f64) { let seen = value }\n",
        "impl fn bump(value: bool, by: bool) { when { let seen = value } }\n",
        "impl fn bump(var value: str, by: str) { when { let seen = by } }\n",
        // Line 7: `by` is plain, and a candidate may mark it.
        "impl const fn bump(var value: date, var by: date) { by = value }\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "4 operator/impl.parameter",
            "5 operator/impl.parameter",
            "6 function-kind/parameter.var",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16g: "An argument of a requirement may state a modifier, `var` or
/// `const`, before its type: the requirement then holds only where the
/// candidate selected marks that parameter so. One that states none holds
/// whatever the candidate marks."
#[test]
fn a_requirement_asks_for_the_mark_of_the_candidate_selected() {
    let checked = module(concat!(
        "operator bump<T>(value: T, by: T)\n",
        "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
        "impl const fn bump(value: str, by: str) { let seen = value }\n",
        "impl const fn bump(const value: f64, by: f64) { let seen = value }\n",
        "operator place<T>(value: T) -> i64\n",
        "impl const fn place<T>(value: T) -> i64 requires bump(var T, T) => 1\n",
        "operator fixed<T>(value: T) -> i64\n",
        "impl const fn fixed<T>(value: T) -> i64 requires bump(const T, T) => 1\n",
        "operator either<T>(value: T) -> i64\n",
        "impl const fn either<T>(value: T) -> i64 requires bump(T, T) => 1\n",
        "operator neither<T>(value: T) -> i64\n",
        "impl const fn neither<T>(value: T) -> i64 requires !bump(var T, T) => 1\n",
        // Line 14: an `i64`, a `str`, an `f64` and a `bool`, which has no
        // candidate.
        "const fn p1() -> i64 => place(1)\n",
        "const fn p2() -> i64 => place(\"a\")\n",
        "const fn p3() -> i64 => place(1.5)\n",
        "const fn p4() -> i64 => place(true)\n",
        // Line 18.
        "const fn f1() -> i64 => fixed(1)\n",
        "const fn f2() -> i64 => fixed(\"a\")\n",
        "const fn f3() -> i64 => fixed(1.5)\n",
        "const fn f4() -> i64 => fixed(true)\n",
        // Line 22.
        "const fn e1() -> i64 => either(1)\n",
        "const fn e2() -> i64 => either(\"a\")\n",
        "const fn e3() -> i64 => either(1.5)\n",
        "const fn e4() -> i64 => either(true)\n",
        // Line 26.
        "const fn n1() -> i64 => neither(1)\n",
        "const fn n2() -> i64 => neither(\"a\")\n",
        "const fn n3() -> i64 => neither(1.5)\n",
        "const fn n4() -> i64 => neither(true)\n",
    ));
    let unmet = [15, 16, 17, 18, 19, 21, 25, 26]
        .map(|line| format!("{line} operator/operator.no_candidate"));
    assert_eq!(lines(&checked), unmet, "{}", checked.report);
}

/// GEN-16g, condition 2: a generic body states that it gives a place, and a
/// function it calls may ask for the same. What that function asks of an
/// operator is judged in each instance, and not where the body is declared
/// (GEN-7c, condition 6): `plain` stands, and its `i64` instance holds.
#[test]
fn a_generic_body_passes_on_the_modifier_it_states() {
    let twice = concat!(
        "const fn twice<T>(var total: T, by: T) requires bump(var T, T) {\n",
        "    bump(total, by)\n",
        "    bump(total, by)\n",
        "}\n",
    );
    let marked = module(&format!(
        "{}{twice}{}",
        concat!(
            "operator bump<T>(var value: T, by: T)\n",
            "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
        ),
        concat!(
            // Line 8: every candidate marks it, so either form says the same.
            "const fn through<T>(var total: T, by: T) requires bump(var T, T) { twice(total, by) }\n",
            "const fn plain<T>(var total: T, by: T) requires bump(T, T) { twice(total, by) }\n",
            "const fn used() -> i64 {\n",
            "    var n = 5\n",
            "    twice(n, 1)\n",
            "    through(n, 1)\n",
            "    plain(n, 1)\n",
            "    return n\n",
            "}\n",
        )
    ));
    assert_eq!(lines(&marked), [""; 0], "{}", marked.report);

    let unmarked = module(&format!(
        "{}{twice}{}",
        concat!(
            "operator bump<T>(value: T, by: T)\n",
            "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
            "impl const fn bump(value: str, by: str) { let seen = value }\n",
        ),
        concat!(
            // Line 9: the `str` candidate takes no place.
            "const fn through<T>(var total: T, by: T) requires bump(var T, T) { twice(total, by) }\n",
            "const fn plain<T>(var total: T, by: T) requires bump(T, T) { twice(total, by) }\n",
            "const fn used() {\n",
            "    var n = 5\n",
            "    twice(n, 1)\n",
            "    through(n, 1)\n",
            "    plain(n, 1)\n",
            "    var text = \"a\"\n",
            "    twice(text, \"b\")\n",
            "}\n",
        )
    ));
    assert_eq!(
        lines(&unmarked),
        ["17 constraint/requires.unmet"],
        "{}",
        unmarked.report
    );
}

/// GEN-25: a modifier stands "nowhere else: before an argument of a
/// constraint predicate, `associative(var f)`, or before what is no type".
#[test]
fn a_modifier_stands_before_a_type_of_an_operator_requirement() {
    let checked = module(concat!(
        "operator bump<T>(value: T, by: T)\n",
        "const fn law<T>(f: const fn(T, T) -> T, x: T) -> i64 requires associative(var f) => 1\n",
        "const fn value<T>(x: T) -> i64 requires bump(var T, const 7) => 1\n",
        "const fn braced<T>(x: T) -> i64 requires bump(var {i64, str}, T) => 1\n",
        // GEN-17: a pack's member is a type after a modifier too.
        "const fn members<...Ps>(values: ...Ps) -> i64\n",
        "    requires each k in arg_keys(Ps) { bump(var Ps[k], Ps[k]) } => 1\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "3 local:constraint/requirement.callee",
            "4 constraint/requirement.operand",
            "5 constraint/requirement.operand",
        ],
        "{}",
        checked.report
    );
}

/// FN-15: "A `var` parameter of `endpoint<T>` ... is an output: it takes
/// `out`, or a place in it, in a `when` (TIME-7) ... An `endpoint<T>`
/// parameter that is not `var` takes an input or `out` and writes neither
/// (TIME-9). An input given to a `var` endpoint parameter rejects, as what
/// is read-only does (`binding.immutable`), and a call that gives `out` to
/// one stands in a `when` (`out.lifecycle`, TIME-7)."
#[test]
fn a_var_endpoint_parameter_takes_out_or_a_place_in_it() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "native const fn lend<T>(var target: endpoint<T>, value: T)\n",
        "native const fn seen<T>(input: endpoint<T>) -> bool\n",
        "fn whole(x: i64) -> i64 {\n",
        "    inject out\n",
        "    when { lend(out, x) }\n",
        "}\n",
        // Line 10.
        "fn piece(x: i64) -> Quote {\n",
        "    inject out\n",
        "    when {\n",
        "        lend(out.bid, x)\n",
        "        if seen(out.bid) && seen(x) { lend(out.ask, x) }\n",
        "    }\n",
        "}\n",
        "fn entry(x: i64) -> dict<i64, i64> {\n",
        "    inject out\n",
        "    when { lend(out[x], x) }\n",
        "}\n",
        // Line 21: an input and a child of one are read-only, and `start`
        // and `stop` write no output.
        "fn refused(x: i64, q: Quote) -> i64 {\n",
        "    inject out\n",
        "    start { lend(out, 1) }\n",
        "    when {\n",
        "        lend(x, 1)\n",
        "        lend(q.bid, 1)\n",
        "        lend(3, 1)\n",
        "    }\n",
        "    stop { lend(out, 1) }\n",
        "}\n",
        // Line 31: TIME-9, a graph has no output of its own to give.
        "fn wired(x: i64) -> i64 {\n",
        "    lend(x, 1)\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "23 phase/out.lifecycle",
            "25 name/binding.immutable",
            "26 name/binding.immutable",
            "27 phase/endpoint.argument",
            "29 phase/out.lifecycle",
            "32 phase/endpoint.argument",
        ],
        "{}",
        checked.report
    );
}

/// FN-16: `out` of a `ref` result, and a part of it, takes a designation and
/// no value.
#[test]
fn a_var_endpoint_parameter_writes_no_ref_result() {
    let checked = module(concat!(
        "native const fn lend<T>(var target: endpoint<T>, value: T)\n",
        "fn node(ref low: i64, x: i64) -> ref i64 {\n",
        "    inject out\n",
        "    when {\n",
        "        lend(out, x)\n",
        "        return low\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        lines(&checked),
        ["6 name/binding.immutable"],
        "{}",
        checked.report
    );
}

/// FN-15, TYPE-12: a native value function alone declares an endpoint
/// parameter, a `var` one as any other. GEN-6c.5: "A native candidate may
/// take a parameter its operator declares `var` of a type L as a `var`
/// `endpoint<L>` ... L is then the payload's type".
#[test]
fn a_native_candidate_takes_the_output_of_its_operators_type() {
    let checked = module(concat!(
        "operator bump<T>(var value: T, by: T)\n",
        "impl const fn bump(var value: i64, by: i64) { value = value + by }\n",
        "native impl const fn bump<T>(var value: endpoint<T>, by: T) requires bump(var T, T)\n",
        // Line 5: a place of a value is no output, whatever its type.
        "const fn used() -> i64 {\n",
        "    var n = 5\n",
        "    bump(n, 2)\n",
        "    var text = \"a\"\n",
        "    bump(text, \"b\")\n",
        "    return n\n",
        "}\n",
    ));
    assert_eq!(
        lines(&checked),
        ["9 operator/operator.no_candidate"],
        "{}",
        checked.report
    );
    let checked = module(concat!(
        "operator bump(var value: i64, by: i64)\n",
        "native impl const fn bump(var value: endpoint<str>, by: i64)\n",
        "const fn lent(var target: endpoint<i64>) {}\n",
        "operator taken(var target: endpoint<i64>)\n",
        // Line 6: the operator marks neither, so neither takes an output.
        "operator kept<T>(value: T)\n",
        "native impl const fn kept(var value: endpoint<i64>)\n",
        "operator kept_integer(value: i64)\n",
        "native impl const fn kept_integer(var value: endpoint<i64>)\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "3 operator/impl.parameter",
            "4 type/endpoint.position",
            "5 type/endpoint.position",
            "7 operator/impl.parameter",
            "9 operator/impl.parameter",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6c.5: "no generic parameter is bound to an endpoint" (#5479). So a
/// candidate takes no plain endpoint, whatever type its operator gives the
/// parameter. A native function that is no candidate borrows one as before.
#[test]
fn a_candidate_takes_no_plain_endpoint() {
    let checked = module(concat!(
        "operator probe<T>(input: T) -> bool\n",
        "native impl const fn probe(input: endpoint<i64>) -> bool\n",
        "operator open<T>(input: T) -> bool\n",
        "native impl const fn open<U>(input: endpoint<U>) -> bool\n",
        "operator fixed(input: i64) -> bool\n",
        "native impl const fn fixed(input: endpoint<i64>) -> bool\n",
        "operator written<T>(var target: T) -> bool\n",
        "native impl const fn written(var target: endpoint<i64>) -> bool\n",
        "native const fn seen<T>(input: endpoint<T>) -> bool\n",
        "fn used(x: i64) -> bool {\n",
        "    when { return seen(x) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:28 operator/impl.parameter GEN-6",
            "m.hgl:5:30 operator/impl.parameter GEN-6",
            "m.hgl:7:28 operator/impl.parameter GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6a.4, GEN-6e.2, TYPE-12: a candidate "may declare further options of
/// its own", and an endpoint is the type of a parameter of any native value
/// function. GEN-6c.5 speaks of the operator's parameters alone, so an option
/// that the operator does not declare may borrow one (#5649).
#[test]
fn an_option_of_a_native_candidate_may_be_an_endpoint() {
    let checked = module(concat!(
        "operator probe(x: i64) -> bool\n",
        "native impl const fn probe(x: i64, other: endpoint<i64>) -> bool\n",
        "operator lend_to(x: i64) -> bool\n",
        "native impl const fn lend_to(x: i64, var target: endpoint<i64>) -> bool\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-18: a compound assignment "may carry configuration after its token,
/// `count //={zero: .fail} step`, bound as a symbol's is (EXPR-10)". Core's
/// ASG-2 puts the options "in braces after the token"; one that is not
/// declared is `argument.unknown`. Core's ASG-7: "For a place that holds the
/// plain type, and for one that holds a nullable, `.error` has no candidate
/// (`operator.no_candidate`)".
#[test]
fn a_compound_assignment_is_configured_as_its_symbol() {
    let checked = module(concat!(
        "const fn used(step: i64) -> i64 {\n",
        "    var count = 7\n",
        "    count //={zero: .fail} step\n",
        "    var rows = [8, 9]\n",
        "    rows[0] %={zero: .fail} step\n",
        "    var ratio: result<f64, error> = ok(8.0)\n",
        "    ratio /={zero: .error} 2.0\n",
        "    return count\n",
        "}\n",
        // Line 11.
        "const fn refused(step: i64) {\n",
        "    var count = 7\n",
        "    count //={zero: .error} step\n",
        "    var rows = [8.0]\n",
        "    rows[0] /={zero: .error} 2.0\n",
        "    count //={nought: .fail} step\n",
        "    let fixed = 7\n",
        "    fixed //={zero: .fail} step\n",
        "}\n",
    ));
    assert_eq!(
        lines(&checked),
        [
            "13 operator/operator.no_candidate",
            "15 operator/operator.no_candidate",
            "16 name/argument.unknown",
            "18 name/binding.immutable",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16b, condition 3, and GEN-16g, condition 3: the requirement holds
/// though the candidate takes a place, and the body that gives none is
/// rejected in its instance, at the call that made it.
#[test]
fn a_required_candidate_is_given_a_place_in_each_instance() {
    let checked = module(concat!(
        "operator push<C, V>(values: C, item: V)\n",
        "impl const fn push(var values: list<i64>, item: i64) { append(values, item) }\n",
        "impl const fn push(values: str, item: i64) { let seen = values }\n",
        "const fn filled<C>(values: C) -> i64 requires push(C, i64) {\n",
        "    push(values, 1)\n",
        "    return 1\n",
        "}\n",
        "const fn text() -> i64 => filled(\"a\")\n",
        "const fn numbers() -> i64 => filled([1])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:30 name/binding.immutable FN-15"],
        "{}",
        checked.report
    );
}

/// FN-15, FN-16: a binder the parser found no name for moves no mark to the
/// parameter after it: each is reported at the mark written before its own
/// name (#1528).
#[test]
fn a_nameless_binder_moves_no_mark() {
    let checked = common::check_broken(&[(
        "m.hgl",
        "module m\nfn both(var, var x: i64) {}\nfn other(ref, var x: i64) { when { } }\nfn signal_mark(var, ref s: signal) { when { } }\nfn window_mark(var, ref w: rolling_window<i64, 2>) { when { } }\n",
    )]);
    let marks: Vec<(&str, &str)> = checked
        .findings
        .iter()
        .map(|finding| (finding.at.as_str(), finding.primary.as_str()))
        .collect();
    assert_eq!(
        marks,
        [
            ("m.hgl:2:14", "var"),
            ("m.hgl:3:15", "var"),
            ("m.hgl:4:21", "ref"),
            ("m.hgl:5:21", "ref"),
        ],
        "{}",
        checked.report
    );
}

/// TYPE-5, EXPR-9, FN-15: the set candidate can infer its element
/// from the key, but a dictionary literal still needs a mutable place.
#[test]
fn a_dictionary_literal_given_to_remove_is_not_a_place() {
    let checked = module(
        r#"const fn from_literal(key: str) {
    remove({"a": 1}, "a")
    remove({key: 1}, key)
}
struct Pair { p: i64 }
const fn from_struct_key(key: Pair) {
    remove({key: 1}, key)
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:12 type/argument.place FN-15",
            "m.hgl:4:12 type/argument.place FN-15",
            "m.hgl:8:12 type/argument.place FN-15",
        ],
        "{}",
        checked.report
    );
}
