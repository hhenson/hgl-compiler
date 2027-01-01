//! Tuples, lists, sets and dictionaries, and the construction and reads of
//! structs and enums.

use super::{NONE, messages};
use crate::common::{body, check, check_broken, locals, module};
use hgl_analyser::hir::{Callee, ExprKind, Stmt};

/// TYPE-6: "A field whose type is an abstract struct holds every struct
/// that inherits from it": a value of a struct is a value of the
/// abstract structs it inherits from. TYPE-3: "Generic applications are
/// invariant."
#[test]
fn a_struct_is_a_value_of_the_abstract_structs_it_inherits_from() {
    let checked = module(concat!(
        "abstract struct Base { id: i64 }\n",
        "abstract struct Middle : Base { }\n",
        "struct Child : Middle { }\n",
        "struct Other { id: i64 }\n",
        "abstract struct Boxed<T> { value: T }\n",
        "struct Whole : Boxed<i64> { }\n",
        "const fn up(x: Child) -> Base => x\n",
        "const fn near(x: Child) -> Middle? => x\n",
        "const fn other(x: Other) -> Base => x\n",
        "const fn down(x: Base) -> Child => x\n",
        "const fn boxed(x: Whole) -> Boxed<i64> => x\n",
        "const fn unboxed(x: Whole) -> Boxed<str> => x\n",
        // GEN-10: a type pack passed on to a parent gives it the types
        // the struct is given.
        "abstract struct Wide<...Ts> { width: i64 }\n",
        "struct Narrow<...Ts> : Wide<...Ts> { }\n",
        "const fn packed(x: Narrow<i64>) -> Wide<i64> => x\n",
        // A parameter of the function is a type like any other.
        "struct Kept<T> : Boxed<T> { }\n",
        "const fn kept<T>(x: Kept<T>) -> Boxed<T> => x\n",
        "const fn lost<T>(x: Kept<T>) -> Boxed<i64> => x\n",
        "const fn repacked(x: Narrow<i64>) -> Wide<str> => x\n",
        "const fn open<...Us>(x: Narrow<...Us>) -> Wide<...Us> => x\n",
        "abstract struct Ended<...Ts, U> { last: U }\n",
        "struct Last<...Ts, U> : Ended<...Ts, U> { }\n",
        "const fn ended(x: Last<i64, str>) -> Ended<i64, str> => x\n",
        "const fn swapped(x: Last<i64, str>) -> Ended<str, i64> => x\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:37 type/type.mismatch EXPR-5",
            "m.hgl:11:36 type/type.mismatch EXPR-5",
            "m.hgl:13:45 type/type.mismatch EXPR-5",
            "m.hgl:19:47 type/type.mismatch EXPR-5",
            "m.hgl:20:51 type/type.mismatch EXPR-5",
            "m.hgl:25:59 type/type.mismatch EXPR-5",
        ]
    );
}

/// TYPE-6: a struct that reaches its parents by many lines is still a
/// value of each: a ladder of diamonds beside the parent expected does
/// not hide it.
#[test]
fn a_parent_is_found_beside_a_ladder_of_diamonds() {
    const RUNGS: usize = 24;
    let mut text =
        String::from("abstract struct Base { id: i64 }\nabstract struct Left : Base { }\n");
    // Each rung has two structs that both inherit from the two of the
    // rung below: twice as many lines of parents at every rung.
    text.push_str("abstract struct A0 { }\nabstract struct B0 { }\n");
    for rung in 1..=RUNGS {
        let below = rung - 1;
        text.push_str(&format!(
            "abstract struct A{rung} : A{below}, B{below} {{ }}\nabstract struct B{rung} : A{below}, B{below} {{ }}\n"
        ));
    }
    text.push_str(&format!("struct Child : Left, A{RUNGS} {{ }}\n"));
    text.push_str("const fn up(x: Child) -> Base => x\n");
    let checked = module(&text);
    assert_eq!(checked.summary(), NONE);
}

// ---- Tuples and sequences ----

