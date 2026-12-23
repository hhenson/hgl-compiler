//! A program that reaches a service (SVC-2, SVC-11): the hgraph target
//! writes none yet, and says so once (hgl-compiler#1996; #1999 writes
//! them). A run that fails admission is reported by lowering.

use super::{Emitted, emit_with};

/// The interfaces a program below reaches, and one that serves.
const MARKET: &str = "module market
export feed ticks() -> i64
export subscribe quotes(symbol: str) -> f64
export request placed{timeout: duration = 5s}(x: i64) -> response<i64, i64>
export channel wire(send: i64) -> i64
export adaptor steady{level: i64} serves ticks { ticks = level }
export adaptor linked serves ticks { ticks = wire(1) }
export native adaptor socket serves wire
";

/// What the target says of `text`, the module `m` beside [`MARKET`].
fn emit(text: &str) -> Emitted {
    let text = format!("module m\nuse market as market\n{text}");
    emit_with(&[("market.hgl", MARKET), ("m.hgl", &text)], &|_| true)
}

/// Declaring interfaces and adaptors reaches none: the rest of the
/// program is written.
#[test]
fn a_declared_service_blocks_nothing() {
    let emitted = emit("test plain { assert 1 == 1 }\n");
    assert_eq!(emitted.reported, [""; 0]);
    assert_eq!(emitted.blocked("plain"), None);
}

/// Each way a graph calls a service, alone in its program.
#[test]
fn a_graph_that_reaches_a_service_is_refused() {
    for (text, place) in [
        ("fn read() -> i64 => market::ticks()\n", "3:21"),
        (
            "fn read(s: str) -> f64 => market::quotes{path: \"x\"}(s)\n",
            "3:27",
        ),
        (
            "fn read(x: i64) -> i64 {\n    let held = market::placed{timeout: 1s}(x)\n    return x\n}\n",
            "4:16",
        ),
        (
            "fn read(s: list<str>) -> list<f64> => map(market::quotes, s)\n",
            "3:43",
        ),
        (
            "fn read(x: bool) -> i64 { if x { return market::ticks() } else { return 1 } }\n",
            "3:41",
        ),
    ] {
        assert_eq!(emit(text).reported, [refused(place)], "{text}");
    }
}

/// The report at `place` of `m.hgl`.
fn refused(place: &str) -> String {
    let form = hgl_lower::reasons::SERVICES.text;
    format!("m.hgl:{place} the hgraph target does not write {form} yet")
}

/// A program is told once, however many places reach a service, and
/// each test that reaches one or binds an adaptor is not run for that
/// reason. A test that does neither is written.
#[test]
fn a_program_is_told_once() {
    let emitted = emit(
        "fn read() -> i64 => market::ticks()
fn again() -> i64 => market::ticks() + 1
fn plain(x: i64) -> i64 => x + 1
test reaches {
    bind market::steady{level: 1}
    assert eval again() == [2]
}
test binds {
    bind market::steady{level: 1}
    assert eval plain([1]) == [2]
}
test neither { assert eval plain([1]) == [2] }
",
    );
    let told = refused("3:21");
    assert_eq!(emitted.reported, [told.as_str()]);
    assert_eq!(emitted.blocked("reaches").as_deref(), Some(told.as_str()));
    assert_eq!(emitted.blocked("binds").as_deref(), Some(told.as_str()));
    assert_eq!(emitted.blocked("neither"), None);
}

/// SVC-11: an application that binds an adaptor is not run without it.
#[test]
fn an_application_that_binds_is_refused() {
    let emitted = emit_with(
        &[
            ("market.hgl", MARKET),
            (
                "m.hgl",
                "application live
use market as market
fn strategy() -> i64 => 1
bind market::steady{level: 1}
run strategy()
",
            ),
        ],
        &|_| true,
    );
    let told = refused("4:1");
    assert_eq!(emitted.reported, [told]);
    assert!(emitted.output.applications[0].blocked.is_some());
}
