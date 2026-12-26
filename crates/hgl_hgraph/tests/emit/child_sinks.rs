//! FN-3, hgl_spec#643, hgl-compiler#3016: a child-hosting operator (`if`,
//! `switch`, `capture`, `map`, `reduce`) whose child holds a sink gets one
//! passive no-output reader (`::hglrt::keep`) in the enclosing graph; one
//! whose children hold no sink gets nothing.

use super::emit_with;

fn module(text: &str) -> String {
    let emitted = emit_with(&[("m.hgl", text)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module is written")
        .text
        .clone()
}

fn graph_section<'a>(unit: &'a str, name: &str) -> &'a str {
    let start = unit
        .find(&format!("namespace n_::{name}_hgl"))
        .unwrap_or_else(|| panic!("missing namespace n_::{name}_hgl"));
    let rest = &unit[start..];
    let end = rest
        .find(&format!("}}  // namespace n_::{name}_hgl"))
        .unwrap_or_else(|| panic!("missing end of namespace n_::{name}_hgl"));
    &rest[..end]
}

/// FN-3: `plain` gets no `keep`; `arm`, `cap`, `cap_sink`, `mapped`,
/// `reduced`, `switched`, `nested_arm`, and `unread_chain` each get
/// `::hglrt::keep`; pure hosts with no sink get none.
#[test]
fn child_hosts_with_sinks_emit_passive_keep_and_pure_hosts_do_not() {
    let unit = module(
        r#"module m

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }
fn charge(x: i64) -> i64 {
    when {
        debug_print("charge {}", x)
        return x + 1
    }
}
fn bill(x: i64) -> i64 {
    receipt(x)
    return charge(x)
}
fn book(x: i64) { receipt(x) }
fn member(key: str, x: i64) -> i64 {
    receipt(x)
    return x
}
fn pure_member(key: str, x: i64) -> i64 => charge(x)
fn combine_sink(acc: i64, x: i64) -> i64 {
    receipt(x)
    return acc + x
}
fn combine_pure(acc: i64, x: i64) -> i64 => acc + x

fn plain(x: i64) -> i64 {
    let ignored = bill(x)
    return x
}
fn arm(x: i64) -> i64 {
    let ignored = if x >= 0 { bill(x) } else { x }
    return x
}
fn arm_no_sink(x: i64) -> i64 {
    let ignored = if x >= 0 { charge(x) } else { x }
    return x
}
fn nested_arm(x: i64) -> i64 {
    let ignored = if x >= 0 {
        let inner = if x > 0 { bill(x) } else { x }
        x
    } else {
        x
    }
    return x
}
fn unread_chain(x: i64) -> i64 {
    let a = if x >= 0 { bill(x) } else { x }
    let b = a + 1
    return x
}
fn cap(x: i64) -> i64 {
    let ignored = capture(bill, x)
    return x
}
fn cap_sink(x: i64) -> i64 {
    let ignored = capture(book, x)
    return x
}
fn cap_no_sink(x: i64) -> i64 {
    let ignored = capture(charge, x)
    return x
}
fn mapped(d: dict<str, i64>) -> dict<str, i64> {
    let ignored = map(member, d)
    return d
}
fn mapped_no_sink(d: dict<str, i64>) -> dict<str, i64> {
    let ignored = map(pure_member, d)
    return d
}
fn reduced(xs: list<i64>) -> list<i64> {
    let ignored = reduce(combine_sink, xs, 0)
    return xs
}
fn reduced_no_sink(xs: list<i64>) -> list<i64> {
    let ignored = reduce(combine_pure, xs, 0)
    return xs
}
fn switched(x: i64) -> i64 {
    var out: i64 = x
    switch x {
        case 1: { out = bill(x) }
        default: { out = x }
    }
    return x
}
fn switched_no_sink(x: i64) -> i64 {
    var out: i64 = x
    switch x {
        case 1: { out = charge(x) }
        default: { out = x }
    }
    return x
}
"#,
    );

    assert_eq!(
        graph_section(&unit, "plain")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    assert_eq!(
        graph_section(&unit, "arm")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "arm_no_sink")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    // Both the inner and outer `if` get one passive reader in their enclosing graph.
    assert_eq!(
        graph_section(&unit, "nested_arm")
            .matches("::hglrt::keep(")
            .count(),
        2
    );
    assert_eq!(
        graph_section(&unit, "unread_chain")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "cap")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "cap_sink")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "cap_no_sink")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    assert_eq!(
        graph_section(&unit, "mapped")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "mapped_no_sink")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    assert_eq!(
        graph_section(&unit, "reduced")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "reduced_no_sink")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    assert_eq!(
        graph_section(&unit, "switched")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "switched_no_sink")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
}

/// FN-3: generic children emit `::hglrt::keep` only on the instance whose
/// child holds a sink, and service calls that send emit `::hglrt::keep` while
/// a `feed` alone does not.
#[test]
fn generic_and_service_children_emit_keep_only_when_holding_a_sink() {
    let unit = module(
        r#"module m

export feed price() -> i64
export subscribe quote(key: i64) -> i64
export publish audit(x: i64)

fn receipt(amount: i64) { when { debug_print("paid {}", amount) } }
fn bill(x: i64) -> i64 {
    receipt(x)
    return x + 1
}
fn pure_inc(x: i64) -> i64 => x + 1

fn wrap(step: fn(i64) -> i64, x: i64) -> i64 {
    let ignored = if x >= 0 { step(x) } else { x }
    return x
}

fn generic_sink(x: i64) -> i64 => wrap(bill, x)
fn generic_pure(x: i64) -> i64 => wrap(pure_inc, x)

fn unread_feed(x: i64) -> i64 {
    let ignored = if x >= 0 { price() } else { x }
    return x
}
fn unread_subscribe(x: i64) -> i64 {
    let ignored = if x >= 0 { quote(x) } else { x }
    return x
}
fn unread_publish(x: i64) -> i64 {
    let ignored = if x >= 0 {
        audit(x)
        x
    } else {
        x
    }
    return x
}
"#,
    );

    assert_eq!(
        graph_section(&unit, "unread_feed")
            .matches("::hglrt::keep(")
            .count(),
        0
    );
    assert_eq!(
        graph_section(&unit, "unread_subscribe")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    assert_eq!(
        graph_section(&unit, "unread_publish")
            .matches("::hglrt::keep(")
            .count(),
        1
    );
    // Exactly one of the two `wrap` instances emits `::hglrt::keep`.
    assert_eq!(unit.matches("::hglrt::keep(").count(), 3, "{unit}");
}