/// EXPR-9: "The use site and expected type constrain element types ...
/// With no expected type, value entries make a list of the one type
/// they have: `[1, 2.5]` is a `list<f64>` ... and `[1, null]` a
/// `list<i64?>`. Entries of two types reject, and so do entries that
/// give no type: `[]`, `[null]`."
#[test]
fn a_sequence_takes_its_type_from_its_place_or_its_values() {
    let checked = module(concat!(
        "const fn sequences(a: i64) {\n",
        "    let whole = [1, a]\n",
        "    let real = [1, 2.5]\n",
        "    let mixed = [1, \"a\"]\n",
        "    let wanted: list<f64> = [1, a]\n",
        "    let members: set<i64> = {1, 2}\n",
        "    let wrong: list<str> = [\"a\", 2]\n",
        "    let empty = []\n",
        "    let pair = (1, \"a\")\n",
        "    let wanted_pair: tuple<f64, str> = (a, \"a\")\n",
        "    let wrong_pair: tuple<i64, i64> = (1, \"a\")\n",
        // TYPE-14: a `T?` is "either a T or null", so what is expected
        // of a sequence or a tuple that is no `null` is the `T`.
        "    let maybe: set<i64>? = {1, 2}\n",
        "    let maybe_real: list<f64>? = [1, a]\n",
        "    let maybe_pair: tuple<f64, str>? = (a, \"a\")\n",
        "    let maybe_wrong: list<str>? = [1]\n",
        // TYPE-10: "Size participates in identity."
        "    let sized: list<i64, 2> = [1, 2]\n",
        "    let short: list<i64, 2> = [1]\n",
        // A `null` among values makes their type nullable.
        "    let holes = [1, null]\n",
        "    let maybe_holes: list<i64?> = [1, null]\n",
        // A block whose value is `null` is a null entry too, and the
        // entries are read in the order written (CTRL-10).
        "    let in_block = [{ null }, 1]\n",
        "    var late: i64\n",
        "    let ordered = [{\n        late = 1\n        null\n    }, late]\n",
        "    let nothing = [null]\n",
        "}\n",
        "const fn member_set() -> set<i64>? => {1, 2}\n",
        "const fn trio() -> list<i64, 2> => [1, 2, 3]\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:21 type/type.mismatch EXPR-5",
            // EXPR-5: `a` has a type, and is not converted.
            "m.hgl:6:33 type/type.mismatch EXPR-5",
            "m.hgl:8:34 type/type.mismatch EXPR-5",
            "m.hgl:9:17 type/sequence.context_type EXPR-9",
            "m.hgl:11:41 type/type.mismatch EXPR-5",
            "m.hgl:12:43 type/type.mismatch EXPR-5",
            "m.hgl:14:38 type/type.mismatch EXPR-5",
            "m.hgl:15:41 type/type.mismatch EXPR-5",
            "m.hgl:16:36 type/type.mismatch EXPR-5",
            "m.hgl:18:31 type/type.mismatch TYPE-10",
            "m.hgl:27:19 type/sequence.context_type EXPR-9",
            "m.hgl:30:36 type/type.mismatch TYPE-10",
        ]
    );
    assert_eq!(
        checked.findings[9].message,
        "this has 1 entry, and a `list<i64, 2>` has 2"
    );
    assert_eq!(
        checked.findings[3].message,
        "nothing here says what this sequence holds: write its type"
    );
    assert_eq!(
        locals(&checked, "sequences"),
        [
            "a: i64",
            "whole: list<i64>",
            "real: list<f64>",
            "mixed: list<i64>",
            "wanted: list<f64>",
            "members: set<i64>",
            "wrong: list<str>",
            "empty: _",
            "pair: tuple<i64, str>",
            "wanted_pair: tuple<f64, str>",
            "wrong_pair: tuple<i64, i64>",
            "maybe: set<i64>?",
            "maybe_real: list<f64>?",
            "maybe_pair: tuple<f64, str>?",
            "maybe_wrong: list<str>?",
            "sized: list<i64, 2>",
            "short: list<i64, 2>",
            "holes: list<i64?>",
            "maybe_holes: list<i64?>",
            "in_block: list<i64?>",
            "late: i64",
            "ordered: list<i64?>",
            "nothing: _",
        ]
    );
}

/// EXPR-9, TYPE-14, GEN-2b: a null inside a tuple needs a nullable
/// place, including when a block or conditional supplies the null. GEN-3c:
/// an equality in the callee's `requires` gives `T`, and so the place.
#[test]
fn a_null_tuple_position_in_a_list_needs_a_nullable_place() {
    for leaf in ["null", "{ null }", "if c { null }"] {
        let list = format!("[(1, {leaf}), (1, 1)]");
        for (requires, code) in [
            ("", Some("null.context_type")),
            (" requires T == tuple<i64, i64>", Some("type.mismatch")),
            (" requires T == tuple<i64, i64?>", None),
        ] {
            let call = format!("const fn use_list(c: bool) -> bool => takes({list})\n");
            let checked = module(&format!(
                "const fn takes<T>(a: list<T>) -> bool{requires} => true\n{call}"
            ));
            let column = call.find("null").expect("the null literal") + 1;
            let summary = checked.summary();
            match code {
                Some(code) => assert!(
                    summary.contains(&format!("m.hgl:3:{column} type/{code} TYPE-14")),
                    "{requires}\n{}",
                    checked.report
                ),
                None => assert!(summary.is_empty(), "{requires}\n{}", checked.report),
            }
        }
        let binding = format!("    let rows = {list}\n");
        let checked = module(&format!("const fn local(c: bool) {{\n{binding}}}\n"));
        let column = binding.find("null").expect("the null literal") + 1;
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:3:{column} type/null.context_type TYPE-14")],
            "{}",
            checked.report
        );
    }

    let checked = module(concat!(
        "const fn local(c: bool, n: i64?) {\n",
        "    let inferred = [(1, { null }), (1, n)]\n",
        "    let written: list<tuple<i64, i64?>> = [(1, if c { null }), (1, 1)]\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(
        locals(&checked, "local"),
        [
            "c: bool",
            "n: i64?",
            "inferred: list<tuple<i64, i64?>>",
            "written: list<tuple<i64, i64?>>",
        ]
    );
}

/// EXPR-9, TYPE-14, ERR-2: replay checks every tuple position and keeps
/// the expected result type for a contextual result tag.
#[test]
fn replay_keeps_the_other_tuple_contexts() {
    let checked = module(concat!(
        "const fn tags(r: result<i64, str>) {\n",
        "    let rows = [(1, r), (1, { ok(2) })]\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);

    let binding = "    let rows = [(1, (1, r)), (1, if c { null } else { (1, ok(2)) })]\n";
    let checked = module(&format!(
        "const fn arms(c: bool, r: result<i64, str>) {{\n{binding}}}\n"
    ));
    let column = binding.find("null").expect("the null literal") + 1;
    assert_eq!(
        checked.summary(),
        [format!("m.hgl:3:{column} type/null.context_type TYPE-14")],
        "{}",
        checked.report
    );

    let binding = "    let rows = [(1, 1), if c { (\"s\", { null }) } else { (\"s\", n) }]\n";
    let checked = module(&format!(
        "const fn mixed(c: bool, n: i64?) {{\n{binding}}}\n"
    ));
    let column = binding.find("\"s\"").expect("the mismatched literal") + 1;
    let at = format!("m.hgl:3:{column}");
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.at == at && finding.code == "type/type.mismatch"),
        "{}",
        checked.report
    );
}

/// EXPR-9, TYPE-14: an enclosing list still reports the inner null
/// after taking back its ordered probe (CTRL-10).
#[test]
fn replay_reports_an_untyped_null_in_a_nested_list() {
    for list in [
        "[[(1, { null }), (1, 1)], [(1, 1)]]",
        "[(0, [(1, { null }), (1, 1)]), (0, [(1, 1)])]",
    ] {
        let binding = format!("    let rows = {list}\n");
        let checked = module(&format!("const fn nested() {{\n{binding}}}\n"));
        let column = binding.find("null").expect("the null literal") + 1;
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:3:{column} type/null.context_type TYPE-14")],
            "{}",
            checked.report
        );
    }
}

