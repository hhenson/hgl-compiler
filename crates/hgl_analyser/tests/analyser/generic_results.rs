//! Generic arguments of store reads and the form selected by their
//! use (GEN-2, GEN-8, ERR-15, CAP-6).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, locals, module};
use hgl_analyser::Argument;
use hgl_analyser::hir::{Body, Callee, Expr, ExprKind, walk_statements};

/// No findings.
const NONE: [&str; 0] = [];

/// Each call in `body`, in the order the calls are met: the function or
/// the candidate called, by its name, with its generic arguments in
/// angle brackets and the type of the call after a colon. A call with no
/// callee selected is `none`.
fn called(checked: &Checked, body: &Body) -> Vec<String> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return;
        };
        let (module, declaration, generics) = match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                generics,
                ..
            } => (*module, *declaration, generics),
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => {
                found.push("none".to_string());
                return;
            }
        };
        let given: Vec<String> = generics
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty) => ty.to_string(),
                Argument::Constant(constant) => constant.text.clone(),
                Argument::NoResult => "none".to_string(),
            })
            .collect();
        found.push(format!(
            "{}<{}>: {}",
            checked.program.modules[module].declarations[declaration].name,
            given.join(", "),
            value.ty
        ));
    });
    found
}

/// CAP-6 and ERR-15: store reads give a result. For an explicit nullable
/// V (GEN-8), the call still gives `result<V, error>`, and a place of
/// type V takes the success's value. A later read of that nullable
/// value as a plain value checks presence (ERR-12).
#[test]
fn a_store_read_with_a_nullable_type_argument_gives_a_result() {
    let checked = module(concat!(
        "fn hooked(value: i64?) -> i64 {\n",
        "    inject global_state\n",
        "    when {\n",
        "        put(global_state, \"k\", value)\n",
        "        let other = get<i64?>(global_state, \"k\")\n",
        "        let whole = get<list<i64>?>(global_state, \"whole\")\n",
        "        let listed = get<list<i64?>>(global_state, \"listed\")\n",
        "        let paired = get<tuple<i64?, str>>(global_state, \"paired\")\n",
        "        let maybe: i64? = other\n",
        "        let plain: i64 = maybe\n",
        "        return plain\n",
        "    }\n",
        "}\n",
        "const fn valued(store: GlobalState) -> i64 {\n",
        "    let other: i64? = get<i64?>(store, \"k\")\n",
        "    if other == null { return 0 }\n",
        "    return other\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "hooked")[2..6],
        [
            "other: result<i64?, error>",
            "whole: result<list<i64>?, error>",
            "listed: result<list<i64?>, error>",
            "paired: result<tuple<i64?, str>, error>",
        ]
    );
    assert_eq!(
        called(&checked, body(&checked, "hooked")),
        [
            "put<i64?>: _",
            "get<i64?>: result<i64?, error>",
            "get<list<i64>?>: result<list<i64>?, error>",
            "get<list<i64?>>: result<list<i64?>, error>",
            "get<tuple<i64?, str>>: result<tuple<i64?, str>, error>",
        ]
    );
    assert_eq!(locals(&checked, "valued")[1], "other: i64?");
    assert_eq!(
        called(&checked, body(&checked, "valued"))[0],
        "get<i64?>: result<i64?, error>"
    );
}

/// GEN-8: "the generic arguments the call writes are the operator's"
/// (`convert<f64>(count)` "supplies T"), and GEN-2: "What the call
/// writes ... is not widened". So a program's operator whose generic
/// candidate's result is its type parameter is given the nullable type
/// the call writes, as core's `get` is (CAP-6), and so is a `const fn`.
/// ERR-12 as above.
#[test]
fn a_nullable_type_written_for_a_result_that_is_a_type_parameter_is_taken_whole() {
    let checked = module(concat!(
        "const fn made<V>(store: GlobalState) -> V => get(store, \"k\")\n",
        "operator fetch<V, S>(store: S) -> V\n",
        "impl const fn fetch<V>(store: GlobalState) -> V => get(store, \"k\")\n",
        "const fn uses(store: GlobalState) -> i64 {\n",
        "    let made_written = made<i64?>(store)\n",
        "    let fetched_written = fetch<i64?>(store)\n",
        "    let plain: i64 = fetched_written\n",
        "    return plain\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "uses")[1..3],
        ["made_written: i64?", "fetched_written: i64?"]
    );
    assert_eq!(
        called(&checked, body(&checked, "uses")),
        ["made<i64?>: i64?", "fetch<i64?>: i64?"]
    );
}

/// GEN-2, GEN-7, GEN-8: a `const` key has the body read again in each
/// instance, which keeps what the declared body settled: the place `V` is
/// what the result is, though it reads `i64?` there.
#[test]
fn an_instance_read_again_keeps_the_result_its_declaration_settled() {
    let checked = module(concat!(
        "use core as c\n",
        "struct Box<V> { v: V }\n",
        "const fn id<V>(x: V) -> V => x\n",
        "const fn made<V>(store: GlobalState, const key: str) -> V => get(store, key)\n",
        "const fn relayed<V>(store: GlobalState, const key: str) -> V => made(store, key)\n",
        "const fn bound<V>(store: GlobalState, const key: str) -> V {\n",
        "    var x: V = get(store, key)\n",
        "    x = made(store, key)\n",
        "    return x\n",
        "}\n",
        "const fn listed<V>(store: GlobalState, const key: str) -> list<V> => [get(store, key), made(store, key)]\n",
        "const fn boxed<V>(store: GlobalState, const key: str) -> Box<V> => Box<V>(v: made(store, key))\n",
        "const fn given<V>(store: GlobalState, const key: str) -> V => id<V>(get(store, key))\n",
        "const fn qualified<V>(store: GlobalState, const key: str) -> V => c::get(store, key)\n",
        "const fn grouped<V>(store: GlobalState, const key: str) -> V => (c::get(store, key))\n",
        "const fn checked<V>(store: GlobalState, const key: str) -> i64\n",
        "    expect {\n",
        "        let read: V = c::get(store, key)\n",
        "        true\n",
        "    } raises \"numeric.out_of_range\"\n",
        "    => 1\n",
        "const fn uses(store: GlobalState) -> i64? {\n",
        "    let made_written = made<i64?>(store, \"k\")\n",
        "    let relayed_written = relayed<i64?>(store, \"k\")\n",
        "    let bound_written = bound<i64?>(store, \"k\")\n",
        "    let listed_written = listed<i64?>(store, \"k\")\n",
        "    let boxed_written = boxed<i64?>(store, \"k\")\n",
        "    let given_written = given<i64?>(store, \"k\")\n",
        "    let qualified_written = qualified<i64?>(store, \"k\")\n",
        "    let grouped_written = grouped<i64?>(store, \"k\")\n",
        "    let checked_written = checked<i64?>(store, \"k\")\n",
        "    return made_written\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        locals(&checked, "uses")[1..],
        [
            "made_written: i64?",
            "relayed_written: i64?",
            "bound_written: i64?",
            "listed_written: list<i64?>",
            "boxed_written: Box<i64?>",
            "given_written: i64?",
            "qualified_written: i64?",
            "grouped_written: i64?",
            "checked_written: i64",
        ]
    );
}

/// GEN-2, GEN-8 and CAP-6: a nullable place leaves the store's value
/// type open when the call writes no type.
#[test]
fn a_nullable_store_read_requires_a_written_value_type() {
    let checked = module(concat!(
        "fn hooked(value: i64?) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        put(global_state, \"k\", value)\n",
        "        let saved: i64? = get(global_state, \"k\")\n",
        "        return saved\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:27 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("write the type argument, `get<i64?>(...)` or `get<i64>(...)`"),
        "{}",
        checked.report
    );
}

/// TIME-12 and CAP-6: the written read type is the key's type even
/// where the read itself is used as a nullable value.
#[test]
fn an_explicit_store_read_checks_the_type_of_the_key() {
    let checked = module(concat!(
        "fn hooked(value: i64?) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        put(global_state, \"k\", value)\n",
        "        let saved: i64? = get<i64>(global_state, \"k\")\n",
        "        return saved\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:27 injectable/store.key_type TIME-12"],
        "{}",
        checked.report
    );
}

/// GEN-2 and GEN-8: a local, return or argument's nullable type leaves
/// the bare result type open where the call's arguments say nothing.
#[test]
fn a_nullable_place_alone_does_not_decide_a_bare_result_type() {
    let checked = module(concat!(
        "const fn choose<T>() -> T {\n",
        "    let values: list<T> = []\n",
        "    return values[0]\n",
        "}\n",
        "const fn into_local<T>() -> T? {\n",
        "    let item: T? = choose()\n",
        "    return item\n",
        "}\n",
        "const fn into_return() -> i64? { return choose() }\n",
        "const fn take_optional(value: i64?) -> i64? => value\n",
        "const fn into_argument() -> i64? => take_optional(choose())\n",
        "const fn plain() -> i64 => choose()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:20 type/generic.unresolved GEN-8",
            "m.hgl:10:41 type/generic.unresolved GEN-8",
            "m.hgl:12:51 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        called(&checked, body(&checked, "plain")),
        ["choose<i64>: i64"]
    );
}

/// GEN-5: an invalid input still leaves no candidate to select, even
/// with the result type supplied by a plain place.
#[test]
fn a_nullable_store_read_with_an_invalid_key_has_no_candidate() {
    let checked = module("const fn read(store: GlobalState) -> i64? => get(store, 1)\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:46 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-8 and TIME-7: a node's nullable result supplies the
/// same whole-value place, including the value of a block or branch.
#[test]
fn a_nullable_publication_checks_an_unresolved_store_read() {
    let checked = module(concat!(
        "const fn save(store: GlobalState, const key: str, value: i64) -> i64 {\n",
        "    put(store, key, value)\n",
        "    return value\n",
        "}\n",
        "fn absent(value: i64) -> i64? {\n",
        "    inject global_state\n",
        "    when { return get(global_state, \"absent\") }\n",
        "}\n",
        "fn visible(value: i64) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        put(global_state, \"visible\", value)\n",
        "        return get(global_state, \"visible\")\n",
        "    }\n",
        "}\n",
        "fn hidden(value: i64) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        let saved = save(global_state, \"hidden\", value)\n",
        "        return (get(global_state, \"hidden\"))\n",
        "    }\n",
        "}\n",
        "fn nested(value: i64) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        return { if value > 0 { get(global_state, \"branch\") } else { null } }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:19 type/generic.unresolved GEN-8",
            "m.hgl:14:16 type/generic.unresolved GEN-8",
            "m.hgl:21:17 type/generic.unresolved GEN-8",
            "m.hgl:27:33 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// TIME-7 and TYPE-16: a call whose declared result is a delta can
/// still infer its parameter from a nullable result's delta place.
#[test]
fn a_nullable_publication_can_infer_the_type_of_a_delta() {
    let checked = module(concat!(
        "const fn changed<V>() -> delta<V?> => delta<V?>()\n",
        "fn changed_node(value: i64) -> i64? {\n",
        "    when { return changed() }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        called(&checked, body(&checked, "changed_node")),
        ["changed<i64>: delta<i64?>"]
    );
}

/// Ordinary calls of a generic function whose result is its type
/// parameter, in a nullable place, with arguments that say the parameter
/// is not nullable: a binding, a function's result and a parameter, and
/// a function under `requires T in {i64, f64}` (GEN-2, GEN-3, TYPE-14).
#[test]
fn a_nullable_place_accepts_a_result_its_arguments_say_is_not_nullable() {
    let checked = module(concat!(
        "const fn first<T>(values: list<T>) -> T => values[0]\n",
        "const fn larger<T>(a: T, b: T) -> T\n",
        "    requires T in {i64, f64} {\n",
        "    if a < b { return b }\n",
        "    return a\n",
        "}\n",
        "const fn into_let(xs: list<i64>) -> i64 {\n",
        "    let head: i64? = first(xs)\n",
        "    if head == null { return 0 }\n",
        "    return head\n",
        "}\n",
        "const fn into_return(xs: list<i64>) -> i64? => first(xs)\n",
        "const fn into_return_member(a: i64, b: i64) -> i64? => larger(a, b)\n",
        "const fn takes(value: i64?) -> bool => value == null\n",
        "const fn into_argument(xs: list<i64>) -> bool => takes(first(xs))\n",
        "const fn written(xs: list<i64>) -> i64? => first<i64>(xs)\n",
        "const fn repeat<T>(n: i64) -> list<T> => []\n",
        "const fn listed() -> list<str>? => repeat(3)\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-7 and TST-5: assignment, yield and trace cells use the
/// nullable publication type before considering its delta.
#[test]
fn nullable_publications_do_not_infer_a_bare_success() {
    let checked = module(concat!(
        "const fn choose<T>() -> T {\n",
        "    let empty: list<T> = []\n",
        "    return empty[0]\n",
        "}\n",
        "const fn fetch<T>(value: i64) -> result<T, error> =>\n",
        "    err(error(message: \"none\", code: \"sample.none\"))\n",
        "operator get_value<O>(value: i64) -> O\n",
        "impl const fn get_value<T>(value: i64) -> result<T, error> => fetch<T>(value)\n",
        "fn assigned(value: i64) -> i64? {\n",
        "    inject out\n",
        "    when { out = choose() }\n",
        "}\n",
        "fn yielded(const values: list<i64>) -> i64? {\n",
        "    for value in values { yield 1us: fetch(value) }\n",
        "}\n",
        "fn selected(value: i64) -> i64? {\n",
        "    when { return get_value(value) }\n",
        "}\n",
        "fn relay(value: i64?) -> i64? => value\n",
        "test a { assert eval relay(value: [null]) == [choose()] }\n",
        "test b { assert eval relay(value: [null]) == [fetch(1)] }\n",
        "errors { \"sample.none\" }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:18 type/generic.unresolved GEN-8",
            "m.hgl:15:38 type/generic.unresolved GEN-8",
            "m.hgl:18:19 type/generic.unresolved GEN-8",
            "m.hgl:21:47 type/generic.unresolved GEN-8",
            "m.hgl:22:47 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5: a candidate needing the contextual success still counts
/// when the call is ambiguous, with either concrete result shape.
#[test]
fn a_bare_fallible_candidate_does_not_hide_an_ambiguity() {
    for (concrete, condition) in [("i64?", ""), ("i64", ""), ("i64?", " requires T == i64")] {
        let source = format!(
            "operator convert_value<O>(value: i64) -> O\n\
             impl const fn convert_value<T>(value: i64) -> result<T, error>{condition} =>\n\
                 err(error(message: \"none\", code: \"sample.none\"))\n\
             impl const fn convert_value(value: i64) -> {concrete} => value\n\
             const fn read() -> i64? => convert_value(1)\n\
             errors {{ \"sample.none\" }}\n"
        );
        let checked = module(&source);
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:28 operator/operator.ambiguous GEN-5"],
            "{}",
            checked.report
        );
    }
}

/// GEN-2 and GEN-3: an equality can decide the bare result of a
/// candidate read into a nullable place.
#[test]
fn an_equality_can_resolve_a_fallible_candidates_bare_result() {
    let checked = module(concat!(
        "operator convert_value<O>(value: i64) -> O\n",
        "impl const fn convert_value<T>(value: i64) -> result<T, error> requires T == i64 =>\n",
        "    err(error(message: \"none\", code: \"sample.none\"))\n",
        "const fn read() -> i64? => convert_value(1)\n",
        "const fn written() -> i64? => convert_value<i64>(1)\n",
        "errors { \"sample.none\" }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        called(&checked, body(&checked, "read")),
        ["convert_value<i64>: result<i64, error>"]
    );
}

/// GEN-2, proposed: a membership in several types permits them and
/// supplies no single type for a bare result in a nullable place.
#[test]
fn a_type_membership_leaves_a_nullable_bare_result_unresolved() {
    let checked = module(concat!(
        "operator convert_value<O>(value: i64) -> O\n",
        "impl const fn convert_value<T>(value: i64) -> result<T, error> requires T in {i64, f64} =>\n",
        "    err(error(message: \"none\", code: \"sample.none\"))\n",
        "const fn read() -> i64? => convert_value(1)\n",
        "const fn written() -> i64? => convert_value<i64>(1)\n",
        "errors { \"sample.none\" }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:28 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

/// CAP-6 and FN-16: the ordinary faults remain primary when a nullable
/// store read would also have a bare result to resolve.
#[test]
fn a_nullable_store_read_preserves_the_calls_own_diagnostic() {
    let checked = module(concat!(
        "const fn from_runtime_key(store: GlobalState, key: str) -> i64? => get(store, key)\n",
        "const fn from_reserved_key(store: GlobalState) -> i64? => get(store, \"run.output\")\n",
        "fn from_ref_result(value: i64) -> ref i64? {\n",
        "    inject global_state\n",
        "    when { return get(global_state, \"absent\") }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:79 type/argument.constant FN-1",
            "m.hgl:3:70 injectable/store.reserved_key TIME-12",
            "m.hgl:6:19 type/type.mismatch FN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8: the diagnostic's type argument occupies the same position
/// as the one that checks successfully in the public operator.
#[test]
fn a_nullable_operator_result_names_its_public_type_argument() {
    let checked = module(concat!(
        "operator pick_from<K, O>(key: K) -> O\n",
        "impl const fn pick_from<T>(key: str) -> T {\n",
        "    let empty: list<T> = []\n",
        "    return empty[0]\n",
        "}\n",
        "const fn unresolved() -> i64? => pick_from(\"a\")\n",
        "const fn written() -> i64? => pick_from<str, i64?>(\"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:34 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("leaves `O` unresolved"),
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("`pick_from<str, i64?>(...)`"),
        "{}",
        checked.report
    );
}

/// ERR-9: a rejected nullable bare success does not cascade into a
/// mismatch, while a known incompatible success still reports one.
#[test]
fn an_unresolved_fallible_call_does_not_cascade_into_a_type_mismatch() {
    let checked = module(concat!(
        "const fn fetch<T>(store: GlobalState, const key: str) -> result<T, error> =>\n",
        "    get<T>(store, key)\n",
        "fn read(value: i64) -> i64? {\n",
        "    inject global_state\n",
        "    when {\n",
        "        let saved: i64? = fetch(global_state, \"absent\")\n",
        "        return saved\n",
        "    }\n",
        "}\n",
        "const fn incompatible(store: GlobalState) -> i64? {\n",
        "    let saved: i64? = fetch<str>(store, \"a\")\n",
        "    return saved\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:27 type/generic.unresolved GEN-8",
            "m.hgl:12:23 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2 and TIME-7: a symbol's fallible bare result is unresolved in a
/// nullable value, whether bound locally or published as a node result.
#[test]
fn a_symbol_rejects_an_unresolved_bare_result_in_a_nullable_place() {
    let checked = module(concat!(
        "struct Room { size: i64 }\n",
        "impl const fn add_<T>(room: Room, label: str) -> result<T, error> =>\n",
        "    err(error(message: \"none\", code: \"sample.none\"))\n",
        "const fn local(value: i64) -> i64? {\n",
        "    let saved: i64? = Room(size: value) + \"a\"\n",
        "    return saved\n",
        "}\n",
        "fn returned(value: i64) -> i64? {\n",
        "    when { return Room(size: value) + \"a\" }\n",
        "}\n",
        "fn assigned(value: i64) -> i64? {\n",
        "    inject out\n",
        "    when { out = Room(size: value) + \"a\" }\n",
        "}\n",
        "errors { \"sample.none\" }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:41 type/generic.unresolved GEN-8",
            "m.hgl:10:37 type/generic.unresolved GEN-8",
            "m.hgl:14:36 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-5, FN-17: a call of a callback parameter whose result is a
/// generic is no nested operator call; it stays as an operator's argument.
#[test]
fn a_callback_call_is_not_read_as_a_nested_operator_result() {
    let checked = module(concat!(
        "const fn shown<R, ...Ps, ...As>(\n",
        "    f: const fn(...{Ps}) -> R, args: ...{As for f},\n",
        ") -> str => format(\"{}\", f(...args))\n",
        "const fn plain(x: i64) -> i64 => x\n",
        "const fn uses() -> str => shown(plain, 1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2 and GEN-5: a call's result is read from the type its place
/// expects before its arguments; a fixed input of a candidate is such a
/// place for a nested call.
#[test]
fn a_fixed_candidate_input_reaches_a_nested_operator_result() {
    let checked = module(concat!(
        "operator chosen<R>() -> R\n",
        "impl const fn chosen() -> i64 => 7\n",
        "impl const fn chosen() -> f64 => 8.0\n",
        "operator receive<T>(x: T) -> i64\n",
        "impl const fn receive(x: i64) -> i64 => x + 2\n",
        "const fn wrapper() -> i64 => receive(chosen())\n",
        // The public operator declares the input itself.
        "operator direct(x: i64) -> i64\n",
        "impl const fn direct(x: i64) -> i64 => x + 2\n",
        "const fn declared() -> i64 => direct(direct(chosen()))\n",
        // Two inputs, or none the result fits: GEN-5 rejects.
        "operator either<T>(x: T) -> i64\n",
        "impl const fn either(x: i64) -> i64 => x\n",
        "impl const fn either(x: f64) -> i64 => 1\n",
        "operator text<T>(x: T) -> i64\n",
        "impl const fn text(x: str) -> i64 => 1\n",
        "const fn tied() -> i64 => either(chosen())\n",
        "const fn unfit() -> i64 => text(chosen())\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:27 operator/operator.ambiguous GEN-5",
            "m.hgl:17:28 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        called(&checked, body(&checked, "wrapper")),
        ["receive<>: i64", "chosen<>: i64"]
    );
    assert_eq!(
        called(&checked, body(&checked, "declared")),
        ["direct<>: i64", "direct<>: i64", "chosen<>: i64"]
    );
}

/// GEN-3, GEN-7b: where the operator's signature leaves its result open, a
/// call that a membership or an equality admits gives the one type that the
/// candidate of every admitted type gives, and a generic candidate of the
/// operator it is passed to takes that type (#1495).
#[test]
fn a_call_under_an_equality_has_the_result_its_candidate_gives() {
    let declared = concat!(
        "enum Cmp { a, b }\n",
        "operator k3<T, O>(x: T) -> O\n",
        "impl const fn k3(x: i64) -> Cmp => Cmp.a\n",
        "impl const fn k3(x: str) -> Cmp => Cmp.b\n",
        "impl const fn k3(x: f64) -> i64 => 1\n",
        "operator u_plain<T>(x: T) -> i64\n",
        "impl const fn u_plain(x: Cmp) -> i64 => 1\n",
        "operator u_enum<T>(x: T) -> i64\n",
        "impl const fn u_enum<E>(x: E) -> i64 requires E in enum => 1\n",
        "operator u_any<T>(x: T) -> i64\n",
        "impl const fn u_any<E>(x: E) -> i64 => 1\n",
    );
    for operator in ["u_plain", "u_enum", "u_any"] {
        for stated in ["X == i64", "X in {i64, str}"] {
            let checked = module(&format!(
                "{declared}const fn f<X>(x: X) -> i64 requires {stated} => {operator}(k3(x))\n\
                 const fn call() -> i64 => f(1)\n"
            ));
            assert_eq!(
                checked.summary(),
                NONE,
                "{operator} {stated}: {}",
                checked.report
            );
        }
    }
    // The `i64` that `k3` gives for an `f64` is no enum.
    let checked = module(&format!(
        "{declared}const fn f<X>(x: X) -> i64 requires X == f64 => u_enum(k3(x))\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:49 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-3c, GEN-4: public evidence settles a fallible candidate's
/// bare success before a nullable place can supply a provisional guess.
#[test]
fn a_public_equality_resolves_a_fallible_candidates_success() {
    let checked = module(concat!(
        "operator convert_value<O>(value: i64) -> result<O, error> requires O == i64\n",
        "impl const fn convert_value<T>(value: i64) -> result<T, error> =>\n",
        "    err(error(message: \"none\", code: \"sample.none\"))\n",
        "const fn read() -> i64? => convert_value(1)\n",
        "errors { \"sample.none\" }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        called(&checked, body(&checked, "read")),
        ["convert_value<i64>: result<i64, error>"]
    );
}

/// GEN-2b, ERR-9: a tuple mismatch also suppresses the follow-on fit of
/// the unresolved fallible result to a nullable place.
#[test]
fn a_tuple_mismatch_in_a_nullable_result_place_reports_once() {
    let checked = module(concat!(
        "const fn fetch<T>(tag: tuple<bool, T>) -> result<T, error> => err(error(message: \"absent\"))\n",
        "const fn read() -> i64? {\n",
        "    let saved: i64? = fetch((true, 2, 3))\n",
        "    return saved\n",
        "}\n",
    ));
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/type.mismatch");
    assert_eq!(finding.primary, "(true, 2, 3)");
}

/// The code and the primary text of each finding of a module that makes
/// `call` of the functions below.
fn open_delta_findings(call: &str) -> Vec<(String, String)> {
    let checked = module(&format!(
        "struct Box<T> {{ v: T }}\n\
         struct Sized<const N: i64> {{ v: i64 }}\n\
         const fn bare<T>(change: delta<T>) -> i64 => 1\n\
         const fn opt<T>(change: delta<T>?) -> i64 => 1\n\
         const fn inner<T>(change: delta<T?>) -> i64 => 1\n\
         const fn each<T>(change: list<delta<T>>) -> i64 => 1\n\
         const fn keyed<K, T>(change: dict<K, delta<T>>) -> i64 => 1\n\
         const fn boxed<T>(change: Box<delta<T>>) -> i64 => 1\n\
         const fn whole<T>(change: list<delta<atomic<T>>>) -> i64 => 1\n\
         const fn twice<T>(change: delta<delta<T>>) -> i64 => 1\n\
         const fn maybe_twice<T>(change: delta<delta<T>>?) -> i64 => 1\n\
         const fn twices<T>(change: list<delta<delta<T>>>) -> i64 => 1\n\
         const fn twice_boxed<T>(change: Box<delta<delta<T>>>) -> i64 => 1\n\
         const fn own<T>(change: delta<list<T>>) -> i64 => 1\n\
         const fn both<T>(change: list<delta<T>>, whole: T) -> i64 => 1\n\
         const fn pair<U>(pair: tuple<i64, delta<U>>) -> i64 => 1\n\
         const fn wide<U>(pair: tuple<f64, delta<U>?>) -> i64 => 1\n\
         const fn sum<const N: i64, const M: i64>(pair: tuple<i64, list<i64, N + M>>) -> i64 => 1\n\
         const fn sized<const N: i64, const M: i64>(pair: tuple<Sized<N>, Sized<N + M>>) -> i64 => 1\n\
         const fn caller(n: i64, xs: list<i64>, ms: list<list<i64>?>, xss: list<list<i64>>, d: dict<str, i64>, b: Box<i64>,\n\
             t: tuple<i64, list<i64, 3>>, w: tuple<i64, list<str, 3>>,\n\
             s: tuple<Sized<1>, Sized<3>>, p: tuple<i64, i64>,\n\
             u: tuple<i64?, i64?>, m: i64?) -> i64 => {call}\n"
    ));
    checked
        .findings
        .iter()
        .map(|finding| (finding.code.clone(), finding.primary.clone()))
        .collect()
}

/// GEN-2b, TYPE-16: an ordinary value fits a `delta<T>` at any depth of a
/// parameter's type and does not say what T is, so T is what is reported.
#[test]
fn a_plain_value_leaves_a_nested_delta_parameter_unresolved() {
    for (function, value) in [
        ("bare", "n"),
        ("opt", "n"),
        ("opt", "m"),
        ("inner", "n"),
        ("twice", "n"),
        // TYPE-16d: the `updated` of a `delta<tuple<i64, i64>>`.
        ("twice", "u"),
        ("twice", "(1, 2)"),
        ("twice", "if n > 0 { (1, 2) } else { (3, 4) }"),
        // CTRL-10: an `if` with no `else` is null where it does not hold.
        ("maybe_twice", "if n > 0 { (1, 2) }"),
        (
            "maybe_twice",
            "if n > 0 { (1, 2) } else if n < 0 { (3, 4) }",
        ),
        ("maybe_twice", "if n > 0 { u }"),
        ("twices", "[(1, 2), (3, 4)]"),
        ("twice_boxed", "Box(v: (1, 2))"),
        ("twices", "xs"),
        ("each", "xs"),
        ("keyed", "d"),
        ("boxed", "b"),
        ("pair", "(1, 2)"),
        ("pair", "p"),
        ("wide", "(1, 2)"),
        ("wide", "if n > 0 { (1, 2) } else { (3, 4) }"),
        ("sum", "t"),
        ("sized", "s"),
    ] {
        assert_eq!(
            open_delta_findings(&format!("{function}({value})")),
            [("type/generic.unresolved".to_string(), function.to_string())],
            "{function}({value})"
        );
    }
}

/// GEN-2b, EXPR-5: the calls above are admitted once T is written or another
/// argument gives it.
#[test]
fn a_nested_delta_parameter_takes_a_plain_value_once_resolved() {
    for call in [
        "opt<i64>(n)",
        "opt<i64>(m)",
        "inner<i64>(n)",
        "twice<i64>(n)",
        "twice<tuple<i64, i64>>(u)",
        "twice<tuple<i64, i64>>((1, 2))",
        "maybe_twice<tuple<i64, i64>>(if n > 0 { (1, 2) })",
        "maybe_twice<tuple<i64, i64>>(if n > 0 { u })",
        "twices<tuple<i64, i64>>([(1, 2), (3, 4)])",
        "twice_boxed<tuple<i64, i64>>(Box(v: (1, 2)))",
        "each<i64>(xs)",
        "keyed<str, i64>(d)",
        "boxed<i64>(b)",
        "both(xs, 1)",
        "whole(xs)",
        "pair<i64>((1, 2))",
        "wide<i64>((1, 2))",
        "wide<i64>(if n > 0 { (1, 2) } else { (3, 4) })",
        "sum<1, 2>(t)",
    ] {
        assert_eq!(open_delta_findings(call), [], "{call}");
    }
}

/// GEN-2b, TYPE-16: a value that fits for no T is still the mismatch.
#[test]
fn a_value_that_fits_no_nested_delta_is_a_mismatch() {
    for (function, value) in [
        ("each", "n"),
        ("each", "d"),
        ("own", "n"),
        ("whole", "ms"),
        ("twice", "xs"),
        ("twice", "p"),
        ("twice", "[1, 2]"),
        ("maybe_twice", "if n > 0 { p }"),
        ("maybe_twice", "if n > 0 { (1, 2) } else { p }"),
        ("twices", "[p]"),
        ("twices", "[(1, 2), p]"),
        ("twice_boxed", "Box(v: p)"),
        ("twice_boxed", "Box<tuple<i64, i64>>(v: (1, 2))"),
        ("twices", "xss"),
        ("pair", "(\"a\", 2)"),
        ("pair", "(1, 2, 3)"),
        ("wide", "p"),
        ("wide", "if n > 0 { (1, 2) } else { p }"),
        ("sum", "w"),
    ] {
        assert_eq!(
            open_delta_findings(&format!("{function}({value})")),
            [("type/type.mismatch".to_string(), value.to_string())],
            "{function}({value})"
        );
    }
}

/// GEN-2b, ERR-12, ERR-5: an empty list that the place gives a generic value
/// parameter has the type of its slot, also under a `?` or a `result`.
#[test]
fn an_inferred_empty_list_has_the_type_of_its_slot() {
    let head = "\
struct Held<T, const n: T> { v: i64 }
const fn made<T, const k: list<i64>>() -> Held<T, k> => Held<T, k>(v: 1)
const fn tried<T, const k: list<i64>>() -> result<Held<T, k>, error> => ok(Held<T, k>(v: 1))
";
    for (result, call) in [
        ("Held<list<GIVEN>, []>", "made()"),
        ("Held<list<GIVEN>, []>?", "made()"),
        ("result<Held<list<GIVEN>, []>, error>", "tried()"),
    ] {
        let source = format!("{head}const fn given() -> {result} => {call}\n");
        let checked = module(&source.replace("GIVEN", "str"));
        assert_eq!(checked.findings.len(), 1, "{result}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        let checked = module(&source.replace("GIVEN", "i64"));
        assert!(checked.findings.is_empty(), "{result}\n{}", checked.report);
    }
}
