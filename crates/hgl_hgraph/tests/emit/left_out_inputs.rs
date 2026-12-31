//! A `null` written for an optional input of a type that is no ordinary value
//! is the argument left out (UNIT-8, TYPE-14, #1559).

use super::emit_with;

/// UNIT-8: "`null` written is the argument left out": by name, by position
/// and left out, a window's and an atomic's calls are written alike, and no
/// constant is wired.
#[test]
fn a_written_null_and_an_omission_are_one_wiring() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn use_w(bid: f64, w: rolling_window<f64, 5>?) -> bool { when valid([]) { return valid(w) } }\n",
                "fn use_a(bid: f64, a: atomic<list<i64>?>?) -> bool { when valid([]) { return valid(a) } }\n",
                "fn wired(bid: f64) -> bool => use_w(bid, w: null)\n",
                "fn wired_at(bid: f64) -> bool => use_w(bid, null)\n",
                "fn wired_out(bid: f64) -> bool => use_w(bid)\n",
                "fn whole(bid: f64) -> bool => use_a(bid, a: null)\n",
                "fn whole_out(bid: f64) -> bool => use_a(bid)\n",
            ),
        )],
        &|_| true,
    );
    assert_eq!(emitted.reported, [""; 0]);
    let unit: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/mod-m"))
        .map(|file| file.text.as_str())
        .collect();
    for (never, call) in [
        (
            "::hglrt::never<::hgraph::TSW<::hgraph::Float, 5, 5>>(wiring_)",
            "use_w_hgl(wiring_, bid_hgl, port_00_)",
        ),
        (
            "::hglrt::never<::hgraph::TS<::std::optional<::hglrt::list<::hgraph::Int>>>>(wiring_)",
            "use_a_hgl(wiring_, bid_hgl, port_00_)",
        ),
    ] {
        let calls = if call.starts_with("use_w") { 3 } else { 2 };
        assert_eq!(unit.matches(never).count(), calls, "{never}\n{unit}");
        assert_eq!(unit.matches(call).count(), calls, "{call}\n{unit}");
    }
    assert!(!unit.contains("::hglrt::constant<"), "{unit}");
}

/// TYPE-14, TYPE-11, ERR-14, ERR-15: a valid window below its minimum
/// gives null to the comparison, just as in a concrete hook.
#[test]
fn a_generic_null_test_checks_the_window_before_reading() {
    let unit = super::module(
        r#"module m
fn win(value: i64) -> rolling_window<i64, 3, 2> { when { return value } }
fn present<V>(window: V?) -> bool {
    when valid([]) { return valid(window) && window != null }
}
fn seen(value: i64) -> bool => present<rolling_window<i64, 3, 2>>(win(value))
"#,
    );
    assert!(
        unit.contains("::hglrt::checked_whole<::hglrt::read_as::result>("),
        "{unit}"
    );
    assert!(
        !unit.contains("::hglrt::checked_whole(window_hgl)"),
        "{unit}"
    );
}

/// TYPE-14, TIME-9a.3, UNIT-8. A window field makes the outer question
/// mark mean omission. A generic default supplies a valid empty list.
#[test]
fn lists_of_window_structs_keep_their_list_ports() {
    let source = r#"module m
struct Live { w: rolling_window<i64, 2> }
fn count(xs: list<Live, 2>?) -> i64 => len(xs)
fn absent(p: i64) -> i64 => count(null)
fn seen<T>(p: i64, a: list<T>? = []) -> bool { when valid([]) { return valid(a) } }
fn pass<U>(p: i64) -> bool => seen<U>(p, null)
fn root(p: i64) -> bool => pass<Live>(p)
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    assert!(unit.contains("::hglrt::never<::hgraph::TSL<"), "{unit}");
    assert!(unit.contains("::hglrt::constant<::hglrt::list<"), "{unit}");
}

/// TYPE-14, TYPE-15. A scalar list can publish null. Until that form is
/// supported, it must not silently acquire a bare list port.
#[test]
fn a_nullable_scalar_list_is_not_an_omittable_list_port() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            "module m\nfn seen(xs: list<i64>?) -> bool { when valid([]) { return valid(xs) } }\n",
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("a temporal value of `list<i64>?`")),
        "{:?}",
        emitted.reported
    );
}