/// CTRL-5, TYPE-14: a discarded tail after a return supplies no
/// tuple value and needs no nullable place from list inference.
#[test]
fn replay_does_not_contextualize_a_null_after_return() {
    let checked = module(concat!(
        "const fn early() -> i64 {\n",
        "    let rows = [(1, 1), (1, {\n",
        "        return 2\n",
        "        null\n",
        "    })]\n",
        "    return 3\n",
        "}\n",
    ));
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.code != "type/null.context_type"),
        "{}",
        checked.report
    );
}

// ---- What is not read yet ----

/// ERR-9: what a later pass reads has no type here, and nothing is
/// reported of it or of what uses it.
#[test]
fn a_form_not_read_yet_is_not_reported() {
    let checked = module(concat!(
        "const fn later(a: i64) -> str {\n",
        "    let prelude = missing(a)\n",
        // What the call expects is not known, and so is what the
        // entries of its arguments are expected to be: the `null` and
        // the `[]` inside are not reported.
        "    let nested = missing((null, 1), [[]], [(null, [])])\n",
        "    var total: i64\n",
        "    if (a > 1) {\n        total = 1\n    } else {\n        total = 2\n    }\n",
        "    let after: str = total + prelude\n",
        "    return prelude\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:19 name/name.unknown UNIT-10",
            "m.hgl:4:18 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        locals(&checked, "later"),
        [
            "a: i64",
            "prelude: _",
            "nested: _",
            "total: i64",
            "after: str",
        ]
    );
}

/// ERR-9: where what a place expects is not known, a sequence's entries
/// of two types are not judged: the place may give them one type, as a
/// `list<Shape>` does a `Round` and a `Square`. EXPR-9: with nothing
/// expected, "Entries of two types reject".
#[test]
fn entries_of_two_types_are_judged_only_where_nothing_is_expected() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "const fn shapes(a: Round, b: Square) {\n",
        "    let passed = missing([a, b])\n",
        "    let typed: list<Shape> = [a, b]\n",
        "    let alone = [a, b]\n",
        // A place that is known and holds no sequence reports it, once.
        "    let number: i64 = [1, \"x\"]\n",
        "    let empty: i64 = []\n",
        "    let nested: list<i64> = [[1, \"x\"]]\n",
        // A dictionary's entries are for a later pass.
        "    let named: dict<str, i64> = {:}\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:18 name/name.unknown UNIT-10",
            "m.hgl:8:21 type/type.mismatch EXPR-5",
            "m.hgl:9:23 type/type.mismatch EXPR-5",
            "m.hgl:10:22 type/type.mismatch EXPR-5",
            "m.hgl:11:30 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "nothing binds `missing` here",
            "this is `Square`, and an element, as the first is, is `Round`",
            "this is `list<_>`, and the type written for it is `i64`",
            "this is `list<_>`, and the type written for it is `i64`",
            "this is `list<_>`, and an element is `i64`",
        ]
    );
    assert_eq!(
        locals(&checked, "shapes"),
        [
            "a: Round",
            "b: Square",
            "passed: _",
            "typed: list<Shape>",
            "alone: list<Round>",
            "number: i64",
            "empty: i64",
            "nested: list<i64>",
            "named: dict<str, i64>",
        ]
    );
}

// ---- Calls and constructions ----

/// EXPR-2: "Positional arguments precede named ones; reject duplicates,
/// unknown names, missing required arguments, and wrong types." UNIT-8:
/// "A parameter whose type is written `T?` needs no default to be
/// omitted." FN-4: "runtime/value evaluation chooses the value
/// definition." FN-3: "A runtime body calls only value functions, and so
/// does a value function."
#[test]
fn an_argument_is_given_to_its_parameter() {
    let checked = module(concat!(
        "const fn scale(value: f64, factor: f64 = 2.0, bias: f64? = null, note: str?) -> f64 => value\n",
        "fn temporal(value: f64) -> f64 => value\n",
        "const fn calls(a: i64, text: str) -> f64 {\n",
        "    let plain = scale(1.5)\n",
        "    let widened = scale(1, factor: 2)\n",
        "    let named = scale(value: 1.5, bias: 2.0)\n",
        "    let wrong = scale(text)\n",
        "    let missing = scale(factor: 2.0)\n",
        "    let unknown = scale(1.5, weight: 2.0)\n",
        "    let twice = scale(1.5, value: 2.5)\n",
        "    let order = scale(value: 1.5, 2.5)\n",
        "    let many = scale(1.5, 2.5, 3.5, \"n\", 5.5)\n",
        "    let role = temporal(1.5)\n",
        // A name nothing binds is reported and not read, and its
        // arguments are.
        "    let left = prelude(a, !text)\n",
        "    return plain\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:23 type/type.mismatch EXPR-5",
            "m.hgl:9:19 type/argument.missing EXPR-2",
            "m.hgl:10:30 name/argument.unknown EXPR-2",
            "m.hgl:11:28 name/argument.duplicate EXPR-2",
            "m.hgl:12:35 type/argument.order EXPR-2",
            "m.hgl:13:42 type/argument.unexpected EXPR-2",
            "m.hgl:14:16 function-kind/call.role FN-3",
            "m.hgl:15:16 name/name.unknown UNIT-10",
            "m.hgl:15:28 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `str`, and the parameter `value` is `f64`",
            "`scale` is given no `value`, a parameter with no default",
            "`scale` has no parameter `weight`",
            "`value` is given twice",
            "an argument with no name follows a named one: positional arguments come first",
            "`scale` has 4 parameters, and this is one more",
            "`temporal` is a temporal function, and a value function calls value functions",
            "nothing binds `prelude` here",
            "this is `str`, and the operand of `!` is `bool`",
        ]
    );
    assert_eq!(
        locals(&checked, "calls"),
        [
            "a: i64",
            "text: str",
            "plain: f64",
            "widened: f64",
            "named: f64",
            "wrong: f64",
            "missing: f64",
            "unknown: f64",
            "twice: f64",
            "order: f64",
            "many: f64",
            "role: _",
            "left: _",
        ]
    );
}

