//! Calls of generic functions and candidates: what decides each generic
//! argument, and which candidate is selected.

use super::{NONE, call_of, messages};
use crate::common::{body, locals, module};
use hgl_analyser::hir::{Callee, Expr, ExprKind, Stmt};

// ---- Calls of generic functions ----

/// GEN-2: "Resolve every needed generic from actual inputs, requested
/// output, or solvable equality." GEN-1: "Repeated parameters require
/// equivalent types". What a generic parameter stands for is found at
/// each call, and the call has the result's type with that in place.
#[test]
fn a_generic_function_is_resolved_at_each_call() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn first<T>(items: list<T>) -> T? => null\n",
        "const fn pair<A, B>(a: A, b: B) -> tuple<A, B> => (a, b)\n",
        "const fn uses(text: str) {\n",
        // From the arguments.
        "    let whole = same(1, 2)\n",
        "    let texts = same(text, \"b\")\n",
        "    let head = first([1.5, 2.5])\n",
        "    let both = pair(text, 1)\n",
        // From the type the place expects of the result, which the
        // arguments agree with: the `2` is then widened (EXPR-5).
        "    let names: list<str> = repeat(3)\n",
        "    let real: f64 = same(1.5, 2)\n",
        "    let maybe: i64? = same(1, 2)\n",
        // An argument that is itself a generic call, and a field.
        "    let nested = same(same(1, 2), 3)\n",
        "    let boxed = Box(value: first([text]))\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses"),
        [
            "text: str",
            "whole: i64",
            "texts: str",
            "head: f64?",
            "both: tuple<str, i64>",
            "names: list<str>",
            "real: f64",
            "maybe: i64?",
            "nested: i64",
            "boxed: Box<str?>",
        ]
    );
}

