//! The ordinary empty tuple expression `()` and type `tuple<>` (EXPR-8,
//! GEN-10): their types, calls, packs, requirements, overloads and
//! diagnostics.

use crate::common;

use common::{check, check_broken};

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "{}",
        checked.report
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn empty_tuple_expression_and_type() {
    // EXPR-8: `()` is the empty tuple of type `tuple<>`, inferred and
    // annotated alike, and a value function returning it produces one
    // tuple value.
    accepts(
        "module m\nconst fn none() -> tuple<> => ()\n\
         const w: tuple<> = ()\n\
         test t {\n\
         let u = ()\n\
         let v: tuple<> = ()\n\
         assert u == v\n\
         assert v == w\n\
         assert u == none()\n\
         assert none() == none()\n\
         assert identity(()) == ()\n\
         }\n\
         const fn identity<T>(value: T) -> T => value",
    );
    // The written type checks the value, and a value of the empty tuple
    // is no other type.
    rejects(
        "module m\ntest t { let u: tuple<> = 1 }",
        "type/type.mismatch",
    );
    rejects("module m\ntest t { let u: i64 = () }", "type/type.mismatch");
    // The angle brackets are required: `()` is no type.
    let checked = check_broken(&[("m.hgl", "module m\ntest t { let u: () = () }")]);
    assert_eq!(checked.front_end_errors, 1, "{}", checked.report);
    assert!(
        checked.report.contains("expected a type, found `(`"),
        "{}",
        checked.report
    );
}

#[test]
fn a_call_of_empty_parentheses_supplies_one_argument() {
    // EXPR-8: `f(())` supplies one empty tuple; `f()` supplies zero
    // arguments. Each finds its candidate.
    accepts(
        "module m\nconst fn none() -> str => \"none\"\n\
         operator take<T>(arg: T) -> str\n\
         impl const fn take(arg: tuple<>) -> str => \"one\"\n\
         const fn count<...Ts>(values: ...Ts) -> i64 => 0\n\
         test t {\n\
         assert none() == \"none\"\n\
         assert take(()) == \"one\"\n\
         assert count() == 0\n\
         assert count(()) == 0\n\
         assert count((), ()) == 0\n\
         }",
    );
    // A function type of one empty-tuple parameter is not a function
    // type of no parameter (FN-17): each call form fits its own.
    rejects(
        "module m\nconst fn apply(f: const fn(tuple<>) -> tuple<>, x: tuple<>) -> tuple<> => f(x)\n\
         const fn none() -> tuple<> => ()\n\
         test t { assert apply(none, ()) == () }",
        "type/type.mismatch",
    );
}

#[test]
fn an_empty_tuple_binds_an_empty_type_pack() {
    // GEN-10: passing `()` to a `tuple<...Ts>` parameter binds `Ts` to the
    // empty pack, `tuple<...Ts>` becoming `tuple<>`; a requirement may say
    // so, and the pack is forwarded whole.
    accepts(
        "module m\nconst fn echo<...Ts>(value: tuple<...Ts>) -> tuple<...Ts> => value\n\
         const fn forward<...Us>(value: tuple<...Us>) -> tuple<...Us> => echo(value)\n\
         const fn is_unit<...Ts>(value: tuple<...Ts>) -> bool requires tuple<...Ts> == tuple<> => true\n\
         const fn is_pair<...Ts>(value: tuple<...Ts>) -> bool requires tuple<...Ts> == tuple<i64, str> => true\n\
         test t {\n\
         let back: tuple<> = echo(())\n\
         assert back == ()\n\
         assert forward(()) == ()\n\
         assert forward((1, \"a\")) == (1, \"a\")\n\
         assert is_unit(())\n\
         assert is_pair((1, \"a\"))\n\
         }",
    );
    rejects(
        "module m\nconst fn is_pair<...Ts>(value: tuple<...Ts>) -> bool requires tuple<...Ts> == tuple<i64, str> => true\n\
         test t { assert is_pair(()) }",
        "constraint/requires.unmet",
    );
}