/// TYPE-5: "An ordinary constructor supplies complete required data."
/// TYPE-3: "abstract values are not constructible." GEN-2: "A generic
/// struct application supplies all arguments or infers them from
/// constructor fields and expected type." TYPE-7: `.member` "names a
/// member of the enum type its position expects and rejects where none
/// is."
#[test]
fn a_struct_is_made_from_its_fields_and_read_by_them() {
    let checked = module(concat!(
        "struct Quote {\n    bid: f64\n    ask: f64 = 0.0\n    note: str?\n}\n",
        "abstract struct Base { id: i64 }\n",
        "struct Child : Base { extra: f64 }\n",
        "struct Box<T> { value: T }\n",
        "enum Side { buy, sell }\n",
        "const fn build(a: i64, side: Side) -> Quote {\n",
        "    let quote = Quote(bid: 1.5)\n",
        "    let positional = Quote(a, 2.5)\n",
        "    let short = Quote(ask: 1.0)\n",
        "    let extra = Quote(bid: 1.0, mid: 2.0)\n",
        // A parent's fields are given by name, as its own are.
        "    let child = Child(extra: 2.5, id: 1)\n",
        "    let base = Base(id: 1)\n",
        "    let boxed = Box(value: a)\n",
        "    let typed = Box<f64>(value: a)\n",
        "    let expected: Box<str> = Box(value: a)\n",
        "    let bid = quote.bid\n",
        "    let id = child.id\n",
        "    let inner = typed.value\n",
        "    let nothing = quote.mid\n",
        "    let buy = Side.buy\n",
        "    let hold = Side.hold\n",
        "    let implied: Side = .sell\n",
        "    let same = side == .buy && (.sell) != side\n",
        "    let none = .buy\n",
        "    let number: i64 = .buy\n",
        "    return Quote(bid: 1.5, note: \"n\")\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // TYPE-5: a constructor "takes no positional argument."
            "m.hgl:13:28 type/argument.unexpected TYPE-5",
            "m.hgl:13:31 type/argument.unexpected TYPE-5",
            "m.hgl:14:17 type/argument.missing EXPR-2",
            "m.hgl:15:33 name/argument.unknown EXPR-2",
            "m.hgl:17:16 type/struct.abstract TYPE-3",
            // EXPR-5: `a` has a type, and is not converted.
            "m.hgl:19:33 type/type.mismatch EXPR-5",
            "m.hgl:20:41 type/type.mismatch EXPR-5",
            "m.hgl:24:25 name/member.unknown EXPR-7",
            "m.hgl:26:21 name/member.unknown TYPE-7",
            "m.hgl:29:16 type/enum.context_type TYPE-7",
            "m.hgl:30:23 type/enum.context_type TYPE-7",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "a struct's fields are given by name: `Quote(field: value)`",
            "a struct's fields are given by name: `Quote(field: value)`",
            "`Quote` is given no `bid`, a field with no default",
            "`Quote` has no field `mid`",
            "`Base` is an abstract struct and is not constructed",
            "this is `i64`, and the field `value` is `f64`",
            "this is `i64`, and the field `value` is `str`",
            "`Quote` has no field `mid`",
            "`Side` has no member `hold`",
            "`.buy` is a member of the enum its place expects, and nothing here says which",
            "`.buy` is a member of the enum its place expects, and a `i64` is expected here",
        ]
    );
    assert_eq!(
        locals(&checked, "build"),
        [
            "a: i64",
            "side: Side",
            "quote: Quote",
            "positional: Quote",
            "short: Quote",
            "extra: Quote",
            "child: Child",
            "base: Base",
            "boxed: Box<i64>",
            "typed: Box<f64>",
            "expected: Box<str>",
            "bid: f64",
            "id: i64",
            "inner: f64",
            "nothing: _",
            "buy: Side",
            "hold: Side",
            "implied: Side",
            "same: bool",
            "none: _",
            "number: i64",
        ]
    );
}

