//! GEN-7e regressions for selection in generic bodies and CTRL-16 passes.

use super::{NONE, body, called, instance_called_by, module};
use hgl_analyser::hir::{Body, Expr, ExprKind, Stmt};

/// The first argument passed to the implementation in a single return.
fn operand(body: &Body) -> &Expr {
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = body.statements.as_slice()
    else {
        panic!("expected one return");
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("expected a call");
    };
    &arguments[0].value
}

/// GEN-5k, GEN-7e, GEN-8, EXPR-9: a non-null literal selects as in a
/// direct call, with both written and inferred operator type arguments.
#[test]
fn collection_instances_match_direct_calls() {
    for (pattern, literal, ty, value) in [
        ("dict<str, U>", r#"{"a": x}"#, "f64", "7.0"),
        ("list<U>", "[x]", "f64", "7.0"),
        ("set<U>", "{x,}", "i64", "7"),
    ] {
        let concrete = pattern.replace('U', ty);
        let direct = literal.replace('x', value);
        for (pack, nullable) in [("", ""), ("", "?"), ("...", "")] {
            for (written, generic) in [(format!("<{ty}>"), "<T>"), (String::new(), "")] {
                let fallback = pattern.replace('U', "V");
                let source = format!(
                    "operator pick<U>(xs: {pack}{pattern}{nullable}) -> i64
impl const fn pick(xs: {pack}{concrete}) -> i64 => 1
impl const fn pick<V>(xs: {pack}{fallback}{nullable}) -> i64 => 2
const fn direct() -> i64 => pick{written}({direct})
const fn via_generic<T>(x: T) -> i64 => pick{generic}({literal})
const fn probe() -> i64 => via_generic<{ty}>({value})
test same_choice {{
    assert direct() == 1
    assert via_generic({value}) == 1
}}"
                );
                let checked = module(&source);
                assert!(!checked.rejected, "{source}\n{}", checked.report);
                let instance = instance_called_by(&checked, body(&checked, "probe"));
                for read in [body(&checked, "direct"), &instance] {
                    assert_eq!(
                        called(&checked, read),
                        [format!("pick({concrete})")],
                        "{source}"
                    );
                    assert_eq!(operand(read).ty.to_string(), concrete, "{source}");
                }
            }
        }
    }
}

/// GEN-7e, GEN-8, EXPR-5: the pack's any implementation must receive
/// both the collection and its entry in the type the instance writes.
#[test]
fn each_instance_boxes_its_written_pack_entry() {
    let checked = module(
        r#"operator store<U>(xs: ...dict<str, U>) -> any
impl const fn store(xs: ...any) -> any => xs[0]
const fn direct() -> any => store<f64>({"a": 7})
const fn boxed<T>() -> any requires T in {f64, i64} => store<T>({"a": 7})
const fn real() -> any => boxed<f64>()
const fn integer() -> any => boxed<i64>()
test boxed_types {
    assert direct() == {"a": 7.0}
    assert boxed<f64>() == {"a": 7.0}
    assert boxed<i64>() == {"a": 7}
}"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    for (caller, ty) in [("real", "f64"), ("integer", "i64")] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(called(&checked, &instance), ["store(any)"]);
        let input = operand(&instance);
        assert_eq!(input.ty.to_string(), format!("dict<str, {ty}>"));
        let ExprKind::Pairs(entries) = &input.kind else {
            panic!("expected a dictionary");
        };
        assert_eq!(entries[0].1.ty.to_string(), ty);
    }
    assert_eq!(
        operand(body(&checked, "direct")).ty.to_string(),
        "dict<str, f64>"
    );
}

/// GEN-7e, GEN-8, EXPR-5: projecting V to any must leave the other
/// tuple entry in the type written for U, even through a pack of any.
#[test]
fn an_any_slot_leaves_the_other_tuple_entry_fixed() {
    let checked = module(
        r#"operator store<V, U>(xs: ...tuple<V, U>) -> any
impl const fn store(xs: ...any) -> any => xs[0]
const fn direct(x: any) -> any => store<any, f64>((x, 7))
const fn boxed<V, T>(x: V) -> any requires T in {f64, i64} => store<V, T>((x, 7))
const fn real(x: any) -> any => boxed<any, f64>(x)
const fn integer(x: any) -> any => boxed<any, i64>(x)"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    let real = instance_called_by(&checked, body(&checked, "real"));
    let integer = instance_called_by(&checked, body(&checked, "integer"));
    for (read, ty) in [
        (body(&checked, "direct"), "f64"),
        (&real, "f64"),
        (&integer, "i64"),
    ] {
        let ExprKind::Tuple(entries) = &operand(read).kind else {
            panic!("expected a tuple");
        };
        assert_eq!(entries[0].ty.to_string(), "any");
        assert_eq!(entries[1].ty.to_string(), ty);
    }
}

/// GEN-7e, GEN-8, EXPR-5, ERR-2: compare the actual literal inside the
/// boxed argument, since substituting only the outer type can hide an i64.
#[test]
fn written_tuple_entries_and_result_payloads_match_direct_calls() {
    for (pattern, literal) in [
        ("tuple<i64, U>", "(1, 7)"),
        ("tuple<i64, list<U>>", "(1, [7])"),
        ("tuple<i64, dict<str, U>>", r#"(1, {"a": 7})"#),
        ("result<U, str>", "ok(7)"),
        ("result<bool, U>", "err(7)"),
        ("result<dict<str, U>, str>", r#"ok({"a": 7})"#),
        ("result<bool, dict<str, U>>", r#"err({"a": 7})"#),
    ] {
        let source = format!(
            "operator store<U>(xs: ...{pattern}) -> any
impl const fn store(xs: ...any) -> any => xs[0]
const fn direct() -> any => store<f64>({literal})
const fn boxed<T>() -> any requires T in {{f64, i64}} => store<T>({literal})
const fn real() -> any => boxed<f64>()
const fn integer() -> any => boxed<i64>()"
        );
        let checked = module(&source);
        assert!(!checked.rejected, "{source}\n{}", checked.report);
        let real = instance_called_by(&checked, body(&checked, "real"));
        let integer = instance_called_by(&checked, body(&checked, "integer"));
        for (read, ty) in [
            (body(&checked, "direct"), "f64"),
            (&real, "f64"),
            (&integer, "i64"),
        ] {
            let input = operand(read);
            assert_eq!(input.ty.to_string(), pattern.replace('U', ty), "{source}");
            let entry = match &input.kind {
                ExprKind::Tuple(entries) => &entries[1],
                ExprKind::Tagged { payload, .. } => payload.as_ref(),
                _ => panic!("expected a tuple or result in {source}"),
            };
            let number = match &entry.kind {
                ExprKind::Pairs(entries) => &entries[0].1,
                ExprKind::Sequence(entries) => &entries[0],
                _ => entry,
            };
            assert_eq!(number.ty.to_string(), ty, "{source}");
        }
    }
}

/// GEN-7d, GEN-7e, GEN-8, EXPR-5: the written argument names the
/// entire list. Its bound supplies the element type before boxing.
#[test]
fn a_constrained_list_boxes_the_same_entries_as_a_direct_call() {
    let checked = module(
        r#"operator store<U>(xs: ...U) -> any
impl const fn store(xs: ...any) -> any => xs[0]
const fn boxed<T, V>() -> any
requires T in {list<V>} && V in {f64, i64}
=> store<T>([7])
const fn direct_real() -> any => store<list<f64>>([7])
const fn direct_integer() -> any => store<list<i64>>([7])
const fn real() -> any => boxed<list<f64>, f64>()
const fn integer() -> any => boxed<list<i64>, i64>()"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    for (caller, direct, ty) in [
        ("real", "direct_real", "f64"),
        ("integer", "direct_integer", "i64"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        for read in [body(&checked, direct), &instance] {
            assert_eq!(called(&checked, read), ["store(any)"], "{caller}");
            let input = operand(read);
            assert_eq!(input.ty.to_string(), format!("list<{ty}>"), "{caller}");
            let ExprKind::Sequence(entries) = &input.kind else {
                panic!("expected a list in {caller}");
            };
            assert_eq!(entries[0].ty.to_string(), ty, "{caller}");
        }
    }
}

/// GEN-7e, CTRL-12/16: each deferred operator uses its own field type.
#[test]
fn heterogeneous_field_passes_keep_their_selected_candidates() {
    let checked = module(
        r#"struct Quote {
    bid: i64
    venue: str
}
operator pick<A, B, R>(a: A, b: B) -> R
impl const fn pick(a: i64, b: i64) -> i64 => a
impl const fn pick(a: i64, b: f64) -> i64 => a
impl const fn pick(a: str, b: i64) -> str => a
impl const fn pick(a: str, b: f64) -> str => a
const fn same<X>(x: X, y: X) -> X => y
const fn types<T>(q: Quote, t: T) requires T in {i64, f64} {
    for name, value in q { let r = same(value, pick(value, t)) }
}
const fn types_i64(q: Quote) { types(q, 1) }
const fn types_f64(q: Quote) { types(q, 1.0) }
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let calls = |caller: &str| {
        let instance = instance_called_by(&checked, body(&checked, caller));
        called(&checked, &instance)
            .into_iter()
            .filter(|call| !call.starts_with("same"))
            .collect::<Vec<_>>()
    };
    assert_eq!(calls("types_i64"), ["pick(i64, i64)", "pick(str, i64)"]);
    assert_eq!(calls("types_f64"), ["pick(i64, f64)", "pick(str, f64)"]);
}

/// GEN-5, ERR-9: report a field name that no candidate admits once.
#[test]
fn a_field_pass_with_no_candidate_rejects_at_the_declaration_alone() {
    let checked = module(
        r#"struct Quote {
    bid: i64
    ask: i64
}
operator tag<B>(b: B) -> i64
impl const fn tag<const key: str>(b: i64) -> i64 requires key == "bid" => 1
impl const fn tag<const key: str>(b: f64) -> i64 requires key == "bid" => 3
const fn walk<T>(q: Quote, t: T) requires T in {i64, f64} {
    for name in q { let n = tag{key: name}(t) }
}
const fn use1(q: Quote) { walk(q, 1) }
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:29 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}
