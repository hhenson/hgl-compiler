//! The analyser against the rules on an error's provenance and on a
//! `result` as a temporal value: an error's `.context` and its parts
//! (ERR-4), and the envelopes as input and output types (TYPE-13). Each
//! test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, locals, module};
use hgl_analyser::hir::{ErrorPart, ExprKind, walk_statements};

/// No lines.
const NONE: [&str; 0] = [];

/// Each part of an error or of its context that the body of `name`
/// reads, with its type, in the order the walk meets them.
fn parts(checked: &Checked, name: &str) -> Vec<(ErrorPart, String)> {
    let mut found = Vec::new();
    walk_statements(&body(checked, name).statements, &mut |expr| {
        if let ExprKind::ErrorPart { part, .. } = &expr.kind {
            found.push((*part, expr.ty.to_string()));
        }
    });
    found
}

/// ERR-4: "`.context` is a read-only nullable record of `.node: str`,
/// `.phase: str`, one of `"evaluate"`, `"start"`, and `"stop"`, and
/// `.evaluation_time: datetime`; a constructed error has none." ERR-12:
/// a test against null proves an immutable binding of it present, in a
/// value function and in a `when`.
#[test]
fn an_errors_context_is_a_nullable_record_of_three_parts() {
    let checked = module(concat!(
        "const fn origin(failure: error) -> str {\n",
        "    let context = failure.context\n",
        "    if context == null { return \"none\" }\n",
        "    return context.node\n",
        "}\n",
        "const fn timed(failure: error) -> datetime? {\n",
        "    let context = failure.context\n",
        "    if context != null && context.phase == \"evaluate\" {\n",
        "        return context.evaluation_time\n",
        "    }\n",
        "    return null\n",
        "}\n",
        "const fn same(first: error, second: error) -> bool {\n",
        "    let one = first.context\n",
        "    let other = second.context\n",
        "    return one == other\n",
        "}\n",
        "fn phase_of(failure: error) -> str {\n",
        "    when {\n",
        "        let context = failure.context\n",
        "        if context == null { return \"none\" }\n",
        "        return context.phase\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "origin"),
        ["failure: error", "context: error context?"]
    );
    let read = |name| {
        parts(&checked, name)
            .into_iter()
            .map(|(part, ty)| format!("{part:?}: {ty}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(read("origin"), ["Context: error context?", "Node: str"]);
    assert_eq!(
        read("timed"),
        [
            "Context: error context?",
            "Phase: str",
            "EvaluationTime: datetime",
        ]
    );
    assert_eq!(read("phase_of"), ["Context: error context?", "Phase: str"]);
}

/// ERR-4: "Nullable code/context observations require presence
/// checking": a part of a context is read where a test has proved it
/// present, and on no fresh expression. A context has the three parts
/// and no other, each of its type; "`.context` is a read-only nullable
/// record", so neither it nor a part of it is assigned.
#[test]
fn a_context_is_guarded_typed_and_read_only() {
    let checked = module(concat!(
        "const fn unguarded(failure: error) -> str => failure.context.node\n",
        "const fn unproved(failure: error) -> str {\n",
        "    let context = failure.context\n",
        "    return context.phase\n",
        "}\n",
        "const fn mistyped(failure: error) -> i64 {\n",
        "    let context = failure.context\n",
        "    if context == null { return 0 }\n",
        "    let label = context.label\n",
        "    return context.node\n",
        "}\n",
        "const fn assigned(failure: error) -> str {\n",
        "    var copy = failure\n",
        "    copy.context = null\n",
        "    let context = failure.context\n",
        "    if context == null { return \"\" }\n",
        "    var held = [context]\n",
        "    held[0].node = \"elsewhere\"\n",
        "    return held[0].phase\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:25 name/member.unknown ERR-4",
            "m.hgl:11:12 type/type.mismatch EXPR-5",
            "m.hgl:15:5 name/binding.immutable ERR-4",
            "m.hgl:19:5 name/binding.immutable ERR-4",
        ]
    );
}

/// IDX-5: "An `error`'s fields are read-only (GEN-20)." GEN-20's table:
/// "a field of an `error`" rejects as EXPR-3 and FN-16 have it
/// (`binding.immutable`), whether the error is held in a `var` or inside
/// a collection (#1566).
#[test]
fn an_errors_fields_are_read_only() {
    let checked = module(concat!(
        "const fn rename_error(failure: error) -> str {\n",
        "    var held = failure\n",
        "    held.message = \"renamed\"\n",
        "    return held.message\n",
        "}\n",
        "const fn clear_code(failures: list<error>) -> str? {\n",
        "    var held = failures\n",
        "    held[0].code = null\n",
        "    return held[0].code\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:5 name/binding.immutable ERR-4",
            "m.hgl:9:5 name/binding.immutable ERR-4",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "this is a property of an `error`, and a property is read and not assigned"
    );
}

/// ERR-4, GEN-20, FN-15: the same read-only places given to a `var`
/// parameter are `binding.immutable` too, not `argument.place`; an
/// assignment to, or a `var` argument of, `.value` or `.error` of a
/// result is that one report and not the guard's
/// `result.required_variant`. A call's own result stays no place (#1282).
#[test]
fn a_read_only_part_is_immutable_assigned_and_given_to_a_var_parameter() {
    let checked = module(concat!(
        "const fn rename(var text: str) { text = \"x\" }\n",
        "const fn bump(var n: i64) { n += 1 }\n",
        "const fn made() -> error => error(message: \"m\")\n",
        "const fn assigned(failure: error) -> str {\n",
        "    var held = failure\n",
        "    held.message = \"x\"\n",
        "    held.message += \"y\"\n",
        "    held.code = \"c\"\n",
        "    return held.message\n",
        "}\n",
        "const fn given(failure: error) -> str {\n",
        "    var held = failure\n",
        "    rename(held.message)\n",
        "    return held.message\n",
        "}\n",
        "const fn parameter(failure: error) -> str {\n",
        "    rename(failure.message)\n",
        "    return failure.message\n",
        "}\n",
        "const fn called() -> str {\n",
        "    rename(made().message)\n",
        "    return \"\"\n",
        "}\n",
        "const fn payload(outcome: result<i64, error>) -> i64 {\n",
        "    var held = outcome\n",
        "    if is_ok(held) {\n",
        "        held.value = 1\n",
        "        bump(held.value)\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "const fn unproven(outcome: result<i64, error>) -> i64 {\n",
        "    var held = outcome\n",
        "    held.value = 1\n",
        "    bump(held.value)\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:5 name/binding.immutable ERR-4",
            "m.hgl:8:5 name/binding.immutable ERR-4",
            "m.hgl:9:5 name/binding.immutable ERR-4",
            "m.hgl:14:12 name/binding.immutable ERR-4",
            "m.hgl:18:12 name/binding.immutable FN-15",
            "m.hgl:22:12 type/argument.place FN-15",
            "m.hgl:28:9 name/binding.immutable GEN-20",
            "m.hgl:29:14 name/binding.immutable GEN-20",
            "m.hgl:35:5 name/binding.immutable GEN-20",
            "m.hgl:36:10 name/binding.immutable GEN-20",
        ]
    );
}

/// GEN-20, ERR-3, FN-15: a read-only place is one `binding.immutable`
/// however it is reached (#1282). A read in the place's own index
/// keeps the guard's report; a nullable read, a module constant and a
/// place whose type is not the parameter's do not hide the rule.
#[test]
fn a_read_only_place_is_reported_once_however_it_is_reached() {
    let checked = module(concat!(
        "const HELD: result<i64, error> = ok(1)\n",
        "const fn bump(var n: i64) { n += 1 }\n",
        "const fn rename(var text: str) { text = \"x\" }\n",
        "const fn clear(var n: i64?) { n = null }\n",
        "const fn fill(var xs: list<i64>) { xs[0] = 1 }\n",
        "const fn keyed(rows: result<list<i64>, error>, key: result<i64, error>) -> i64 {\n",
        "    var held = rows\n",
        "    if is_ok(held) {\n",
        "        held.value[key.value] = 1\n",
        "        fill(held.value)\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "const fn nullable(failure: error, rows: result<list<i64>?, error>) -> str {\n",
        "    var held = failure\n",
        "    rename(held.context.node)\n",
        "    var kept = rows\n",
        "    if is_ok(kept) {\n",
        "        kept.value[0] = 2\n",
        "    }\n",
        "    return \"\"\n",
        "}\n",
        "const fn constant() -> i64 {\n",
        "    HELD.value = 1\n",
        "    bump(HELD.value)\n",
        "    return 0\n",
        "}\n",
        "const fn written(outcome: result<i64, error>) -> i64 {\n",
        "    var held = outcome\n",
        "    if is_ok(held) {\n",
        "        clear(held.value)\n",
        "    }\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:9 name/binding.immutable GEN-20",
            "m.hgl:10:24 type/result.required_variant ERR-3",
            "m.hgl:11:14 name/binding.immutable GEN-20",
            "m.hgl:17:12 name/binding.immutable ERR-4",
            "m.hgl:20:9 name/binding.immutable GEN-20",
            "m.hgl:25:5 name/binding.immutable EXPR-3",
            "m.hgl:26:10 name/binding.immutable FN-15",
            "m.hgl:32:15 name/binding.immutable GEN-20",
        ],
        "{}",
        checked.report
    );
}

/// GEN-20g, FN-15: implicit result reads cannot be used as writable places.
#[test]
fn result_receivers_are_read_only() {
    let checked = module(
        r#"struct P { x: i64 }
const fn bump(var n: i64) { n += 1 }
const fn index(r: result<list<i64>, error>) {
    var n = r
    n[0] = 9
    bump(n[0])
}
const fn field(r: result<P, str>) {
    var n = r
    n.x += 9
    bump(n.x)
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:5 name/binding.immutable GEN-20g",
            "m.hgl:7:10 name/binding.immutable GEN-20g",
            "m.hgl:11:5 name/binding.immutable GEN-20g",
            "m.hgl:12:10 name/binding.immutable GEN-20g",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-13: "Result and error envelopes are ordinary atomic values;
/// their tag/refinement rules govern payload access. Silence,
/// invalidity, null absence, and an error outcome are distinct." Each
/// is its own atomic and its own delta (TYPE-9, TYPE-16), its payloads
/// are ordinary value types, a null is no result, and a nullable result
/// is tested for its tag only where it is proved present (ERR-3,
/// ERR-12).
#[test]
fn the_envelopes_are_ordinary_atomic_values() {
    let checked = module(concat!(
        "fn atom(value: atomic<result<i64, error>>, failure: atomic<error>) -> result<i64, error> {\n",
        "    when {\n",
        "        let change: delta<result<i64, error>> = delta_value(value)\n",
        "        let lost: delta<error> = delta_value(failure)\n",
        "        let held: error = lost\n",
        "        return change\n",
        "    }\n",
        "}\n",
        "const fn proved(value: result<i64, error>?) -> bool {\n",
        "    if value == null { return false }\n",
        // EXPR-1, ERR-13: a grouped result form uses contextual name resolution.
        "    return ((is_ok))(value)\n",
        "}\n",
        "const fn nulled() -> result<i64, error> => null\n",
        "const fn untested(value: result<i64, error>?) -> bool => is_ok(value)\n",
        "fn windowed(value: result<rolling_window<f64, 5>, error>) -> i64 { when { return 1 } }\n",
        "const fn other(value: result<i64, str>) -> result<i64, error> => value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:44 type/type.mismatch TYPE-14",
            "m.hgl:15:64 type/type.mismatch ERR-3",
            "m.hgl:16:27 type/type.not_ordinary TYPE-13",
            "m.hgl:17:66 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        locals(&checked, "atom"),
        [
            "value: result<i64, error>",
            "failure: error",
            "change: result<i64, error>",
            "lost: error",
            "held: error",
        ]
    );
}

/// ERR-12 and EXPR-7: a nullable receiver is read at a member or
/// index. An unguarded read can fail with `value.null`. A presence guard
/// proves the payload is available. A result still needs its own tag
/// guard for `.value` (ERR-3).
#[test]
fn a_nullables_payload_is_read_with_or_without_a_presence_guard() {
    let checked = module(concat!(
        "struct Quote {\n",
        "    bid: f64\n",
        "}\n",
        "const fn message_of(failure: error?) -> str => failure.message\n",
        "const fn bid_of(quote: Quote?) -> f64 => quote.bid\n",
        "const fn value_of(outcome: result<i64, error>?) -> i64 => outcome.value\n",
        "const fn head(items: list<i64>?) -> i64 => items[0]\n",
        "const fn priced(book: dict<str, i64>?) -> i64 => book[\"a\"]\n",
        "const fn mistyped(failure: error?) -> i64 => failure.message\n",
        "const fn guarded(failure: error?, quote: Quote?, items: list<i64>?) -> f64 {\n",
        "    if failure == null || quote == null || items == null { return 0.0 }\n",
        "    let message: str = failure.message\n",
        "    let leading: i64 = items[0]\n",
        "    return quote.bid\n",
        "}\n",
        "fn watched(quote: Quote?) -> f64 {\n",
        "    when {\n",
        "        if quote == null { return 0.0 }\n",
        "        return quote.bid\n",
        "    }\n",
        "}\n",
        "fn unwatched(quote: Quote?) -> f64 {\n",
        "    when { return quote.bid }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:67 type/result.required_variant ERR-3",
            "m.hgl:10:46 type/type.mismatch EXPR-5",
            // TIME-9, TYPE-9: a temporal field needs its own guard, and a null
            // test is none.
            "m.hgl:20:16 phase/payload.unguarded TIME-1",
            "m.hgl:24:19 phase/payload.unguarded TIME-1",
        ]
    );
}