/// GEN-2: a generic struct "infers them from constructor fields and
/// expected type". Every field given is then of its type with the
/// arguments in place. TYPE-4: a field is optional by its type, the
/// arguments in place.
#[test]
fn a_generic_struct_is_checked_with_its_arguments_in_place() {
    let checked = module(concat!(
        "struct Pair<T> {\n    first: T\n    second: T\n}\n",
        "struct Box<T> { value: T }\n",
        "const fn pairs(a: i64) {\n",
        "    let same = Pair(first: 1, second: a)\n",
        "    let mixed = Pair(first: 1, second: \"x\")\n",
        // The first field declared decides `T`, whatever order they are
        // written in (GEN-2e, #2384).
        "    let narrow = Pair(second: 1.5, first: 1)\n",
        "    let second = mixed.second\n",
        "    let empty: Box<i64?> = Box()\n",
        "    let typed = Box<i64?>()\n",
        "    let needed: Box<i64> = Box()\n",
        // `null` and `.member` take their type from the field, once the
        // other fields have said what `T` is.
        "    let absent = Pair(second: null, first: 1)\n",
        "    let sides = Pair(first: Side.buy, second: .sell)\n",
        "    let nullable: Pair<i64?> = Pair(first: 1, second: null)\n",
        // A parameter is found inside a field's type too.
        "    let listed = Bag(values: [1, a])\n",
        "    let element: str = listed.values[0]\n",
        "    let both = Both(first: 1.5, rest: [1])\n",
        "    let maybe = Maybe(value: a)\n",
        "}\n",
        // A parameter of the function is a type like any other: a field
        // given it is of it.
        "const fn kept<U>(value: U) -> Box<U> => Box<U>(value: value)\n",
        "const fn lost<U>() -> Box<U> => Box<U>(value: 1)\n",
        "const fn read<U>(box: Box<U>) -> U => box.value\n",
        "enum Side { buy, sell }\n",
        "struct Bag<T> { values: list<T> }\n",
        "struct Both<T> {\n    first: T\n    rest: list<T>\n}\n",
        "struct Maybe<T> { value: T? }\n",
        // A value parameter is found in a size, as a type is.
        // A sequence that gives no type while `T` is not found is
        // judged once it is: its entries are a `T`'s.
        "struct Batch<T> {\n    values: list<T>\n    sample: T\n}\n",
        "const fn batches(a: i64) {\n",
        "    let mixed = Batch(values: [1, \"x\"], sample: 1)\n",
        "    let nested = Batch(values: [[1, \"x\"]], sample: [1])\n",
        "    let fine = Batch(values: [], sample: a)\n",
        "}\n",
        "struct Sized<const N: i64> { items: list<i64, N> }\n",
        "const fn sized(xs: list<i64, 2>) {\n",
        "    let two = Sized(items: xs)\n",
        "    let written = Sized<2>(items: xs)\n",
        "    let wrong = Sized<3>(items: xs)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:40 type/type.mismatch EXPR-5",
            "m.hgl:10:31 type/type.mismatch EXPR-5",
            "m.hgl:14:28 type/argument.missing EXPR-2",
            "m.hgl:15:31 type/type.mismatch TYPE-14",
            "m.hgl:19:24 type/type.mismatch EXPR-5",
            "m.hgl:24:47 type/type.mismatch EXPR-5",
            "m.hgl:38:35 type/type.mismatch EXPR-5",
            "m.hgl:39:37 type/type.mismatch EXPR-5",
            "m.hgl:46:33 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `str`, and the field `second` is `i64`",
            "this is `f64`, and the field `second` is `i64`",
            "`Box` is given no `value`, a field with no default",
            "`null` is no value of `i64`: write `i64?`",
            "this is `i64`, and the type written for it is `str`",
            "this is `i64`, and the field `value` is `U`",
            "this is `str`, and an element is `i64`",
            "this is `str`, and an element is `i64`",
            "this is `list<i64, 2>`, and the field `items` is `list<i64, 3>`",
        ]
    );
    assert_eq!(
        locals(&checked, "batches"),
        [
            "a: i64",
            "mixed: Batch<i64>",
            "nested: Batch<list<i64>>",
            "fine: Batch<i64>",
        ]
    );
    assert_eq!(
        locals(&checked, "pairs"),
        [
            "a: i64",
            "same: Pair<i64>",
            "mixed: Pair<i64>",
            "narrow: Pair<i64>",
            "second: i64",
            "empty: Box<i64?>",
            "typed: Box<i64?>",
            "needed: Box<i64>",
            "absent: Pair<i64>",
            "sides: Pair<Side>",
            "nullable: Pair<i64?>",
            "listed: Bag<i64>",
            "element: str",
            "both: Both<f64>",
            "maybe: Maybe<i64>",
        ]
    );
    assert_eq!(
        locals(&checked, "sized"),
        [
            "xs: list<i64, 2>",
            "two: Sized<2>",
            "written: Sized<2>",
            "wrong: Sized<3>",
        ]
    );
}

/// UNIT-10: a struct named through an alias is the struct, with its
/// generic arguments written or not.
#[test]
fn a_struct_named_through_an_alias_is_constructed() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export struct Box<T> { value: T }\n",
                "export struct Plain { value: i64 }\n",
            ),
        ),
        (
            "app.hgl",
            concat!(
                "module app\n",
                "use lib as l\n",
                "const fn made() {\n",
                "    let typed = l::Box<i64>(value: \"x\")\n",
                "    let plain = l::Plain(value: \"x\")\n",
                "    let short = l::Box<i64>()\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "app.hgl:4:36 type/type.mismatch EXPR-5",
            "app.hgl:5:33 type/type.mismatch EXPR-5",
            "app.hgl:6:20 type/argument.missing EXPR-2",
        ]
    );
}

/// EXPR-7: "Brackets read an element of a list or a tuple by an `i64`
/// index, and the value a dictionary has for a key." ERR-6:
/// "Ordinary/atomic dictionary brackets ... are strict point-in-time
/// reads."
#[test]
fn an_element_is_read_by_its_index_or_its_key() {
    let checked = module(concat!(
        "const fn elements(items: list<f64>, by_name: dict<str, i64>, a: i64, pair: tuple<i64, str>) -> f64 {\n",
        "    let first = items[0]\n",
        "    let at = items[a]\n",
        "    let bad = items[\"x\"]\n",
        "    let count = by_name[\"x\"]\n",
        "    let wrong = by_name[a]\n",
        // EXPR-7: "A tuple's index is a constant within its length: it
        // selects the element's type."
        "    let head = pair[0]\n",
        "    let tail = pair[1]\n",
        "    let beyond = pair[2]\n",
        "    let moving = pair[a]\n",
        // A constant need not be a literal: `1 - 1` is 0, `-1 + 2` is 1,
        // and `2 // 2` is 1 (NUM-1).
        "    let folded = pair[1 - 1]\n",
        "    let signed = pair[(-1 + 2) * 1]\n",
        "    let outside = pair[1 + 1]\n",
        "    let divided = pair[2 // 2]\n",
        "    let mixed = pair[a + 1]\n",
        // EXPR-7: the index is an `i64`, which is so requested of the
        // symbol: a `/` gives none, and neither does a `==`.
        "    let real = pair[0 / 1]\n",
        "    let truth = pair[0 == 0]\n",
        "    return first\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:21 type/type.mismatch EXPR-5",
            "m.hgl:7:25 type/type.mismatch EXPR-5",
            "m.hgl:10:23 type/tuple.index EXPR-7",
            "m.hgl:11:23 type/tuple.index EXPR-7",
            "m.hgl:14:24 type/tuple.index EXPR-7",
            "m.hgl:16:22 type/tuple.index EXPR-7",
            "m.hgl:17:23 operator/operator.no_candidate OPS-1",
            "m.hgl:18:24 operator/operator.no_candidate OPS-2",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `str`, and the index of a list is `i64`",
            "this is `i64`, and the key of the dictionary is `str`",
            "a tuple's index is a constant, here one of -2 to 1: it selects the element's type",
            "a tuple's index is a constant, here one of -2 to 1: it selects the element's type",
            "a tuple's index is a constant, here one of -2 to 1: it selects the element's type",
            "a tuple's index is a constant, here one of -2 to 1: it selects the element's type",
            "`/` takes no `i64` and `i64` to give `i64`",
            "`==` takes no `i64` and `i64` to give `i64`",
        ]
    );
    assert_eq!(
        locals(&checked, "elements"),
        [
            "items: list<f64>",
            "by_name: dict<str, i64>",
            "a: i64",
            "pair: tuple<i64, str>",
            "first: f64",
            "at: f64",
            "bad: f64",
            "count: i64",
            "wrong: i64",
            "head: i64",
            "tail: str",
            "beyond: _",
            "moving: _",
            "folded: i64",
            "signed: str",
            "outside: _",
            "divided: str",
            "mixed: _",
            "real: _",
            "truth: _",
        ]
    );
}

