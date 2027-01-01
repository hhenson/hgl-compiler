//! What each generic parameter is, a type, a value or a type pack, and
//! each generic argument against the parameter it is given to. Each test
//! cites its rule.
//!
//! A finding is written `file:line:column category/code rule`; a code
//! local to this compiler has `local:` before it.

use crate::common;

use common::{Checked, check, module};
use hgl_analyser::{Detail, GenericKind};

/// No findings.
const NONE: [&str; 0] = [];

/// GEN-8 and EXPR-5: the first or a later written type argument fixes
/// the corresponding public parameter of a function or operator call.
#[test]
fn written_generic_types_constrain_call_arguments() {
    let checked = module(concat!(
        "const fn first_fn<K, M>(key: K, mode: M) -> i64 => 1\n",
        "const fn later_fn<M, K>(mode: M, key: K) -> i64 => 1\n",
        "operator first_op<K, M>(key: K, mode: M) -> i64\n",
        "impl const fn first_op(key: str, mode: bool) -> i64 => 1\n",
        "operator later_op<M, K>(mode: M, key: K) -> i64\n",
        "impl const fn later_op(mode: bool, key: str) -> i64 => 1\n",
        "impl const fn later_op(mode: bool, key: f64) -> i64 => 2\n",
        "const fn a() -> i64 => first_fn<i64?, bool>(\"a\", true)\n",
        "const fn b() -> i64 => later_fn<bool, i64>(true, \"a\")\n",
        "const fn c() -> i64 => first_op<i64?, bool>(\"a\", true)\n",
        "const fn d() -> i64 => later_op<bool, i64>(true, key: \"a\")\n",
        "const fn explicit() -> i64 => later_op<bool, str>(true, \"a\")\n",
        "const fn inferred() -> i64 => later_op<bool>(true, \"a\")\n",
        "const fn widened() -> i64 => later_op<bool, f64>(true, 7)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:45 type/type.mismatch EXPR-5",
            "m.hgl:10:50 type/type.mismatch EXPR-5",
            "m.hgl:11:24 operator/operator.no_candidate GEN-5",
            "m.hgl:12:24 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// GEN-8 also fixes a constant used in a public input's type (TYPE-10).
/// A known public function template checks its own type under FN-17.
#[test]
fn written_generics_constrain_a_size_and_a_function_template() {
    let checked = module(concat!(
        "operator sized<const N: i64>(items: list<i64, N>) -> i64\n",
        "impl const fn sized(items: list<i64, 2>) -> i64 => 2\n",
        "const fn bad_size(items: list<i64, 2>) -> i64 => sized<3>(items)\n",
        "const fn good_size(items: list<i64, 2>) -> i64 => sized<2>(items)\n",
        "operator select<T>(f: const fn(T) -> i64) -> i64\n",
        "impl const fn select(f: const fn(str) -> i64) -> i64 => f(\"a\")\n",
        "const fn combine(text: str) -> i64 => 1\n",
        "const fn bad_fn() -> i64 => select<i64>(combine)\n",
        "const fn good_fn() -> i64 => select<str>(combine)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:50 operator/operator.no_candidate GEN-5",
            "m.hgl:9:29 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// EXPR-5: a contextual argument is checked with the written public
/// generic in place and may still use the ordinary literal widening.
#[test]
fn a_written_generic_checks_a_contextual_argument() {
    let checked = module(concat!(
        "operator pick<T>(items: list<T>) -> i64\n",
        "impl const fn pick(items: list<str>) -> i64 => 1\n",
        "impl const fn pick(items: list<f64>) -> i64 => 2\n",
        "const fn bad() -> i64 => pick<i64>([\"a\"])\n",
        "const fn good() -> i64 => pick<f64>([1])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:26 operator/operator.no_candidate GEN-5"]
    );
}

/// TYPE-10: a public unsized list takes a fixed list of the same
/// element type after GEN-8 binds the generic it names.
#[test]
fn a_written_list_element_type_keeps_fixed_list_admission() {
    let checked = module(concat!(
        "operator pick<T>(items: list<T>) -> i64\n",
        "impl const fn pick(items: list<i64>) -> i64 => 1\n",
        "impl const fn pick(items: list<str>) -> i64 => 2\n",
        "const fn good(items: list<i64, 2>) -> i64 => pick<i64>(items)\n",
        "const fn bad(items: list<str, 2>) -> i64 => pick<i64>(items)\n",
        "fn lifted(items: list<i64, 2>) -> i64 => pick<i64>(items)\n",
        "const fn read_nullable(items: list<i64>?) -> i64 => pick<i64>(items)\n",
        "const fn read_result(items: result<list<i64>, error>) -> i64 => pick<i64>(items)\n",
        "operator optional<T>(items: list<T>?) -> i64\n",
        "impl const fn optional(items: list<i64>) -> i64 => 3\n",
        "const fn pass_fixed(items: list<i64, 2>) -> i64 => optional<i64>(items)\n",
        "operator nest<T>(rows: list<list<T>>) -> i64\n",
        "impl const fn nest(rows: list<list<i64>>) -> i64 => 4\n",
        "impl const fn nest(rows: list<list<str>>) -> i64 => 5\n",
        "const fn nested(rows: list<list<i64>, 2>) -> i64 => nest<i64>(rows)\n",
        "const fn wrong_nested(rows: list<list<str>, 2>) -> i64 => nest<i64>(rows)\n",
        "operator full_result<T, const N: i64>(items: result<list<T, N>, error>) -> i64\n",
        "impl const fn full_result(items: result<list<i64, 2>, error>) -> i64 => 6\n",
        "const fn pass_result(items: result<list<i64, 2>, error>) -> i64 => full_result<i64, 2>(items)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:45 operator/operator.no_candidate GEN-5",
            "m.hgl:17:59 operator/operator.no_candidate GEN-5",
        ]
    );
}

/// TYPE-10: written operator input patterns preserve fixed list
/// extents inside sequence, tuple and dictionary literals. The selected
/// candidate still checks its own extents.
#[test]
fn written_operator_inputs_keep_extents_inside_literals() {
    let checked = module(concat!(
        "operator list_take<T, const N: i64, const M: i64>(items: list<list<T, N>, M>) -> i64\n",
        "impl const fn list_take(items: list<list<i64, 2>, 2>) -> i64 => 1\n",
        "operator tuple_take<T, const N: i64>(item: tuple<list<T, N>, bool>) -> i64\n",
        "impl const fn tuple_take(item: tuple<list<i64, 2>, bool>) -> i64 => 2\n",
        "operator dict_take<T, const N: i64>(items: dict<str, list<T, N>>) -> i64\n",
        "impl const fn dict_take(items: dict<str, list<i64, 2>>) -> i64 => 3\n",
        "operator sized<T, const N: i64>(item: tuple<list<T, N>, bool>) -> i64\n",
        "impl const fn sized(item: tuple<list<i64, 2>, bool>) -> i64 => 4\n",
        "const fn good(row: list<i64, 2>) {\n",
        "    let a = list_take<i64, 2, 2>([row, row])\n",
        "    let b = list_take([row, row])\n",
        "    let c = tuple_take<i64, 2>((row, true))\n",
        "    let d = tuple_take((row, true))\n",
        "    let e = dict_take<i64, 2>({\"row\": row})\n",
        "    let f = dict_take({\"row\": row})\n",
        "    let g = sized<i64, 2>((row, true))\n",
        "    let h = list_take<i64, 2, 2>([[13, 29], [13, 29]])\n",
        "    let i = list_take<i64, 2, 2>({ [row, row] })\n",
        "    let j = list_take<i64, 2, 2>([{ row }, { row }])\n",
        "    let k = tuple_take<i64, 2>(if true { (row, true) } else { (row, false) })\n",
        "}\n",
        "const fn wrong_item(row: list<str, 2>) -> i64 => dict_take<i64, 2>({\"row\": row})\n",
        "const fn wrong_size(row: list<i64, 3>) -> i64 => sized<i64, 2>((row, true))\n",
        "const fn wrong_candidate_size(row: list<i64, 3>) -> i64 => tuple_take<i64, 2>((row, true))\n",
        "const fn nullable_row(row: list<i64, 2>?) {\n",
        "    let a = list_take<i64, 2, 2>([row, row])\n",
        "    let b = tuple_take<i64, 2>((row, true))\n",
        "    let c = dict_take<i64, 2>({\"row\": row})\n",
        "}\n",
        "const fn result_row(row: result<list<i64, 2>, error>) {\n",
        "    let a = list_take<i64, 2, 2>([row, row])\n",
        "    let b = tuple_take<i64, 2>((row, true))\n",
        "    let c = dict_take<i64, 2>({\"row\": row})\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:23:50 operator/operator.no_candidate GEN-5",
            "m.hgl:24:50 operator/operator.no_candidate GEN-5",
            "m.hgl:25:60 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report,
    );
}

/// TYPE-10 and ERR-2: an inline result tag preserves a compatible list
/// extent during the public input check. Ordinary assignments and the
/// candidate's own input still require their concrete types.
#[test]
fn written_operator_inputs_keep_extents_inside_result_tags() {
    let checked = module(concat!(
        "operator success<T, const N: i64>(value: result<list<T, N>, error>) -> i64\n",
        "impl const fn success(value: result<list<i64, 2>, error>) -> i64 => 1\n",
        "operator failure<T, const N: i64>(value: result<bool, list<T, N>>) -> i64\n",
        "impl const fn failure(value: result<bool, list<i64, 2>>) -> i64 => 2\n",
        "operator nested<T, const N: i64>(value: tuple<str, result<list<T, N>, error>>) -> i64\n",
        "impl const fn nested(value: tuple<str, result<list<i64, 2>, error>>) -> i64 => 3\n",
        "const fn good(row: list<i64, 2>) {\n",
        "    let a = success<i64, 2>(ok(row))\n",
        "    let b = failure<i64, 2>(err(row))\n",
        "    let c = nested<i64, 2>((\"slot\", ok(row)))\n",
        "    let d = success(ok(row))\n",
        "    let e = failure(err(row))\n",
        "}\n",
        "const fn wrong_element(row: list<str, 2>) -> i64 => success<i64, 2>(ok(row))\n",
        "const fn wrong_candidate_size(row: list<i64, 3>) -> i64 => failure<i64, 2>(err(row))\n",
        "const fn ordinary(row: list<i64, 2>) -> result<list<i64>, error> => ok(row)\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
            "type/type.mismatch",
        ],
        "{}",
        checked.report,
    );
}

/// ERR-14, TYPE-10 and GEN-8: a result input can read a temporal child
/// whole and retain the fixed extent of its list payload.
#[test]
fn written_operator_inputs_keep_checked_child_result_extents() {
    let checked = module(concat!(
        "operator pick<T, const N: i64>(row: result<list<T, N>, error>) -> i64\n",
        "impl const fn pick(row: result<list<i64, 2>, error>) -> i64 => 1\n",
        "fn direct(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when { return pick<i64, 2>(rows[index]) }\n",
        "}\n",
        "fn aliased(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when {\n",
        "        let row = rows[index]\n",
        "        return pick<i64, 2>(row)\n",
        "    }\n",
        "}\n",
        "fn annotated(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when {\n",
        "        let row: result<list<i64, 2>, error> = rows[index]\n",
        "        return pick<i64, 2>(row)\n",
        "    }\n",
        "}\n",
        "fn inferred(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when { return pick(rows[index]) }\n",
        "}\n",
        "fn wrong(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when { return pick<str, 2>(rows[index]) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:23:19 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report,
    );
}

/// ERR-14 and TYPE-10 also apply to a checked child inside a compound
/// operand where GEN-8 fixes the element type of a public result pattern.
#[test]
fn written_operator_inputs_keep_compound_checked_child_results() {
    let checked = module(concat!(
        "operator pair<T, const N: i64>(v: tuple<i64, result<list<T, N>, error>>) -> i64\n",
        "impl const fn pair(v: tuple<i64, result<list<i64, 3>, error>>) -> i64 => 1\n",
        "operator sequence<T, const N: i64, const M: i64>(v: list<result<list<T, N>, error>, M>) -> i64\n",
        "impl const fn sequence(v: list<result<list<i64, 3>, error>, 2>) -> i64 => 2\n",
        "fn good(rows: list<list<i64, 3>, 2>, index: i64) -> i64 {\n",
        "    when {\n",
        "        let row = rows[index]\n",
        "        let explicit = pair<i64, 3>((3, rows[index]))\n",
        "        let inferred = pair((3, rows[index]))\n",
        "        let alias = pair<i64, 3>((3, row))\n",
        "        let entries = sequence<i64, 3, 2>([rows[index], row])\n",
        "        return explicit + inferred + alias + entries\n",
        "    }\n",
        "}\n",
        "fn wrong_type(rows: list<list<i64, 3>, 2>, index: i64) -> i64 {\n",
        "    when { return pair<str, 3>((3, rows[index])) }\n",
        "}\n",
        "fn wrong_size(rows: list<list<i64, 2>, 2>, index: i64) -> i64 {\n",
        "    when { return pair<i64, 3>((3, rows[index])) }\n",
        "}\n",
        "const fn unwrapped(row: list<i64, 3>) -> i64 => pair<i64, 3>((3, row))\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
        ],
        "{}",
        checked.report,
    );
}

/// EXPR-17 and TYPE-10: when an operator supplies a public pattern,
/// the comprehension fits each entry without losing its fixed extent.
#[test]
fn written_operator_inputs_keep_extents_inside_comprehensions() {
    let checked = module(concat!(
        "operator success<T, const N: i64>(v: result<list<list<T, N>>, error>) -> i64\n",
        "impl const fn success(v: result<list<list<i64, 2>>, error>) -> i64 => 1\n",
        "operator failure<T, const N: i64>(v: result<bool, list<list<T, N>>>) -> i64\n",
        "impl const fn failure(v: result<bool, list<list<i64, 2>>>) -> i64 => 2\n",
        "operator pair<T, const N: i64>(v: tuple<str, list<list<T, N>>>) -> i64\n",
        "impl const fn pair(v: tuple<str, list<list<i64, 2>>>) -> i64 => 3\n",
        "const fn good(row: list<i64, 2>, flag: bool) {\n",
        "    let a = success<i64, 2>(ok([for i in 0..<2: row]))\n",
        "    let b = success(ok([for i in 0..<2: row]))\n",
        "    let c = failure<i64, 2>(err([for i in 0..<2: { row }]))\n",
        "    let d = failure(err([for i in 0..<2: row]))\n",
        "    let e = pair<i64, 2>((\"slot\", [for i in 0..<2: if flag { row } else { row }]))\n",
        "    let f = pair((\"slot\", [for i in 0..<2: row]))\n",
        "}\n",
        "const fn wrong_element(row: list<str, 2>) -> i64 => success<i64, 2>(ok([for i in 0..<2: row]))\n",
        "const fn wrong_size(row: list<i64, 3>) -> i64 => failure<i64, 2>(err([for i in 0..<2: row]))\n",
        "const fn ordinary(row: list<i64, 2>) -> list<list<i64>> => [for i in 0..<2: row]\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
            "type/type.mismatch",
        ],
        "{}",
        checked.report,
    );
}

/// EXPR-17: a value loop form with no constant pass count is an ordinary
/// `list<T>` and reports `type.mismatch` where a fixed list is expected.
#[test]
fn value_comprehension_without_constant_pass_count_reports_type_mismatch() {
    let checked = module(concat!(
        "const fn runtime_extent(count: i64) -> list<i64, 4> => [for index in 0..<count: index]\n",
        "const fn dynamic_list(values: list<i64>) -> list<i64, 4> => [for item in values: item]\n",
        "const fn local_binding(count: i64) -> list<i64, 4> {\n",
        "    let items: list<i64, 4> = [for index in 0..<count: index]\n",
        "    return items\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:56 type/type.mismatch TYPE-10",
            "m.hgl:3:61 type/type.mismatch TYPE-10",
            "m.hgl:5:31 type/type.mismatch TYPE-10",
        ]
    );
}

/// TYPE-11 and FN-12: a matching window can be read as a list, and a
/// value candidate takes it (#997). Writing a generic type argument
/// leaves that admission to candidate selection; a written element
/// type the window's V is not is reported at the argument by the
/// written-input check.
#[test]
fn written_operator_inputs_keep_window_lifting_available() {
    let checked = module(concat!(
        "operator first<T>(items: list<T>) -> i64\n",
        "impl const fn first(items: list<i64>) -> i64 => items[0]\n",
        "fn written(items: rolling_window<i64, 3, 2>) -> i64 => first<i64>(items)\n",
        "fn inferred(items: rolling_window<i64, 3, 2>) -> i64 => first(items)\n",
        "fn wrong(items: rolling_window<i64, 3, 2>) -> i64 => first<str>(items)\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["operator/operator.no_candidate",],
        "{}",
        checked.report,
    );
}

/// The message of each finding, in order.
fn messages(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect()
}

/// The generic parameters of the declaration `name` of module `m`, each
/// as `name:kind`.
fn kinds(checked: &Checked, name: &str) -> Vec<String> {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    let generics = match &module.details[index] {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        other => panic!("{name} is {other:?}"),
    };
    generics
        .iter()
        .map(|generic| {
            let kind = match &generic.kind {
                GenericKind::Plain => "unsettled".to_string(),
                GenericKind::Type => "type".to_string(),
                GenericKind::Pack { .. } => "pack".to_string(),
                GenericKind::Value(ty) => format!("value {ty}"),
            };
            format!("{}:{kind}", generic.name)
        })
        .collect()
}

/// GEN-13: "A generic parameter denotes a type, type pack, or
/// compile-time ordinary value ... Infer its kind from signature
/// positions and constraints. An explicit `const N: V` declares a value
/// parameter of ordinary type V."
#[test]
fn a_plain_parameter_is_what_its_signature_uses_it_as() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct Sized<N> { items: list<f64, N> }\n",
        "struct Window<D> { values: rolling_window<f64, D> }\n",
        "struct Grid<N, M, T> { cells: list<list<T, M>, N> }\n",
        "struct Defaulted<N> { size: i64 = N }\n",
        "abstract struct Base<T> { id: T }\n",
        "struct Child<T> : Base<T> { extra: i64 }\n",
        "fn first<T>(items: list<T>) -> T { when {} }\n",
        "fn result_only<T>() -> T { when {} }\n",
        "fn fixed<N>(items: list<f64, N + 1>) {}\n",
        "fn packed<T>(rest: ...T) {}\n",
        "const fn defaulted<N>(size: i64 = N * 2) -> i64 => size\n",
        // Through another struct's parameter.
        "fn through<T, N>(boxed: Box<T>, sized: Sized<N>) {}\n",
        "fn declared<const N: i64, ...Ts>(items: list<f64, N>, rest: ...Ts) {}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(kinds(&checked, "Box"), ["T:type"]);
    // A value written plain has no declared type.
    assert_eq!(kinds(&checked, "Sized"), ["N:value _"]);
    assert_eq!(kinds(&checked, "Window"), ["D:value _"]);
    assert_eq!(
        kinds(&checked, "Grid"),
        ["N:value _", "M:value _", "T:type"]
    );
    assert_eq!(kinds(&checked, "Defaulted"), ["N:value _"]);
    assert_eq!(kinds(&checked, "Child"), ["T:type"]);
    assert_eq!(kinds(&checked, "first"), ["T:type"]);
    assert_eq!(kinds(&checked, "result_only"), ["T:type"]);
    assert_eq!(kinds(&checked, "fixed"), ["N:value _"]);
    assert_eq!(kinds(&checked, "packed"), ["T:type"]);
    assert_eq!(kinds(&checked, "defaulted"), ["N:value _"]);
    assert_eq!(kinds(&checked, "through"), ["T:type", "N:value _"]);
    assert_eq!(kinds(&checked, "declared"), ["N:value i64", "Ts:pack"]);
}

/// GEN-13: a use as an argument of a generic type says what a parameter
/// is once that type's own parameter is settled, whichever is declared
/// first and however the structs name one another.
#[test]
fn kinds_are_settled_across_structs() {
    let checked = check(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export struct Outer<N> { inner: Inner<N> }\n",
                "export struct Inner<N> { items: list<f64, N> }\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use lib::{Outer}\n",
                // Each names the other; one field settles both.
                "struct Ping<N> { pong: atomic<Pong<N>?> = null }\n",
                "struct Pong<N> {\n    ping: atomic<Ping<N>?> = null\n    items: list<f64, N>\n}\n",
                "struct Chain<A> { next: Middle<A> }\n",
                "struct Middle<B> { last: Ping<B> }\n",
                "fn uses<K>(outer: Outer<K>, chain: Chain<3>) {}\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE);
    assert_eq!(kinds(&checked, "Ping"), ["N:value _"]);
    assert_eq!(kinds(&checked, "Pong"), ["N:value _"]);
    assert_eq!(kinds(&checked, "Chain"), ["A:value _"]);
    assert_eq!(kinds(&checked, "Middle"), ["B:value _"]);
    assert_eq!(kinds(&checked, "uses"), ["K:value _"]);
}

/// GEN-13: "Reject conflicting kinds or an unresolved kind lacking a
/// determining declaration/constraint." A struct is always given its
/// arguments, so nothing later says what an unused parameter of one is.
/// A function's is supplied by a call: the function is accepted, and a
/// call that supplies no type for it is rejected (owner's decision of
/// 2026-11-15 on hgl_spec issue 21, reading 33).
#[test]
fn a_parameters_uses_agree_and_something_says_what_it_is() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct Sized<N> { items: list<f64, N> }\n",
        // A type, then a size; a size, then a type; through two structs.
        "fn both<T>(value: T, items: list<f64, T>) {}\n",
        "struct Mixed<N> {\n    items: list<f64, N>\n    value: N\n}\n",
        "fn crossed<X>(boxed: Box<X>, sized: Sized<X>) {}\n",
        // Nothing in the signature names these. The functions are for
        // their calls to settle; the struct is not.
        "fn unused<T>(value: i64) {}\n",
        "struct Phantom<T> { width: i64 }\n",
        "const fn body_only<T>(value: i64) -> i64 {\n    let items: list<T> = []\n    return value\n}\n",
        // A constraint says what it is (#1369).
        "fn constrained<T>(value: i64) requires T in {i64, f64} {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:39 type/generic.kind_conflict GEN-13",
            "m.hgl:7:12 type/generic.kind_conflict GEN-13",
            "m.hgl:9:43 type/generic.kind_conflict GEN-13",
            "m.hgl:11:16 type/generic.kind_unresolved GEN-13",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`T` is used as a type and as a value",
            "`N` is used as a type and as a value",
            "`X` is used as a type and as a value",
            "nothing in the signature of `Phantom` says whether `T` is a type or a value",
        ]
    );
    assert_eq!(kinds(&checked, "both"), ["T:unsettled"]);
    assert_eq!(kinds(&checked, "unused"), ["T:unsettled"]);
    assert_eq!(kinds(&checked, "body_only"), ["T:unsettled"]);
    assert_eq!(kinds(&checked, "constrained"), ["T:type"]);
}

/// GEN-13: "an unresolved kind lacking a determining
/// declaration/constraint" rejects. A parameter that is only handed on,
/// to a parameter that nothing settles either, is determined by
/// nothing: structs that only name one another settle no kind.
#[test]
fn a_parameter_that_is_only_handed_on_is_unresolved() {
    let checked = module(concat!(
        "struct Node<T> { next: atomic<Node<T>?> = null }\n",
        "struct Ping<T> { pong: atomic<Pong<T>?> = null }\n",
        "struct Pong<T> { ping: atomic<Ping<T>?> = null }\n",
        // One use elsewhere settles the whole ring.
        "struct Tree<T> {\n    next: atomic<Tree<T>?> = null\n    value: T\n}\n",
        // A function given such a struct is not where the fault is.
        "fn uses<K>(node: Node<K>) {}\n",
        // A type nothing declares may yet say what its argument is.
        "struct Open<T> { held: Missing<T> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:3:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:4:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:10:24 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(kinds(&checked, "Tree"), ["T:type"]);
    assert_eq!(kinds(&checked, "uses"), ["K:unsettled"]);
    assert_eq!(kinds(&checked, "Open"), ["T:unsettled"]);
}

/// GEN-14: "Check each argument against the corresponding parameter
/// kind; shared name syntax is not a second interpretation."
#[test]
fn an_argument_is_of_its_parameters_kind() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct Sized<const N: i64> { width: i64 }\n",
        "struct Count<N> { items: list<f64, N> }\n",
        "struct Row<T, ...Ts> { first: T }\n",
        "enum Side { buy, sell }\n",
        "fn good<T, const N: i64, M>(a: Box<i64>, b: Sized<3>, c: Sized<2 * 3>, d: Row<i64, str, f64>,\n",
        "    e: Box<Side>, f: Box<T>, g: Sized<N>, h: Sized<M>, i: Count<N + 1>, j: Box<list<T>>) {}\n",
        // A value where a type goes.
        "fn value_for_type(a: Box<3>, b: Box<1 + 2>, c: Row<i64, 3>) {}\n",
        // A type where a value goes.
        "fn type_for_value(a: Sized<i64>, b: Sized<Side>, c: Count<list<i64>>) {}\n",
        // A constructor's arguments are no different.
        "const fn made() -> Box<i64> => Box<7>(value: 1)\n",
        // A name nothing binds may yet be a constant (UNIT-11).
        "fn open(a: Sized<Missing>) {}\n",
        // A type pack passes on types. One that may hold nothing is
        // given to no parameter for certain, and is left for the pass
        // that resolves it.
        "fn packs<...One{1}, ...Any>(a: Sized<...One>, b: Sized<...Any>) {}\n",
        // A pack of a known length keeps the place of what follows it.
        "struct Pair<T, const N: i64> { value: T }\n",
        "fn placed<...One{1}, ...Two{2}>(a: Pair<...One, i64>, b: Pair<...One, 3>, c: Row<...Two, 7>) {}\n",
        // Each type of a pack is given to a parameter of its own: as
        // many as the pack holds at least, and none when it may hold
        // nothing.
        "fn spans<...Two{2}, ...Some{2:3}, ...None{0}, ...Maybe{0:1}>(a: Pair<...Two>, b: Pair<...Some>,\n",
        "    c: Sized<...None, 3>, d: Sized<...Maybe>) {}\n",
        // A parameter settled as a type is a type in a body too.
        "const fn body<T>(value: T) -> i64 {\n    let sized: Sized<T> = make()\n    return 0\n}\n",
        // And so is a name `each ... in` binds (GEN-10).
        "fn every<...Ts>(values: ...Ts) requires each U in types(Ts) { Sized<U> is Sized<1> } {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:26 type/generic.argument_kind GEN-14",
            "m.hgl:9:37 type/generic.argument_kind GEN-14",
            "m.hgl:9:57 type/generic.argument_kind GEN-14",
            "m.hgl:10:28 type/generic.argument_kind GEN-14",
            "m.hgl:10:43 type/generic.argument_kind GEN-14",
            "m.hgl:10:59 type/generic.argument_kind GEN-14",
            "m.hgl:11:36 type/generic.argument_kind GEN-14",
            "m.hgl:12:18 name/name.unknown UNIT-10",
            "m.hgl:13:41 type/generic.argument_kind GEN-14",
            "m.hgl:15:49 type/generic.argument_kind GEN-14",
            "m.hgl:15:90 type/generic.argument_kind GEN-14",
            "m.hgl:16:73 type/generic.argument_kind GEN-14",
            "m.hgl:16:90 type/generic.argument_kind GEN-14",
            "m.hgl:19:22 type/generic.argument_kind GEN-14",
            "m.hgl:19:27 name/name.unknown UNIT-10",
            "m.hgl:22:69 type/generic.argument_kind GEN-14",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Box` takes a type for `T`, and `3` is a value",
            "`Box` takes a type for `T`, and `1 + 2` is a value",
            "`Row` takes a type for `Ts`, and `3` is a value",
            "`Sized` takes a value for `N`, and `i64` is a type",
            "`Sized` takes a value for `N`, and `Side` is a type",
            "`Count` takes a value for `N`, and `list<i64>` is a type",
            "`Box` takes a type for `T`, and `7` is a value",
            "nothing binds `Missing` here",
            "`Sized` takes a value for `N`, and `One` is a type",
            "`Pair` takes a value for `N`, and `i64` is a type",
            "`Row` takes a type for `Ts`, and `7` is a value",
            "`Pair` takes a value for `N`, and `Two` passes on types",
            "`Pair` takes a value for `N`, and `Some` passes on types",
            "`Sized` takes a value for `N`, and `T` is a type",
            "nothing binds `make` here",
            "`Sized` takes a value for `N`, and `U` is a type",
        ]
    );
    assert_eq!(
        kinds(&checked, "good"),
        ["T:type", "N:value i64", "M:value _"]
    );
    assert_eq!(checked.prelude_names("m"), ["Missing", "make", "types"]);
}

/// GEN-14, GEN-10: "An argument that names a type pack stands for as
/// many as that pack holds; where that is a range, the application
/// rejects only when no length in it fits." The argument after a
/// bounded pack is checked against the parameter kind when every
/// permitted length puts it in a slot of the other kind; where some
/// length fits it, the application is left for the pass that
/// resolves the pack.
#[test]
fn a_range_pack_checks_the_argument_after_it() {
    let checked = module(concat!(
        "struct Row<T, ...Ts> { first: T }\n",
        "struct Mixed<T, const N: i64, ...Ts> { first: T }\n",
        "struct TriV<const A: i64, const B: i64, const C: i64> { width: i64 }\n",
        // Every length puts 3 in the type pack Ts: rejected (#1044).
        "fn bad<...Us{1:2}>(row: Row<...Us, 3>) -> i64 => 1\n",
        // Length one puts 3 in the value parameter N: left for the
        // pass that resolves Us.
        "fn maybe<...Us{1:2}>(row: Mixed<...Us, 3>) -> i64 => 1\n",
        // A type where every length leaves a type slot.
        "fn typed<...Us{1:2}>(row: Row<...Us, i64>) -> i64 => 1\n",
        // A type where some length leaves a value slot.
        "fn type_maybe<...Us{1:2}>(row: Mixed<...Us, i64>) -> i64 => 1\n",
        // Every length puts the type in a value slot.
        "fn type_in_value<...Us{1:2}>(row: TriV<...Us, i64>) -> i64 => 1\n",
        // An unbounded pack: no length puts 3 in a value slot.
        "fn any_bad<...Any>(row: Row<...Any, 3>) -> i64 => 1\n",
        // A pack with a minimum and no maximum is no different.
        "fn min_bad<...Us{1:*}>(row: Row<...Us, 3>) -> i64 => 1\n",
        // No argument after the pack: nothing to check.
        "fn bare<...Us{1:2}>(row: Row<...Us>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:36 type/generic.argument_kind GEN-14",
            "m.hgl:9:43 type/generic.argument_kind GEN-14",
            "m.hgl:9:47 type/generic.argument_kind GEN-14",
            "m.hgl:10:37 type/generic.argument_kind GEN-14",
            "m.hgl:11:40 type/generic.argument_kind GEN-14",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Row` takes a type for `Ts`, and `3` is a value",
            "`TriV` takes a value for `A`, and `Us` is a type",
            "`TriV` takes a value for `B`, and `i64` is a type",
            "`Row` takes a type for `T`, and `3` is a value",
            "`Row` takes a type for `Ts`, and `3` is a value",
        ]
    );
}

/// GEN-14: a named constant is the same kind of argument as a literal.
/// UNIT-10: the first operand of built-in `list` is a written type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_named_constant_in_a_generic_type_slot_is_the_wrong_kind() {
    let declarations = concat!(
        "module probe.named_argument\n",
        "const limit: i64 = 2\n",
        "struct Box<T> { value: T }\n",
        "const fn count<T>(n: i64) -> list<T> => []\n",
    );
    for (source, expected) in [
        (
            "const fn f() -> i64 => Box<limit>(value: 7).value\n",
            "m.hgl:5:28 type/generic.argument_kind GEN-14",
        ),
        (
            "const fn f() -> i64 {\n    let b: Box<limit> = Box(value: 7)\n    return b.value\n}\n",
            "m.hgl:6:16 type/generic.argument_kind GEN-14",
        ),
        (
            "instantiate count<limit>\n",
            "m.hgl:5:19 type/generic.argument_kind GEN-14",
        ),
        (
            "const fn f() -> i64 {\n    let xs = count<limit>(3)\n    return 0\n}\n",
            "m.hgl:6:20 type/generic.argument_kind GEN-14",
        ),
        (
            "const fn f() -> i64 => Box<3>(value: 7).value\n",
            "m.hgl:5:28 type/generic.argument_kind GEN-14",
        ),
        (
            "const fn f() -> i64 {\n    let xs: list<limit> = []\n    return 0\n}\n",
            "m.hgl:6:18 type/type.not_a_type UNIT-10",
        ),
    ] {
        let checked = check(&[("m.hgl", &format!("{declarations}{source}"))]);
        assert!(checked.rejected, "{source}");
        assert_eq!(
            checked.summary().first().map(String::as_str),
            Some(expected),
            "{source}\n{}",
            checked.report
        );
    }
}

/// GEN-14, GEN-10: a named value given after a ranged pack is the wrong
/// kind if every length puts it in a type slot. If any length leaves a
/// value slot, the pack must be resolved before checking the kind.
#[test]
fn a_range_pack_reads_a_named_value_by_its_places() {
    let checked = module(concat!(
        "struct Row<T, ...Ts> { first: T }\n",
        "struct Mixed<T, const N: i64, ...Ts> { first: T }\n",
        "const THREE: i64 = 3\n",
        // A module constant where every length leaves a type slot.
        "fn bad_const<...Us{1:2}>(row: Row<...Us, THREE>) -> i64 => 1\n",
        // A generic value parameter there too.
        "fn bad_param<const N: i64, ...Us{1:2}>(row: Row<...Us, N>) -> i64 => 1\n",
        // Where a length leaves a value slot, each stays a value.
        "fn maybe_const<...Us{1:2}>(row: Mixed<...Us, THREE>) -> i64 => 1\n",
        "fn maybe_param<const N: i64, ...Us{1:2}>(row: Mixed<...Us, N>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:42 type/generic.argument_kind GEN-14",
            "m.hgl:6:56 type/generic.argument_kind GEN-14",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Row` takes a type for `Ts`, and `THREE` is a value",
            "`Row` takes a type for `Ts`, and `N` is a value",
        ]
    );
}

/// GEN-13b, GEN-7a: a value parameter written without a type is of the
/// type its `requires` states, and each use of it is checked where it is
/// declared (EXPR-5). Under a membership every listed type fits the place
/// (GEN-3b, GEN-7d).
#[test]
fn a_value_parameter_has_the_type_its_requirement_states() {
    let checked = module(concat!(
        "const fn whole<N>() -> i64 requires type(N) == f64 => N\n",
        "const fn bound<N>() -> i64 requires type(N) == str {\n    let y: i64 = N\n    return y\n}\n",
        "fn sent<N>(b: bool) -> i64 requires type(N) == f64 { when modified(b) { return N } }\n",
        "const fn several<N>() -> i64 requires type(N) in {i64, str} => N\n",
        "const fn takes(v: str) -> i64 => 1\n",
        "const fn passes<N>() -> i64 requires type(N) == i64 => takes(N)\n",
        "struct S<N> requires type(N) == str { v: i64 = N }\n",
        "const fn plus<N>() -> i64 requires type(N) == i64 => N + 1\n",
        "const fn used() -> i64 => plus<3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:55 type/type.mismatch EXPR-5",
            "m.hgl:4:18 type/type.mismatch EXPR-5",
            "m.hgl:7:80 type/type.mismatch EXPR-5",
            "m.hgl:8:64 type/type.mismatch EXPR-5",
            "m.hgl:10:62 type/type.mismatch EXPR-5",
            "m.hgl:11:48 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-7 (D1): where nothing says the type or the kind of a
/// parameter, the body that reads it as a value is judged where it is
/// declared: it is of no type a place asks for, as `a` of an
/// unconstrained `a: T` is not.
#[test]
fn a_parameter_nothing_types_is_judged_where_it_is_declared() {
    let checked = module(concat!(
        "const fn takes(v: str) -> i64 => 1\n",
        "const fn pass<T>(v: T) -> i64 => 1\n",
        "const fn plain<X>() -> i64 => X\n",
        "const fn bound<X>() -> i64 {\n    let y: i64 = X\n    return y\n}\n",
        "const fn later<X>() -> i64 {\n    let y = X\n    return y\n}\n",
        "const fn sent<X>() -> i64 => takes(X)\n",
        "const fn plus<X>() -> i64 => X + 1\n",
        "const fn free<X>() -> i64 => 1\n",
        "const fn passed<X>() -> i64 => pass(X)\n",
        "const fn used() -> i64 => plain<3>() + plain<\"a\">() + plain<i64>()\n",
        "const fn good() -> i64 => free<3>() + free<i64>() + passed<3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:31 type/type.mismatch EXPR-5",
            "m.hgl:6:18 type/type.mismatch EXPR-5",
            "m.hgl:11:12 type/type.mismatch EXPR-5",
            "m.hgl:13:36 type/type.mismatch EXPR-5",
            "m.hgl:14:32 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-7a: a default says that a parameter is a value and not
/// what it is a value of, so the body is still judged where it is declared.
/// What another place in the signature says of it is no such default.
#[test]
fn a_parameter_only_a_default_reads_is_judged_where_it_is_declared() {
    let checked = module(concat!(
        "const fn text<X>(d: i64 = X) -> str => X\n",
        "const fn unread<X>(d: i64 = X) -> i64 => d\n",
        "const fn sized<N>(v: list<i64, N>, d: i64 = N) -> i64 => N + d\n",
        "const fn extent<N>(v: list<i64, N + 1>, d: i64 = N) -> i64 => N + d\n",
        "const fn stated<N>(d: i64 = N) -> i64 requires type(N) == i64 => N\n",
        "const fn compared<N>(d: i64 = N) -> i64 requires N == 3 => N\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:40 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
}

/// GEN-7d, GEN-3b: a binding inferred from a parameter whose `requires`
/// lists its types is of each of them, as the parameter is.
#[test]
fn a_binding_of_a_listed_parameter_keeps_its_types() {
    let checked = module(concat!(
        "const fn one<N>() -> i64 requires type(N) in {i64, str} {\n    let y = N\n    return y\n}\n",
        "const fn two<N>() -> i64 requires type(N) in {i64, str} {\n    let y = N\n    let z = y\n    return z\n}\n",
        "const fn boxed<N>() -> any requires type(N) in {i64, str} {\n    let y = N\n    return y\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:12 type/type.mismatch EXPR-5",
            "m.hgl:9:12 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13b, EXPR-5: a list, a tuple and a `Type` given for a parameter
/// nothing types keep their types where a default reads it. A list is one of
/// its length where the place asks for that (TYPE-10).
#[test]
fn an_untyped_parameter_keeps_the_type_of_an_aggregate() {
    let checked = module(concat!(
        "const XS: list<i64> = [1, 2]\n",
        "const fn left<N>(d: i64 = N) -> i64 => d\n",
        "const fn list_of<N>(d: list<i64> = N) -> i64 => 1\n",
        "const fn one<N>(d: list<i64, 1> = N) -> i64 => 1\n",
        "const fn pair<N>(d: tuple<i64, str> = N) -> i64 => 1\n",
        "const fn b1() -> i64 => left<[1]>()\n",
        "const fn b2() -> i64 => left<(1, 2)>()\n",
        "const fn b3() -> i64 => left<type(1)>()\n",
        "const fn b4() -> i64 => left<XS>()\n",
        "const fn b5() -> i64 => one<[1, 2]>()\n",
        "const fn good() -> i64 => list_of<[1]>() + list_of<XS>() + one<[1]>() + pair<(1, \"a\")>()\n",
        "const fn given() -> i64 => left<[1]>(2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:25 type/type.mismatch EXPR-5",
            "m.hgl:8:25 type/type.mismatch EXPR-5",
            "m.hgl:9:25 type/type.mismatch EXPR-5",
            "m.hgl:10:25 type/type.mismatch EXPR-5",
            "m.hgl:11:25 type/type.mismatch TYPE-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-7: a declaration that hands the parameter on to a `v: T`
/// is accepted, and reads it as a value: a type given for it rejects at
/// the call.
#[test]
fn a_type_given_where_an_accepted_body_reads_a_value_is_rejected_at_the_call() {
    let checked = module(concat!(
        "const fn pass<T>(v: T) -> i64 => 1\n",
        "const fn passed<X>() -> i64 => pass(X)\n",
        "const fn value() -> i64 => passed<3>() + passed<\"a\">()\n",
        "const fn kind() -> i64 => passed<i64>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:27 type/type.mismatch GEN-13"],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-7: a default is no body. One that reads a parameter
/// nothing types is judged at the call that takes it, with the type of
/// the constant the call gives.
#[test]
fn a_default_that_reads_an_untyped_parameter_is_judged_at_the_call() {
    let checked = module(concat!(
        "const fn left<N>(d: i64 = N) -> i64 => d\n",
        "struct Held<N> { v: i64 = N }\n",
        "const fn omitted() -> i64 => left<1.5>()\n",
        "const fn kind() -> i64 => left<\"a\">()\n",
        "const fn taken() -> i64 => left<4>() + Held<4>().v\n",
        "const fn given() -> i64 => left<\"a\">(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:30 type/type.mismatch EXPR-5",
            "m.hgl:5:27 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-1c, GEN-2e: the first field declared decides a parameter,
/// whichever is written first, and a later one of an abstract parent
/// widens it, as for a call (GEN-2b). Arguments that are written, or that
/// the place gives, are not widened (#2384).
#[test]
fn a_constructors_fields_decide_a_parameter_as_a_calls_arguments_do() {
    let declarations = concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { r: f64 }\n",
        "struct Square : Shape { s: f64 }\n",
        "struct Pair<T> {\n    first: T\n    second: T\n}\n",
        "struct Three<T> {\n    a: T\n    b: T\n    c: T\n}\n",
        "struct Listed<T> {\n    items: list<T>\n    item: T\n}\n",
    );
    let mut source = declarations.to_owned();
    for (phase, prefix) in [("const fn", "value"), ("fn", "graph")] {
        for (case, made, result) in [
            ("widen", "Pair(first: round, second: shape)", "Pair<Shape>"),
            (
                "reversed",
                "Pair(second: shape, first: round)",
                "Pair<Shape>",
            ),
            (
                "parent_first",
                "Pair(first: shape, second: round)",
                "Pair<Shape>",
            ),
            (
                "third",
                "Three(a: round, b: round, c: shape)",
                "Three<Shape>",
            ),
            (
                "literals_reversed",
                "Pair(second: 1, first: 2.0)",
                "Pair<f64>",
            ),
            ("literals", "Pair(first: 2.0, second: 1)", "Pair<f64>"),
            ("variable", "Pair(second: 1, first: real)", "Pair<f64>"),
            ("list", "Listed(item: 1, items: [2.0])", "Listed<f64>"),
        ] {
            // Keep the row visible in diagnostics on both the binding and the return.
            let row = format!("{prefix}_{case}");
            source.push_str(&format!(
                "{phase} made_{row}(round: Round, shape: Shape, real: f64) -> {result} {{\n    \
                 let pair_{row} = {made}\n    return pair_{row}\n}}\n"
            ));
        }
    }
    let checked = module(&source);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    for made in [
        "Pair(second: 2.0, first: 1)",
        "Pair(first: round, second: square)",
        "Pair<Round>(first: round, second: shape)",
    ] {
        let checked = module(&format!(
            "{declarations}const fn uses(round: Round, square: Square, shape: Shape) {{\n    \
             let made = {made}\n}}\n"
        ));
        assert!(
            checked.findings.len() == 1 && checked.findings[0].code == "type/type.mismatch",
            "{made}: {}",
            checked.report
        );
    }
    let checked = module(&format!(
        "{declarations}const fn uses(round: Round, shape: Shape) {{\n    \
         let made: Pair<Round> = Pair(first: round, second: shape)\n}}\n"
    ));
    assert!(
        checked.findings.len() == 1 && checked.findings[0].code == "type/type.mismatch",
        "{}",
        checked.report
    );
}

/// GEN-2e, condition 1: a field that does not widen what an earlier one
/// decided is read as that struct: a constructor or a call takes its
/// generic arguments from it, and it is reported once.
#[test]
fn a_field_takes_the_struct_an_earlier_field_decided() {
    let declarations = concat!(
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { r: f64 }\n",
        "struct Box<T> { value: T }\n",
        "struct Pair<T> {\n    first: T\n    second: T\n}\n",
        "const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n",
    );
    for (held, given, rejected) in [
        ("f64", "Box(value: 1)", None),
        ("f64", "make(1)", None),
        ("f64", "{value: 1}", None),
        ("f64", "{\n        Box(value: 1)\n    }", None),
        ("i64?", "Box(value: null)", None),
        ("list<i64>", "Box(value: [])", None),
        ("Shape", "Box(value: round)", None),
        ("f64", "Box(value: \"a\")", Some("type/type.mismatch")),
        ("f64", "other", Some("type/type.mismatch")),
        ("f64", "missing(1)", Some("name/name.unknown")),
    ] {
        let checked = module(&format!(
            "{declarations}const fn uses(p: Box<{held}>, other: Box<str>, round: Round) {{\n    \
             let made = Pair(first: p, second: {given})\n}}\n"
        ));
        let codes: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        let expected: Vec<&str> = rejected.into_iter().collect();
        assert_eq!(codes, expected, "{held} {given}: {}", checked.report);
    }
}

/// GEN-2b.6–7, TYPE-3, TYPE-10: widening T still checks each whole list.
#[test]
fn a_nested_parent_can_widen_an_argument_binding() {
    let declarations = "abstract struct Shape { id: i64 }
struct Round : Shape { r: f64 }
const fn pick<T>(one: T, many: list<T>) -> i64 => 1
const fn pair<T>(a: list<T>, b: list<T>) -> i64 => 1
const fn first<T>(one: T, many: list<T>) -> T => one
";
    for (call, result, fits) in [
        ("pick(x, xs)", "i64", true),
        ("pick<Round>(x, xs)", "i64", false),
        ("first(x, xs)", "Round", false),
        ("pair(rs, xs)", "i64", false),
        ("pair(xs, rs)", "i64", false),
    ] {
        let checked = module(&format!(
            "{declarations}const fn use_it(x: Round, xs: list<Shape>, rs: list<Round>) -> {result} => {call}\n"
        ));
        if fits {
            assert_eq!(checked.summary(), NONE, "{call}: {}", checked.report);
        } else {
            assert!(
                checked.report.contains("type.mismatch"),
                "{call}: {}",
                checked.report
            );
        }
    }
}

/// CTRL-5, CTRL-10, GEN-2d, TYPE-10: only a branch giving a value decides N.
#[test]
fn written_sizes_follow_the_surviving_branch() {
    for branches in [
        "{ return 0 } else { [1, 2] }",
        "{ [1, 2] } else { return 0 }",
        "{ return 0\n [1] } else { [1, 2] }",
    ] {
        let checked = module(&format!(
            "const fn width<const N: i64 = 3>(xs: list<i64, N>) -> i64 => N\n\
             const fn f(c: bool) -> i64 => width(if c {branches})\n"
        ));
        assert_eq!(checked.summary(), NONE, "{branches}: {}", checked.report);
    }
}

/// CTRL-10, EXPR-9, TYPE-10, GEN-2d: a written row supplies the count.
/// Every row must then fit, including those reached on another path.
#[test]
fn written_sizes_inside_conditional_rows() {
    for (rows, fits) in [
        ("[if c { [1, 2] } else { [3, 4] }]", true),
        ("[if c { [1, 2] } else { [3] }]", false),
        ("[if c { [1, 2] } else { [3, 4] }, [5]]", false),
        ("[xs]", false),
    ] {
        let checked = module(&format!(
            "const fn cols<const N: i64 = 3>(rows: list<list<i64, N>>) -> i64 => N\n\
             const fn f(c: bool, xs: list<i64>) -> i64 => cols({rows})\n"
        ));
        if fits {
            assert_eq!(checked.summary(), NONE, "{rows}: {}", checked.report);
        } else {
            assert!(
                checked.report.contains("type.mismatch"),
                "{rows}: {}",
                checked.report
            );
        }
    }
}

/// ERR-2, CTRL-10, TYPE-10: the place gives `ok` and `err` their result type
/// through a branch, a block and a tuple as it does directly, so the payload
/// keeps its fixed size. GEN-2b: another argument can decide the parameter.
#[test]
fn a_tagged_fixed_list_keeps_its_size_at_every_tail() {
    let mut wrong = Vec::new();
    for call in [
        "tags<i64>(ok(ys))",
        "tags<i64>(if c { ok(ys) } else { ok(ys) })",
        "tags<i64>({ let k = 1\n ok(ys) })",
        "tags<i64>(if c { ok(ys) } else { { let k = 1\n ok(ys) } })",
        "fails<i64>(if c { err(ys) } else { err(ys) })",
        "pairs<i64>((ok(ys), 1))",
        "pairs<i64>((if c { ok(ys) } else { ok(ys) }, 1))",
        "beside(1, ok(ys))",
        "beside(1, if c { ok(ys) } else { ok(ys) })",
        "beside(1, { let k = 1\n ok(ys) })",
    ] {
        let checked = module(&format!(
            "operator tags<T>(v: result<list<T, 2>, error>) -> i64\n\
             impl const fn tags<T>(v: result<list<T, 2>, error>) -> i64 => 1\n\
             operator fails<T>(v: result<bool, list<T, 2>>) -> i64\n\
             impl const fn fails<T>(v: result<bool, list<T, 2>>) -> i64 => 1\n\
             operator pairs<T>(v: tuple<result<list<T, 2>, error>, i64>) -> i64\n\
             impl const fn pairs<T>(v: tuple<result<list<T, 2>, error>, i64>) -> i64 => 1\n\
             operator beside<U>(u: U, v: result<list<i64, 2>, error>) -> i64\n\
             impl const fn beside<U>(u: U, v: result<list<i64, 2>, error>) -> i64 => 1\n\
             const fn uses(c: bool, ys: list<i64, 2>) -> i64 => {call}\n"
        ));
        if !checked.summary().is_empty() {
            wrong.push(format!("{call}: {}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
