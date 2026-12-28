//! GEN-7e and CTRL-16 regressions for per-pass selection in generic bodies.

use super::{NONE, body, called, instance_called_by, module};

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