// ---- Enums ----

/// TYPE-7: "A call of the enum's name constructs a member. It takes one
/// argument, by position, that is an `i64` or a `str`, and any other
/// type rejects: `Side(1)` is the member whose number is 1, and
/// `Side(\"buy\")` the member of that exact name. Construction is
/// checked: a constant that is no member's number or name rejects, and
/// a value that is none fails where it is evaluated."
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_enum_is_constructed_from_a_number_or_a_name() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "enum Level { low = 10, high = 20 }\n",
        "const fn made(code: i64, name: str) -> Side {\n",
        "    let one = Side(1)\n",
        "    let named = Side(\"buy\")\n",
        "    let level = Level(20)\n",
        // A value of the run is checked where it is evaluated.
        "    let late = Side(code)\n",
        "    let spoken = Side(name)\n",
        // A constant that is no member's: the number, and the name,
        // which is matched exactly.
        "    let two = Side(2)\n",
        "    let upper = Side(\"BUY\")\n",
        "    let between = Level(15)\n",
        // Neither an `i64` nor a `str`; no value; two.
        "    let real = Side(1.5)\n",
        "    let none = Side()\n",
        "    let pair = Side(1, 2)\n",
        "    return one\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:20 name/member.unknown TYPE-7",
            "m.hgl:11:22 name/member.unknown TYPE-7",
            "m.hgl:12:25 name/member.unknown TYPE-7",
            "m.hgl:13:21 type/type.mismatch TYPE-7",
            "m.hgl:14:16 type/argument.missing TYPE-7",
            "m.hgl:15:24 type/argument.unexpected TYPE-7",
        ]
    );
    assert_eq!(
        locals(&checked, "made")[2..7],
        [
            "one: Side",
            "named: Side",
            "level: Level",
            "late: Side",
            "spoken: Side",
        ]
    );

    // A constant that names a member is that member, wherever one is
    // looked for: a `switch` label (CTRL-6), a `switch` that covers the
    // enum (CTRL-5), and a `const` argument (FN-1).
    let members = module(concat!(
        "enum Side { buy, sell }\n",
        "native const fn priced(const side: Side) -> i64\n",
        "const fn covered(side: Side) -> i64 {\n",
        "    switch side {\n",
        "        case Side(0): return 1\n",
        "        case Side(\"sell\"): return 2\n",
        "    }\n",
        "}\n",
        "const fn doubled(side: Side) -> i64 {\n",
        "    switch side {\n",
        "        case Side(0): return 1\n",
        "        case .buy: return 2\n",
        "        default: return 3\n",
        "    }\n",
        "}\n",
        "const fn fixed<const N: i64>(code: i64) -> i64 {\n",
        "    let one = priced(Side(1))\n",
        "    let two = priced(Side(N))\n",
        "    return priced(Side(code))\n",
        "}\n",
    ));
    assert_eq!(
        members.summary(),
        [
            "m.hgl:13:14 type/switch.duplicate_label CTRL-6",
            "m.hgl:20:19 type/argument.constant FN-1",
        ]
    );

    // GEN-8: "The value a call gives a generic value parameter is a
    // compile-time constant: a literal, an enum member however it is
    // written (TYPE-7)". A member constructed from a constant is one,
    // and selects the candidate its member does; one constructed from
    // a value of the run is none.
    let generic = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn priced<const side: Side>() -> i64 => 1\n",
        "operator quoted<L, O>(lhs: L) -> O\n",
        "impl const fn quoted<const side: Side = Side(0)>(lhs: f64) -> str\n",
        "    requires side == .buy => \"bid\"\n",
        "impl const fn quoted<const side: Side>(lhs: f64) -> f64\n",
        "    requires side == .sell => lhs\n",
        "const fn given<const N: i64>(code: i64, price: f64) -> i64 {\n",
        "    let member = priced(side: Side.sell)\n",
        "    let numbered = priced(side: Side(1))\n",
        "    let named = priced(side: Side(\"buy\"))\n",
        "    let fixed = priced(side: Side(N))\n",
        "    let bid = quoted(price, side: Side(0))\n",
        "    let offer = quoted(price, side: Side(\"sell\"))\n",
        // A default that is a construction: the member it names.
        "    let plain = quoted(price)\n",
        "    return priced(side: Side(code))\n",
        "}\n",
    ));
    assert_eq!(
        generic.summary(),
        ["m.hgl:17:25 type/generic.argument_constant GEN-8"]
    );
    assert_eq!(
        locals(&generic, "given")[6..],
        ["bid: str", "offer: f64", "plain: str"],
        "a constructed member selects the candidate its member does"
    );

    // A default is read in the file it is written in, which may be of
    // another module. Only a call of the option's own enum constructs
    // a member: `choose(0)` is a call of a function, and says nothing
    // of which member it gives.
    let elsewhere = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export enum Side { buy, sell }\n",
                "const fn choose(code: i64) -> Side => Side.sell\n",
                "export operator quoted<L, O>(lhs: L) -> O\n",
                "impl const fn quoted<const side: Side = Side(0)>(lhs: f64) -> str\n",
                "    requires side == .buy => \"bid\"\n",
                "export operator counted<L, O>(lhs: L) -> O\n",
                "impl const fn counted<const side: Side = choose(0)>(lhs: i64) -> str\n",
                "    requires side == .buy => \"bid\"\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib::{counted, quoted}\n",
                "const fn uses(price: f64, count: i64) {\n",
                "    let constructed = quoted(price)\n",
                "    let called = counted(count)\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(elsewhere.summary(), NONE);
    assert_eq!(
        locals(&elsewhere, "uses")[2..],
        ["constructed: str", "called: _"],
        "`choose(0)` is not read as the member numbered 0"
    );
}