#[test]
fn universal_and_existential_requirements_over_an_empty_pack() {
    // GEN-3, GEN-10: an `each` over an empty pack holds, an `any` does
    // not, and the negation of an `any` does.
    accepts(
        "module m\nstruct P { x: i64 }\n\
         const fn each_struct<...Ts>(value: tuple<...Ts>) -> bool requires each T in types(Ts) { T in struct } => true\n\
         const fn no_struct<...Ts>(value: tuple<...Ts>) -> bool requires !(any T in types(Ts) { T in struct }) => true\n\
         test t {\n\
         assert each_struct(())\n\
         assert each_struct((P(x: 1),))\n\
         assert no_struct(())\n\
         }",
    );
    rejects(
        "module m\nconst fn any_struct<...Ts>(value: tuple<...Ts>) -> bool requires any T in types(Ts) { T in struct } => true\n\
         test t { assert any_struct(()) }",
        "constraint/requires.unmet",
    );
}

#[test]
fn a_fixed_empty_tuple_overload_outranks_a_pack() {
    // GEN-5: the fixed-length `tuple<>` candidate outranks a pack that
    // admits it, as a fixed tuple outranks a pack (EXPR-8).
    accepts(
        "module m\noperator shown<T>(value: T) -> str\n\
         impl const fn shown(value: tuple<>) -> str => \"empty\"\n\
         impl const fn shown<...Ts>(value: tuple<...Ts>) -> str => \"pack\"\n\
         test t {\n\
         assert shown(()) == \"empty\"\n\
         assert shown((1, 2)) == \"pack\"\n\
         }",
    );
}

#[test]
fn indexing_an_empty_tuple_reports_it() {
    // EXPR-7, EXPR-8: no index selects an element of the empty tuple;
    // the diagnostic says so rather than naming a one-position range.
    let checked = check(&[("m.hgl", "module m\ntest t { let i = ()[0] }")]);
    let finding = checked
        .findings
        .iter()
        .find(|finding| finding.code == "type/tuple.index")
        .expect("the index reports");
    assert_eq!(
        finding.message,
        "the empty tuple has no elements; no index selects one"
    );
    // A written bound proves the member exists; without one the index
    // must select an element for every admitted pack length.
    accepts(
        "module m\nconst fn first<...Ts{1:*}>(value: tuple<...Ts>) -> bool { let x = value[0]\n return true }\n\
         test t { assert first((1, \"a\")) }",
    );
    rejects(
        "module m\nconst fn first<...Ts>(value: tuple<...Ts>) -> bool { let x = value[0]\n return true }",
        "type/tuple.index",
    );
}

#[test]
fn grouping_and_singletons_are_unchanged() {
    // EXPR-1: `(a)` still groups, `(a,)` is still a singleton tuple, and
    // `(())` groups the empty tuple.
    accepts(
        "module m\ntest t {\n\
         let a = (1)\n\
         let b = (1,)\n\
         let c = (())\n\
         let d = ((1, 2))\n\
         assert a == 1\n\
         assert b == (1,)\n\
         assert c == ()\n\
         assert d == (1, 2)\n\
         }",
    );
}

#[test]
fn empty_tuples_in_collections_fields_and_nullables() {
    // EXPR-8: the empty tuple is an ordinary value in collections and
    // fields, and of its own nullable form.
    accepts(
        "module m\nstruct Holder {\n\
         payload: tuple<>\n\
         }\n\
         test t {\n\
         let xs: list<tuple<>> = [(), ()]\n\
         let nested: tuple<tuple<>> = ((),)\n\
         let by_key: dict<tuple<>, str> = [(): \"u\"]\n\
         let holder = Holder(payload: ())\n\
         let present: tuple<>? = ()\n\
         let absent: tuple<>? = null\n\
         assert xs[0] == ()\n\
         assert nested[0] == ()\n\
         assert by_key[()] == \"u\"\n\
         assert holder.payload == ()\n\
         assert present == ()\n\
         assert absent == null\n\
         }",
    );
}

#[test]
fn the_empty_tuple_type_spells_itself() {
    // TYPE-18: a Type value converts to its canonical spelling, the
    // angle brackets included for the empty tuple.
    accepts(
        "module m\ntest t {\n\
         let typed = type(())\n\
         assert convert<str>(typed) == \"tuple<>\"\n\
         assert convert<str>(type((1, \"a\"))) == \"tuple<i64, str>\"\n\
         }",
    );
}