/// GEN-1: "Repeated parameters require equivalent types". GEN-12: "A
/// prior binding constrains every later occurrence in declared
/// parameter order." The first parameter whose argument says what a
/// generic is decides it, whatever order the arguments are written in,
/// and the others are checked against that (EXPR-5).
#[test]
fn a_repeated_generic_parameter_is_one_type() {
    let checked = module(concat!(
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn uses(count: i64) {\n",
        "    let a = same(\"a\", 1)\n",
        // Only a literal is widened (EXPR-5): `count` is an `i64`.
        "    let b: f64 = same(1.5, count)\n",
        // `left` is declared first: it decides, and `right` is held to
        // it.
        "    let c = same(right: 1, left: \"a\")\n",
        // The `1` is widened to the `f64` that `left` says `T` is.
        "    let d = same(right: 1, left: 2.0)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:23 type/type.mismatch EXPR-5",
            "m.hgl:5:28 type/type.mismatch EXPR-5",
            "m.hgl:6:25 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `i64`, and the parameter `right` is `str`",
            "this is `i64`, and the parameter `right` is `f64`",
            "this is `i64`, and the parameter `right` is `str`",
        ]
    );
    assert_eq!(locals(&checked, "uses")[4], "d: f64");
}

/// GEN-2: a generic is resolved "from actual inputs". An argument whose
/// type is not known all the way down, the `list<_>` of `[]`, decides
/// nothing: a later argument that is known does, and every argument is
/// then held to it (GEN-1).
#[test]
fn a_partly_known_argument_does_not_decide_a_generic_parameter() {
    let checked = module(concat!(
        "const fn same<T>(a: T, b: T, c: T) -> T => a\n",
        "const fn uses() {\n",
        "    let fine = same(([], 0), ([1], 0), ([2], 0))\n",
        "    let bad = same(([], 0), ([1], 0), ([\"x\"], 0))\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:5:41 type/type.mismatch EXPR-5"]);
    assert_eq!(locals(&checked, "uses")[0], "fine: tuple<list<i64>, i64>");
}

/// EXPR-5, EXPR-9, TYPE-10: a sequence or a tuple written out is read as
/// the type of its place, which says what its entries are and, for a
/// sized list, how many. An argument that says what a generic parameter
/// is is first read with no place; it is read again as its parameter's
/// type once that is known, and not held to what it was without one.
#[test]
fn an_argument_typed_by_its_place_is_read_as_the_resolved_parameter() {
    let checked = module(concat!(
        "struct Pair<T> { both: list<T, 2> }\n",
        "const fn keep<T>(xs: list<T, 2>) -> list<T, 2> => xs\n",
        "const fn uses() {\n",
        "    let a = keep([1, 2])\n",
        "    let b = keep([1.5, 2])\n",
        "    let c = Pair(both: [1, 2])\n",
        "    let d = keep([1, 2, 3])\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:8:18 type/type.mismatch TYPE-10"]);
    assert_eq!(
        locals(&checked, "uses")[..3],
        ["a: list<i64, 2>", "b: list<f64, 2>", "c: Pair<i64>"]
    );
}

/// GEN-2: "A call resolves a generic of its callee from what it writes
/// after the name (GEN-8), then from the type its place expects of the
/// result, then from its arguments in declared parameter order ... The
/// first of these that says what a parameter is decides it, and what
/// follows is checked against that: an integer literal is widened to an
/// `f64` so decided (EXPR-5), and another argument of another type
/// rejects."
#[test]
fn the_expected_type_decides_a_generic_before_the_arguments() {
    let checked = module(concat!(
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn uses(count: i64) {\n",
        // The place says `f64`: each literal is widened.
        "    let real: f64 = same(1, 2)\n",
        // `count` is no literal, and is held to the `f64`.
        "    let other: f64 = same(count, 2)\n",
        // What the call writes decides before the place does.
        "    let written: f64 = same<f64>(1, 2)\n",
        "    let wrong: str = same<f64>(1, 2)\n",
        // With nothing expected, the arguments decide.
        "    let whole = same(1, 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:27 type/type.mismatch EXPR-5",
            "m.hgl:7:22 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `i64`, and the parameter `left` is `f64`",
            "this is `f64`, and the type written for it is `str`",
        ]
    );
    let types: Vec<String> = body(&checked, "uses")
        .statements
        .iter()
        .map(|statement| match statement {
            Stmt::Declare {
                value: Some(value), ..
            } => value.ty.to_string(),
            other => panic!("a declaration with a value: {other:?}"),
        })
        .collect();
    assert_eq!(types[0], "f64");
    assert_eq!(types[2], "f64");
    assert_eq!(types[4], "i64");
}

/// GEN-8: "A call may supply its generic arguments as a generic
/// constructor does, `count<i64>(3)`. It may supply the first of them
/// and leave the rest to be resolved under GEN-2". GEN-14: `<` after a
/// name resolved to a generic function opens generic arguments.
#[test]
fn a_call_may_write_its_generic_arguments() {
    let checked = module(concat!(
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn first<T>(items: list<T>) -> T? => null\n",
        "const fn pair<A, B>(a: A, b: B) -> tuple<A, B> => (a, b)\n",
        "const fn limit<const N: i64>() -> i64 => N\n",
        "const fn uses() {\n",
        "    let texts = repeat<str>(3)\n",
        // What is written decides: the literals are widened.
        "    let real = same<f64>(1, 2)\n",
        // The first of them; the second is found from the argument.
        "    let both = pair<str>(\"a\", 1)\n",
        "    let top = limit<3>()\n",
        "}\n",
        // A lone name among the arguments: the parser could not tell
        // these from comparisons (GEN-14).
        "const fn outer<U>(items: list<U>) -> U? => first<U>(items)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses"),
        [
            "texts: list<str>",
            "real: f64",
            "both: tuple<str, i64>",
            "top: i64",
        ]
    );
    // The typed body records what each parameter was resolved to.
    let Stmt::Declare {
        value: Some(value), ..
    } = &body(&checked, "uses").statements[2]
    else {
        panic!("a declaration with a value");
    };
    let ExprKind::Call {
        callee: Callee::Function { generics, .. },
        ..
    } = &value.kind
    else {
        panic!("a call of a function: {:?}", value.kind);
    };
    let resolved: Vec<String> = generics.iter().map(|generic| generic.to_string()).collect();
    assert_eq!(resolved, ["str", "i64"]);
}

/// GEN-8: "A call rejects when it leaves a generic parameter
/// unresolved." Nothing is said where the place is not known, or
/// something else was reported (ERR-9).
#[test]
fn a_call_that_leaves_a_generic_parameter_unresolved_is_rejected() {
    let checked = module(concat!(
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn pair<A, B>(a: A) -> tuple<A, B>? => null\n",
        "const fn uses() {\n",
        "    let a = repeat(3)\n",
        "    let b = pair<str>(\"a\")\n",
        "    repeat(3)\n",
        // Reported for itself, and not again as unresolved.
        "    let c = repeat(\"x\")\n",
        // Resolved by what is written, or by the place.
        "    let d = repeat<i64>(3)\n",
        "    let e: list<i64> = repeat(3)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:13 type/generic.unresolved GEN-8",
            "m.hgl:6:13 type/generic.unresolved GEN-8",
            "m.hgl:7:5 type/generic.unresolved GEN-8",
            "m.hgl:8:20 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked)[..2],
        [
            "this call of `repeat` leaves `T` unresolved: no argument and no expected type says \
             what it is",
            "this call of `pair` leaves `B` unresolved: no argument and no expected type says \
             what it is",
        ]
    );
}

/// EXPR-9, GEN-8: "With no expected type, the entries of a list have one
/// type ... So have a set's entries, a dictionary's keys and its values." A
/// call whose result alone is open takes its type from the other entries of
/// each, whichever is written first (#5295).
#[test]
fn a_sibling_supplies_the_open_result_of_a_call_in_each_collection() {
    let empty = "const fn empty<T>() -> list<T> => []\n\
                 const fn count<T>(x: list<T>) -> i64 => 1\n";
    let mut wrong = Vec::new();
    for (ty, entries) in [
        ("list<list<i64>>", "[empty(), [x]]"),
        ("list<list<i64>>", "[[x], empty()]"),
        ("list<list<i64>>", "[empty(), empty(), [x]]"),
        ("list<list<i64>>", "[{ let y = x\n empty() }, [x]]"),
        ("list<list<i64>?>", "[empty(), null, [x]]"),
        ("list<tuple<i64, list<i64>>>", "[(1, empty()), (2, [x])]"),
        ("list<list<list<i64>>>", "[[empty()], [[x]]]"),
        ("set<list<i64>>", "{empty(), [x]}"),
        ("set<list<i64>>", "{[x], empty()}"),
        ("dict<i64, list<i64>>", "{1: empty(), 2: [x]}"),
    ] {
        let checked = module(&format!(
            "{empty}const fn uses(x: i64) -> {ty} {{\n    let d = {entries}\n    return d\n}}\n"
        ));
        if checked.summary() != NONE {
            wrong.push(format!("{entries}: {}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let checked = module(&format!(
        "{empty}const fn uses(x: i64) -> i64 => count([empty(), [x]])\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // No entry has a type to give.
    for (entries, found) in [
        ("[empty()]", vec!["type/generic.unresolved"]),
        ("[empty(), empty()]", vec!["type/generic.unresolved"; 2]),
        ("{empty(), empty()}", vec!["type/generic.unresolved"; 2]),
    ] {
        let checked = module(&format!(
            "{empty}const fn uses(x: i64) {{\n    let d = {entries}\n}}\n"
        ));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, found, "{entries}: {}", checked.report);
    }
    // The type of the others is not one that the call can give.
    let checked = module(&format!(
        "{empty}const fn uses(x: i64) {{\n    let d = [empty(), x]\n}}\n"
    ));
    assert!(checked.rejected, "{}", checked.report);
}

/// CTRL-10, EXPR-9, TYPE-14: an `if` with one `null` arm has the type of the
/// other, `T?`, and supplies it where no other entry has one (#5723).
#[test]
fn a_conditional_with_a_null_arm_supplies_the_type_of_a_list() {
    let uses = |ty: &str, entries: &str| {
        module(&format!(
            "const fn empty<T>() -> list<T> => []\n\
             const fn uses(x: i64, flag: bool) -> {ty} {{\n    let d = {entries}\n    return d\n}}\n"
        ))
    };
    let mut wrong = Vec::new();
    for (ty, entries) in [
        (
            "list<list<i64>?>",
            "[empty(), if flag { [x] } else { null }]",
        ),
        (
            "list<list<i64>?>",
            "[if flag { null } else { [x] }, empty()]",
        ),
        ("list<list<i64>?>", "[[], if flag { [x] } else { null }]"),
        ("list<list<i64>?>", "[if flag { [x] } else { null }]"),
        ("list<list<i64>?>", "[null, if flag { [x] } else { null }]"),
        // An entry with a type of its own still gives the conditional its type.
        ("list<f64?>", "[if flag { 1 } else { null }, 2.5]"),
        (
            "list<list<i64>?>",
            "[if flag { empty() } else { null }, [x]]",
        ),
    ] {
        let checked = uses(ty, entries);
        if checked.summary() != NONE {
            wrong.push(format!("{entries}: {}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Neither arm has a type to give.
    for entries in [
        "[empty(), if flag { empty() } else { null }]",
        "[if flag { null } else { null }]",
    ] {
        let checked = uses("list<list<i64>?>", entries);
        assert!(checked.rejected, "{entries}: {}", checked.report);
    }
}

/// ERR-2, EXPR-9: an `ok(...)` or `err(...)` takes its type from its place, and
/// is no `null`: what holds it is not made nullable (#5723).
#[test]
fn a_result_tag_makes_no_entry_nullable() {
    for (entries, ty) in [
        ("[if flag { r } else { ok(1) }]", "list<result<i64, str>>"),
        (
            "[if flag { err(\"a\") } else { r }]",
            "list<result<i64, str>>",
        ),
        ("[r, ok(1)]", "list<result<i64, str>>"),
        ("{1: r, 2: ok(1)}", "dict<i64, result<i64, str>>"),
        ("[if flag { r } else { null }]", "list<result<i64, str>?>"),
        (
            "[if flag { r } else { null }, ok(1)]",
            "list<result<i64, str>?>",
        ),
    ] {
        let checked = module(&format!(
            "const fn uses(r: result<i64, str>, flag: bool) {{\n    let d = {entries}\n}}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{entries}: {}", checked.report);
        let found = locals(&checked, "uses");
        assert!(found.contains(&format!("d: {ty}")), "{entries}: {found:?}");
    }
}

/// GEN-8: "A call rejects when it leaves a generic parameter
/// unresolved." A call that is itself an argument is read before its
/// place is known. A parameter its result names may yet be resolved by
/// that place; one its result does not name cannot be, and is reported
/// where the call is first read.
#[test]
fn an_unresolved_parameter_of_a_call_that_is_an_argument_is_rejected() {
    let checked = module(concat!(
        "const fn same<T>(a: T, b: T) -> T => a\n",
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn tag<const N: i64>(x: i64) -> i64 => x\n",
        "const fn uses() {\n",
        // `N` is in no argument and not in the result.
        "    let a = same(tag(1), 2)\n",
        "    let b = same(2, tag(1))\n",
        // The place says what the `T` of `repeat` is.
        "    let c = same(repeat(1), [\"x\"])\n",
        "    let d = same(tag<3>(1), 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:18 type/generic.unresolved GEN-8",
            "m.hgl:7:21 type/generic.unresolved GEN-8",
        ]
    );
    assert_eq!(
        locals(&checked, "uses"),
        ["a: i64", "b: i64", "c: list<str>", "d: i64"]
    );
}

/// GEN-8: "A call rejects when it leaves a generic parameter
/// unresolved." A call read as an argument puts its report off while
/// the place it is given to may yet say what its parameter is. Where
/// the enclosing call is settled and that place stays unknown, nothing
/// will, and each is reported: none is left unresolved in silence.
#[test]
fn an_unresolved_parameter_is_reported_once_nothing_can_resolve_it() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "enum Colour { red, blue }\n",
        "const fn same<T>(a: T, b: T) -> T => a\n",
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn uses() {\n",
        // Neither argument says what `T` is, and nothing is expected.
        "    let a = same(repeat(1), repeat(2))\n",
        "    let b = Box(value: repeat(1))\n",
        // `null` and `.member` have no type of their own.
        "    let c = same(null, null)\n",
        "    let d = same(.red, .blue)\n",
        // Resolved by the place, at whatever depth.
        "    let e: list<str> = same(repeat(1), repeat(2))\n",
        "    let f = same(same(repeat(1), repeat(2)), [\"x\"])\n",
        "    let g: Colour = same(.red, .blue)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:18 type/generic.unresolved GEN-8",
            "m.hgl:7:29 type/generic.unresolved GEN-8",
            "m.hgl:8:24 type/generic.unresolved GEN-8",
            "m.hgl:9:13 type/generic.unresolved GEN-8",
            "m.hgl:10:13 type/generic.unresolved GEN-8",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[4..],
        ["e: list<str>", "f: list<str>", "g: Colour"]
    );
}

/// GEN-8: a call supplies "the first of them", so no more than the
/// callee has. GEN-14: "Check each argument against the corresponding
/// parameter kind." What is written then says nothing of the
/// parameters, and nothing more is reported of the call (ERR-9).
#[test]
fn a_calls_generic_arguments_are_checked_against_its_callee() {
    let checked = module(concat!(
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn helper() -> i64 => 1\n",
        "const fn sized<T, const N: i64>(items: list<T, N>) -> i64 => N\n",
        "const fn uses() {\n",
        "    let a = same<i64, str>(1, 2)\n",
        "    let b = helper<i64>()\n",
        "    let c = same<3>(1, 2)\n",
        "    let d = sized<i64, str>([1, 2])\n",
        // What is written decides, and the arguments are held to it.
        "    let e = same<str>(1, 2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:13 type/generic.argument_count GEN-8",
            "m.hgl:7:13 type/generic.argument_count GEN-8",
            "m.hgl:8:18 type/generic.argument_kind GEN-14",
            "m.hgl:9:24 type/generic.argument_kind GEN-14",
            "m.hgl:10:23 type/type.mismatch EXPR-5",
            "m.hgl:10:26 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked)[..4],
        [
            "`same` takes 1 generic argument and is given 2",
            "`helper` takes no generic arguments and is given 1",
            "`same` takes a type for `T`, and this is a value",
            "`sized` takes a value for `N`, and `str` is a type",
        ]
    );
}

/// GEN-8: "with `operator convert<T, V>(value: V) -> T`,
/// `convert<f64>(count)` supplies T". GEN-5: "Match candidates against
/// the requested output before inputs". The generic arguments a call of
/// an operator writes are the operator's, and where they settle its
/// result that is the output requested of the candidates.
#[test]
fn an_operators_generic_arguments_request_its_output() {
    let checked = module(concat!(
        "operator change<T, V>(value: V) -> T\n",
        "impl const fn change(value: i64) -> f64 => 1.0\n",
        "impl const fn change(value: i64) -> str => \"x\"\n",
        "impl const fn change(value: bool) -> f64 => 1.0\n",
        "const fn uses(count: i64, flag: bool) {\n",
        "    let real = change<f64>(count)\n",
        "    let text = change<str>(count)\n",
        "    let truth = change<f64>(flag)\n",
        // What is written wins over what the place expects.
        "    let wrong: str = change<f64>(count)\n",
        "    let none = change<bool>(count)\n",
        "    let many = change<f64, i64, str>(count)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:22 type/type.mismatch EXPR-5",
            "m.hgl:11:16 operator/operator.no_candidate GEN-5",
            "m.hgl:12:16 type/generic.argument_count GEN-8",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[2..5],
        ["real: f64", "text: str", "truth: f64"]
    );
}

// ---- Generic candidates ----

/// GEN-5: "Select exactly one most-specific admitted candidate. Concrete
/// types outrank variables; structurally constrained variables outrank
/// unconstrained ones." GEN-12: "Compare structural specificity
/// component by component". A generic candidate is admitted with its
/// parameters resolved from the call (GEN-2), and the call has its
/// result's type with them in place.
#[test]
fn the_most_specific_admitted_candidate_is_selected() {
    let checked = module(concat!(
        "operator shape<V, O>(value: V) -> O\n",
        "impl const fn shape<T>(value: T) -> str => \"any\"\n",
        "impl const fn shape<T>(value: list<T>) -> T? => null\n",
        "impl const fn shape(value: list<bool>) -> bool => true\n",
        "impl const fn shape(value: i64) -> i64 => value\n",
        "const fn uses(text: str, flags: list<bool>, names: list<str>) {\n",
        // Only the bare variable takes a `str`.
        "    let plain = shape(text)\n",
        // A variable inside a structure outranks a bare one.
        "    let inner = shape(names)\n",
        // A concrete type outranks both.
        "    let exact = shape(flags)\n",
        "    let whole = shape(1)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[3..],
        ["plain: str", "inner: str?", "exact: bool", "whole: i64"]
    );
}

/// GEN-12: "Compare structural specificity component by component".
/// Two candidates whose parameters are both structures with variables
/// in them are compared part for part: a concrete part outranks a
/// variable in the same place, and one more specific in one part and
/// less in another outranks nothing.
#[test]
fn specificity_is_compared_inside_a_structure() {
    let checked = module(concat!(
        "operator pair<V>(value: V) -> i64\n",
        "impl const fn pair<T>(value: tuple<i64, T>) -> i64 => 1\n",
        "impl const fn pair<U, V>(value: tuple<U, V>) -> i64 => 2\n",
        "operator cross<V>(value: V) -> i64\n",
        "impl const fn cross<T>(value: tuple<i64, T>) -> i64 => 1\n",
        "impl const fn cross<T>(value: tuple<T, str>) -> i64 => 2\n",
        "operator deep<V>(value: V) -> i64\n",
        "impl const fn deep<T>(value: list<tuple<T, bool>>) -> i64 => 1\n",
        "impl const fn deep<T>(value: list<T>) -> i64 => 2\n",
        // TYPE-14: a `T` is given where a `T?` is expected, so both of
        // these take an `i64`. The concrete one outranks.
        "operator maybe<V>(value: V) -> i64\n",
        "impl const fn maybe(value: i64) -> i64 => 1\n",
        "impl const fn maybe<T>(value: T?) -> i64 => 2\n",
        "const fn uses(a: tuple<i64, str>, b: tuple<bool, str>, c: list<tuple<i64, bool>>) {\n",
        // The first candidate's first part is concrete.
        "    let first = pair(a)\n",
        "    let second = pair(b)\n",
        "    let nested = deep(c)\n",
        "    let whole = maybe(1)\n",
        "    let text = maybe(\"x\")\n",
        // Each is more specific in one part: a tie.
        "    let tie = cross(a)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:20:15 operator/operator.ambiguous GEN-5"]
    );
    assert_eq!(
        locals(&checked, "uses")[3..8],
        [
            "first: i64",
            "second: i64",
            "nested: i64",
            "whole: i64",
            "text: i64",
        ]
    );
    // Which candidate each call selected: the first declared of `pair`
    // for `a`, the second for `b`, and the first of `deep`.
    let selected: Vec<usize> = body(&checked, "uses")
        .statements
        .iter()
        .take(5)
        .map(|statement| match statement {
            Stmt::Declare {
                value: Some(value), ..
            } => match &value.kind {
                ExprKind::Call {
                    callee: Callee::Candidate { declaration, .. },
                    ..
                } => *declaration,
                other => panic!("a call of a candidate: {other:?}"),
            },
            other => panic!("a declaration with a value: {other:?}"),
        })
        .collect();
    // Declarations of module `m`, in order: `pair` is 0, its
    // candidates 1 and 2; `cross` 3, 4, 5; `deep` 6, 7, 8; `maybe` 9,
    // 10, 11.
    assert_eq!(selected, [1, 2, 7, 10, 11]);
}

/// GEN-3: "`requires` may use type/category membership, equalities".
/// A generic candidate is admitted only where its condition holds for
/// what its parameter stands for at the call. GEN-1: a repeated
/// parameter is one type.
#[test]
fn a_generic_candidates_condition_is_checked_at_the_call() {
    let checked = module(concat!(
        "struct Quote { bid: f64 }\n",
        "operator below<L, R>(lhs: L, rhs: R) -> bool\n",
        "impl const fn below<T>(lhs: T, rhs: T) -> bool\n",
        "    requires T in {i64, f64, str} => true\n",
        "impl const fn below(lhs: i64, rhs: f64) -> bool => true\n",
        "operator alike<L, R>(lhs: L, rhs: R) -> bool\n",
        "impl const fn alike<T>(lhs: T, rhs: T) -> bool requires T == str => true\n",
        "const fn uses(n: i64, x: f64, text: str, q: Quote) {\n",
        "    let a = below(n, n)\n",
        "    let b = below(text, text)\n",
        "    let c = below(n, x)\n",
        "    let d = alike(text, text)\n",
        // A `Quote` is not among the types the condition names.
        "    let e = below(q, q)\n",
        // Two types for the one `T`, and no other candidate takes them.
        "    let f = below(text, n)\n",
        "    let g = alike(n, n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:13 operator/operator.no_candidate GEN-5",
            "m.hgl:15:13 operator/operator.no_candidate GEN-5",
            "m.hgl:16:13 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[4..8],
        ["a: bool", "b: bool", "c: bool", "d: bool"]
    );
}

/// GEN-5: "tied most-specific candidates are ambiguous". Two candidates
/// that are as specific as one another in every parameter, or each more
/// specific in a different one, are a tie.
#[test]
fn equally_specific_generic_candidates_are_ambiguous() {
    let checked = module(concat!(
        "operator fuse<L, R>(lhs: L, rhs: R) -> i64\n",
        "impl const fn fuse<T>(lhs: T, rhs: i64) -> i64 => 1\n",
        "impl const fn fuse<T>(lhs: i64, rhs: T) -> i64 => 2\n",
        "const fn uses(n: i64, text: str) {\n",
        "    let one = fuse(text, n)\n",
        "    let two = fuse(n, text)\n",
        "    let tie = fuse(n, n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:4:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:8:15 operator/operator.ambiguous GEN-5",
        ]
    );
    assert_eq!(locals(&checked, "uses")[2..4], ["one: i64", "two: i64"]);
}

// ---- A function's generic value parameters ----

/// The generic arguments a call of a function resolved, as written:
/// `["5"]`.
fn generics_of(value: &Expr) -> Vec<String> {
    let ExprKind::Call {
        callee: Callee::Function { generics, .. },
        ..
    } = &value.kind
    else {
        panic!("a call of a function: {:?}", value.kind);
    };
    generics.iter().map(|generic| generic.to_string()).collect()
}

/// GEN-8: "A call may give a generic value parameter of its callee by
/// name, among its named arguments ... A name binds the callee's
/// generic value parameter of that name, or else its parameter of that
/// name ... A generic value parameter the call does not give takes its
/// default, when it has one." GEN-2: "A generic value parameter of a
/// function or a candidate may have a default".
#[test]
fn a_functions_generic_value_parameter_is_given_by_name_or_defaulted() {
    let checked = module(concat!(
        "const fn scale<const factor: i64 = 3>(value: i64) -> i64 => value * factor\n",
        "const fn pick<T, const fallback: T>(value: i64) -> T => fallback\n",
        "const fn uses<const M: i64>(n: i64) {\n",
        "    let plain = scale(n)\n",
        "    let wide = scale(n, factor: 5)\n",
        "    let written = scale<7>(n)\n",
        // A constant expression, and a generic value parameter in scope.
        "    let sum = scale(n, factor: 2 + 2)\n",
        "    let passed = scale(n, factor: M)\n",
        // What `fallback` is given says what `T` is.
        "    let text = pick(1, fallback: \"none\")\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let statements = &body(&checked, "uses").statements;
    let resolved: Vec<Vec<String>> = statements
        .iter()
        .map(|statement| match statement {
            Stmt::Declare {
                value: Some(value), ..
            } => generics_of(value),
            other => panic!("a declaration with a value: {other:?}"),
        })
        .collect();
    // TYPE-18, FMT-5: `2 + 2` works out to `4`, which the argument
    // displays by its canonical value; `M` has no value and shows as
    // written.
    assert_eq!(
        resolved,
        [
            vec!["3"],
            vec!["5"],
            vec!["7"],
            vec!["4"],
            vec!["M"],
            vec!["str", "\"none\""],
        ]
    );
    assert_eq!(locals(&checked, "uses")[6], "text: str");
    // What gives a generic value parameter is no argument of the call.
    let Stmt::Declare {
        value: Some(wide), ..
    } = &statements[1]
    else {
        panic!("a declaration with a value");
    };
    let ExprKind::Call { arguments, .. } = &wide.kind else {
        panic!("a call");
    };
    assert_eq!(arguments.len(), 1);
}

/// GEN-8: "The value a call gives a generic value parameter is a
/// compile-time constant ... Any other rejects." GEN-13: it is of the
/// parameter's ordinary type, and so is a default the call takes.
/// EXPR-2: a parameter is given once.
#[test]
fn a_functions_generic_value_parameter_is_given_a_constant_of_its_type() {
    let checked = module(concat!(
        "const fn scale<const factor: i64 = 3>(value: i64) -> i64 => value * factor\n",
        "const fn hold<T, const fallback: T = 2>(value: T) -> T => fallback\n",
        "const fn sized<const N: i64 = 2>(items: list<i64, N>) -> i64 => N\n",
        "const fn uses(n: i64, count: i64) {\n",
        // A parameter is known only when the program runs.
        "    let runtime = scale(n, factor: count)\n",
        "    let mistyped = scale(n, factor: \"wide\")\n",
        "    let twice = scale<4>(n, factor: 5)\n",
        "    let again = scale(n, factor: 4, factor: 5)\n",
        // No generic value parameter and no parameter has the name.
        "    let unknown = scale(n, length: 5)\n",
        // The default, `2`, is an `f64` beside one and no `str`.
        "    let real = hold(1.5)\n",
        "    let text = hold(\"a\")\n",
        // What `fallback` is given says `T` is an `i64`, before the
        // argument is held to it: a `null` is no `i64`.
        "    let absent = hold(null, fallback: 1)\n",
        // GEN-8d: a default is "the last thing tried", after the
        // arguments, and the entries say what `N` is.
        "    let pair = sized([1, 2])\n",
        "    let triple = sized([1, 2, 3])\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:36 type/generic.argument_constant GEN-8",
            "m.hgl:7:37 type/type.mismatch EXPR-5",
            "m.hgl:8:29 name/argument.duplicate EXPR-2",
            "m.hgl:9:37 name/argument.duplicate EXPR-2",
            "m.hgl:10:28 name/argument.unknown EXPR-2",
            "m.hgl:12:16 type/type.mismatch GEN-13",
            "m.hgl:13:23 type/type.mismatch TYPE-14",
        ]
    );
    assert_eq!(
        messages(&checked)[5],
        "this leaves `fallback` to its default, an `i64`, and `fallback` is `str` here"
    );
    assert_eq!(locals(&checked, "uses")[7], "real: f64");
}

// ---- A default on any generic value parameter ----

/// GEN-2: "A generic value parameter may have a default, a function's,
/// a candidate's, a struct's, or an operator's, which it takes where a
/// call or an application neither gives it nor resolves it (GEN-8). A
/// type parameter and a pack have none." "Where an application supplies
/// none, a generic value parameter that nothing says anything of takes
/// its default: for `struct Window<const size: i64 = 3>`,
/// `value: Window` is a `Window<3>`." GEN-13: a default is of its
/// parameter's type.
#[test]
fn a_struct_named_bare_takes_the_defaults_of_its_generic_values() {
    let checked = module(concat!(
        "struct Window<const size: i64 = 3> { values: list<f64, size> }\n",
        "struct Grid<const rows: i64 = 2, const cols: i64 = 2> {\n",
        "    cells: list<list<f64, cols>, rows>\n",
        "}\n",
        "struct Box<T> { value: T }\n",
        // A type parameter has no default: the struct is not named bare.
        "struct Run<T, const size: i64 = 3> { values: list<T, size> }\n",
        "struct Bad<const size: i64 = \"three\"> { values: list<f64, size> }\n",
        // A default whose type names a type parameter is of it for one
        // construction and not another.
        "struct Hold<T, const fallback: T = 2> { value: T }\n",
        "const fn uses(w: Window, five: Window<5>, g: Grid, xs: list<f64, 3>) {\n",
        "    let values = w.values\n",
        "    let wide = five.values\n",
        "    let cells = g.cells\n",
        // A construction that nothing else says the size of.
        "    let made = Window(values: xs)\n",
        "    let held = Hold(value: 1.5)\n",
        "    let text = Hold(value: \"x\")\n",
        "}\n",
        "const fn rejected(b: Box, r: Run) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:30 type/type.mismatch GEN-13",
            "m.hgl:16:16 type/type.mismatch GEN-13",
            "m.hgl:18:22 type/generic.argument_count GEN-2",
            "m.hgl:18:30 type/generic.argument_count GEN-2",
        ]
    );
    assert_eq!(
        locals(&checked, "uses"),
        [
            "w: Window<3>",
            "five: Window<5>",
            "g: Grid<2, 2>",
            "xs: list<f64, 3>",
            "values: list<f64, 3>",
            "wide: list<f64, 5>",
            "cells: list<list<f64, 2>, 2>",
            "made: Window<3>",
            // The default `2` of the `f64` parameter displays by its
            // canonical value (TYPE-18, FMT-5).
            "held: Hold<f64, 2.0>",
            "text: Hold<str, 2>",
        ]
    );
}

/// GEN-8: "An operator's takes part in the output requested, in GEN-2's
/// order: what the call writes, then what its place expects, then its
/// arguments, and the default where none of them says."
#[test]
fn an_operators_default_is_part_of_the_output_requested() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        "impl const fn window(value: f64) -> list<f64, 3> => [value, value, value]\n",
        "impl const fn window(value: f64) -> list<f64, 5> =>\n",
        "    [value, value, value, value, value]\n",
        "operator copy<const size: i64 = 3>(value: list<f64, size>) -> list<f64, size>\n",
        "impl const fn copy<const N: i64>(value: list<f64, N>) -> list<f64, N> => value\n",
        "const fn uses(x: f64, five: list<f64, 5>) {\n",
        // The default: a list of three.
        "    let three = window<f64>(x)\n",
        "    let also = window(x)\n",
        // What the call writes, and what its place expects, come first.
        "    let written = window<f64, 5>(x)\n",
        "    let placed: list<f64, 5> = window<f64>(x)\n",
        // And so does an argument.
        "    let copied = copy(five)\n",
        // What the call writes decides, and the place expects another.
        "    let wrong: list<f64, 5> = window<f64, 3>(x)\n",
        "}\n",
        // GEN-13: a default the call takes is of its parameter's type as
        // the call resolves it. GEN-2: an abstract struct widens what an
        // earlier argument decided, for an operator's generics too.
        "operator choose<T, const fallback: T = 2>(value: T) -> T\n",
        "impl const fn choose(value: i64) -> i64 => value\n",
        "impl const fn choose(value: str) -> str => value\n",
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "operator same<T, const mode: i64 = 0>(left: T, right: T) -> T\n",
        "impl const fn same(left: Shape, right: Shape) -> Shape => left\n",
        // A value the call does not say leaves the rest of the output
        // requested as it is: three rows, of any width.
        "operator grid<const cols: i64, const rows: i64 = 3>() -> list<list<f64, cols>, rows>\n",
        "impl const fn grid() -> list<list<f64, 2>, 3> => [[1.0, 2.0], [1.0, 2.0], [1.0, 2.0]]\n",
        "impl const fn grid() -> list<list<f64, 2>, 5> =>\n",
        "    [[1.0, 2.0], [1.0, 2.0], [1.0, 2.0], [1.0, 2.0], [1.0, 2.0]]\n",
        // A value the output requested does not say is still the
        // candidate's to find from its argument.
        "operator wrap<V, const width: i64, const rows: i64 = 3>(value: V) -> list<list<f64, width>, rows>\n",
        "impl const fn wrap<const N: i64>(value: list<f64, N>) -> list<list<f64, N>, 3>\n",
        "    requires N == 2 => [value, value, value]\n",
        // TYPE-14: a result is a value of the optional type requested.
        "operator make<T, const n: i64 = 3>() -> list<T, n>?\n",
        "impl const fn make() -> list<f64, 3> => [1.0, 2.0, 3.0]\n",
        "const fn resolved(shape: Shape, round: Round, pair: list<f64, 2>) {\n",
        "    let wrapped = wrap(pair)\n",
        "    let made = make()\n",
        "    let rows = grid()\n",
        "    let whole = choose(1)\n",
        "    let text = choose(\"x\")\n",
        "    let child_first = same(round, shape)\n",
        "    let parent_first = same(shape, round)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:31 type/type.mismatch EXPR-5",
            "m.hgl:37:16 type/type.mismatch GEN-13",
        ]
    );
    assert_eq!(
        locals(&checked, "resolved")[3..],
        [
            "wrapped: list<list<f64, 2>, 3>",
            "made: list<f64, 3>",
            "rows: list<list<f64, 2>, 3>",
            "whole: i64",
            "text: _",
            "child_first: Shape",
            "parent_first: Shape",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[2..7],
        [
            "three: list<f64, 3>",
            "also: list<f64, 3>",
            "written: list<f64, 5>",
            "placed: list<f64, 5>",
            "copied: list<f64, 5>",
        ]
    );
}

// ---- Abstract parents ----

/// OPS-2: "`==` and `!=` compare two values of one type." Core's
/// candidate is `eq_<T>(lhs: T, rhs: T)`. GEN-2: the first argument
/// that says what `T` is decides it, and "One later argument changes
/// what an earlier argument decided: an abstract struct that the type
/// decided inherits from widens the parameter to that struct, so the
/// order of two such arguments does not matter. What the call writes,
/// or its place expects, is not widened".
#[test]
fn an_abstract_parent_widens_what_an_earlier_argument_decided() {
    let checked = module(concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "struct Square : Shape { side: f64 }\n",
        "const fn same<T>(left: T, right: T) -> T => left\n",
        "const fn uses(shape: Shape, round: Round, square: Square) {\n",
        "    let parent_first = shape == round\n",
        "    let child_first = round != shape\n",
        "    let either = same(round, shape)\n",
        // Neither inherits from the other.
        "    let siblings = round == square\n",
        // What the call writes, and what its place expects, stand.
        "    let written = same<Round>(round, shape)\n",
        "    let placed: Round = same(round, shape)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:26 operator/operator.no_candidate OPS-2",
            "m.hgl:11:38 type/type.mismatch EXPR-5",
            "m.hgl:12:37 type/type.mismatch EXPR-5",
        ]
    );
    let statements = &body(&checked, "uses").statements;
    let value = |index: usize| match &statements[index] {
        Stmt::Declare {
            value: Some(value), ..
        } => value,
        other => panic!("a declaration with a value: {other:?}"),
    };
    let generics_of = |value: &Expr| {
        let ExprKind::Call {
            callee: Callee::Candidate { generics, .. },
            ..
        } = &value.kind
        else {
            panic!("a call of a candidate");
        };
        generics
            .iter()
            .map(|generic| generic.to_string())
            .collect::<Vec<_>>()
    };
    // Core supplies OPS-14's abstract `compare_<S>`, so OPS-12's mixed
    // candidate fits and beats widening under GEN-5l.
    assert_eq!(
        call_of(&checked, value(0)).0,
        "eq_<L, R>(lhs: L, rhs: R) -> bool"
    );
    assert_eq!(generics_of(value(0)), ["Shape", "Round"]);
    assert_eq!(
        call_of(&checked, value(1)).0,
        "ne_<L, R>(lhs: L, rhs: R) -> bool"
    );
    assert_eq!(generics_of(value(1)), ["Round", "Shape"]);
    assert_eq!(
        locals(&checked, "uses")[3..7],
        [
            "parent_first: bool",
            "child_first: bool",
            "either: Shape",
            "siblings: bool"
        ]
    );
}