// ---- Braced entries and dictionaries ----

/// TYPE-5 and EXPR-9 distinguish a known field from a dictionary's key
/// expression. An ordinary sequence of pairs keeps every first element.
#[test]
fn braced_entries_take_their_names_from_a_known_schema() {
    let checked = module(
        r#"
const fn size(value: Quote) -> i64 => value.bid
const fn makes(bid: str) -> i64 {
    let field: Quote = {bid: 6}
    let table = {bid: 4}
    let entries = [bid: 2, bid: 7]
    size({bid: 1}) + field.bid + table[bid] + entries[1][1]
}
struct Quote { bid: i64 }
"#,
    );
    assert_eq!(checked.summary(), NONE);
    let bad = module(
        r#"
struct Quote { bid: i64 }
operator choose<T>(row:T)->i64
impl const fn choose(row: Quote)->i64=>row.bid
const fn bad() {
    let duplicate = {"a": 1, "a": 2}
    let members = {1, 1}
    let repeated: Quote = {bid: 1, bid: 2}
    let missing: Quote = {other: 1}
    let unknown = choose({bid: 1})
}
"#,
    );
    let codes: Vec<_> = bad
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "type/dict.duplicate_key",
            "type/set.duplicate_member",
            "name/argument.duplicate",
            "type/argument.missing",
            "name/argument.unknown",
            "name/name.unknown",
        ]
    );
}

/// TYPE-5: the public operator parameter gives the brace a concrete schema.
#[test]
fn operator_braces_use_only_an_independently_known_schema() {
    let checked = module(
        r#"
struct Point { x: i64 }
operator read_x(p: Point) -> i64
impl const fn read_x(p: Point) -> i64 => p.x
const fn public_schema(x: str) -> i64 => read_x({x: 10})
"#,
    );
    assert_eq!(checked.summary(), NONE);
}

/// TYPE-5, TYPE-10 and ERR-2: a tag passes on the public struct schema
/// and a candidate still checks its own list extent.
#[test]
fn tagged_braces_keep_the_public_schema_and_the_candidate_extent() {
    let checked = module(
        r#"
struct Point { x:i64 }
operator quotes<T,const N:i64>(v:result<list<T,N>,error>)->i64
impl const fn quotes(v:result<list<Point,2>,error>)->i64=>2
operator fails<T,const N:i64>(v:result<bool,list<T,N>>)->i64
impl const fn fails(v:result<bool,list<Point,2>>)->i64=>3
const fn right()->i64=>quotes<Point,2>(ok([{x:4},{x:7}]))
const fn wrong_extent()->i64=>fails<Point,2>(err([{x:4},{x:7},{x:9}]))
const fn wrong_field()->i64=>quotes<Point,2>(ok([{x:"wrong"},{x:7}]))
"#,
    );
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate", "type/type.mismatch"],
        "{}",
        checked.report
    );
}

/// EXPR-9 and TYPE-5: a public `any` element lets a candidate read the
/// nested collection, but only an independently known struct schema can
/// change the interpretation of a braced field name.
#[test]
fn a_partial_brace_schema_keeps_its_known_and_unknown_positions() {
    let checked = module(
        r#"
struct Point { x:i64 }
struct Other { x:i64 }
operator choose<T>(v:T)->i64
impl const fn choose(v:dict<Point,list<i64,2>>)->i64=>1
operator value<T>(v:T)->i64
impl const fn value(v:dict<str,Point>)->i64=>2
const fn good(x:str) {
    let known = choose<dict<Point,any>>({{x:4}:[1,2]})
    let explicit = value<dict<str,any>>({"p":Point(x:3)})
    let schema = value<dict<str,Point>>({"p":{x:3}})
}
const fn wrong_type(x:str)->i64=>choose<dict<Other,any>>({{x:4}:[1,2]})
const fn unknown(x:str)->i64=>value<dict<str,any>>({"p":{x:3}})
const fn absent(x:str)->i64=>value({"p":{x:3}})
"#,
    );
    let codes: Vec<_> = checked
        .findings
        .iter()
        .map(|report| report.code.as_str())
        .collect();
    assert_eq!(
        codes, ["operator/operator.no_candidate"; 3],
        "{}",
        checked.report
    );
}

/// GEN-2 checks a later argument against a type the first argument could
/// already determine. TYPE-5 uses a concrete schema when one is known.
#[test]
fn an_inferred_schema_respects_argument_order_and_dictionary_key_scope() {
    let checked = module(
        r#"
struct Point { x: i64 }
const fn first<T>(a: T, b: T) -> T => a
const fn good(x: str) {
    let from_first = first(Point(x: 1), {x: 2})
    let explicit: Point = first({x: 3}, Point(x: 4))
    let entries = first({x: 5}, {x: 6})
}
const fn later() -> i64 {
    let point = first({x: 1}, Point(x: 2))
    point.x
}
const fn wrong(x: str) { let d = first({x: 1}, Point(x: 2)) }
"#,
    );
    assert_eq!(
        locals(&checked, "good")[1..],
        [
            "from_first: Point",
            "explicit: Point",
            "entries: dict<str, i64>"
        ]
    );
    let findings: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(findings, ["type/type.mismatch"]);
}

/// EXPR-9 and UNIT-13 compare known constants, including different
/// spellings, while runtime keys still permit the last value to win.
#[test]
fn collections_reject_only_repeated_constants() {
    let checked = module(
        r#"
const NAME: str = "bid"
const FOUR: i64 = 4
const fn collect(k: str, n: i64) {
    let bad: dict<str, i64> = {"bid": 1, NAME: 9}
    let ints: set<i64> = {4, FOUR}
    let flags: set<bool> = {true, false, true}
    let aliases: dict<duration, i64> = {1s: 1, 1000ms: 9}
    let good: dict<str, i64> = {k: 1, "bid": 9}
    let mixed: set<i64> = {n, FOUR}
    let occurrences = [4, FOUR]
}
"#,
    );
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "type/dict.duplicate_key",
            "type/set.duplicate_member",
            "type/set.duplicate_member",
            "type/dict.duplicate_key"
        ],
    );
}

/// EXPR-9: a mixed sequence is a syntax error, kept as a dictionary by
/// recovery. Only entries with a key are checked for a repeated key: a
/// grouped non-pair is not read as one (#1618), where a repeated key
/// still rejects.
#[test]
fn recovered_non_pair_is_no_dictionary_key() {
    let checked = check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn f(x: str) -> str => x\n",
            "const fn grouped() -> dict<str, i64> => {\"a\": 1, (\"a\")}\n",
            "const fn called() -> dict<str, i64> => {\"a\": 1, f(\"a\")}\n",
            "const fn repeated() -> dict<str, i64> => {\"a\": 1, \"a\": 2, (\"a\")}\n",
        ),
    )]);
    // The parser keeps its error for each mixed sequence.
    assert_eq!(checked.front_end_errors, 3, "{}", checked.report);
    // Only the repeated key of a pair is reported.
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:51 type/dict.duplicate_key EXPR-9"],
        "{}",
        checked.report
    );
}

/// EXPR-9: "`[a: b]` has one pair entry, not a standalone pair value.
/// Empty brackets have no entries. The use site and expected type
/// constrain element types, keys, ordering, uniqueness, and placeholder
/// admission; syntax alone does not select a dictionary, timed trace,
/// or sparse delta."
#[test]
fn pairs_are_a_dictionary_where_one_is_expected() {
    let checked = module(concat!(
        "const fn made() -> dict<str, f64> {\n",
        // An integer literal is an `f64` where one is expected; no
        // entries make an empty dictionary; a value may be a sequence.
        "    let book: dict<str, f64> = {\"a\": 1.0, \"b\": 2}\n",
        "    let empty: dict<str, i64> = {:}\n",
        "    let nested: dict<str, list<i64>> = {\"a\": [1, 2], \"b\": []}\n",
        // With no dictionary expected, these are tuples in a list.
        "    let loose = [\"a\": 1.0]\n",
        // A key, and a value, of another type; a place that takes no
        // dictionary.
        "    let keyed: dict<str, f64> = {1: 1.0}\n",
        "    let valued: dict<str, f64> = {\"a\": \"text\"}\n",
        "    let listed: list<f64> = [\"a\": 1.0]\n",
        "    return {\"x\": 1.5}\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:34 type/type.mismatch EXPR-5",
            "m.hgl:8:40 type/type.mismatch EXPR-5",
            "m.hgl:9:30 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "made")[..4],
        [
            "book: dict<str, f64>",
            "empty: dict<str, i64>",
            "nested: dict<str, list<i64>>",
            "loose: list<tuple<str, f64>>",
        ]
    );
    // `["x": 1.5]`: the pairs of the function's result.
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = body(&checked, "made").statements.last()
    else {
        panic!("`made` ends in a `return`");
    };
    assert_eq!(returned.ty.to_string(), "dict<str, f64>");
    let ExprKind::Pairs(entries) = &returned.kind else {
        panic!("the result is a sequence of pairs");
    };
    assert_eq!(entries.len(), 1);

    // GEN-5: a candidate that fits with no integer literal widened is
    // taken before one that needs it, a literal in a pair among them.
    let selected = module(concat!(
        "operator each<D>(book: D) -> str\n",
        "impl const fn each(book: dict<str, i64>) -> str => \"whole\"\n",
        "impl const fn each(book: dict<str, f64>) -> str => \"real\"\n",
        "impl const fn each(book: dict<str, list<f64>>) -> str => \"lists\"\n",
        "const fn chosen() -> str => each({\"a\": 1})\n",
        "const fn widened() -> str => each({\"a\": 1.5})\n",
        "const fn nested() -> str => each({\"a\": [1, 2]})\n",
    ));
    assert_eq!(selected.summary(), NONE);
    let candidate = |name: &str| {
        let Some(Stmt::Return {
            value: Some(call), ..
        }) = body(&selected, name).statements.last()
        else {
            panic!("`{name}` returns a call");
        };
        let ExprKind::Call {
            callee: Callee::Candidate { declaration, .. },
            ..
        } = &call.kind
        else {
            panic!("`{name}` calls a candidate of `each`");
        };
        *declaration
    };
    // The candidates are declared in order: 1, 2, 3 after the operator.
    assert_eq!(candidate("chosen"), 1, "the `dict<str, i64>` candidate");
    assert_eq!(candidate("widened"), 2, "the `dict<str, f64>` candidate");
    assert_eq!(candidate("nested"), 3, "the only one that takes lists");
}
