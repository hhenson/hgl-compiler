//! What a `publish` is declared as (SVC-2 item 8, SVC-50, SVC-51,
//! SVC-54; hgl-compiler#2009). A client of one and an adaptor that serves
//! one are reported as not supported yet (hgl-compiler#2010).
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::{Checked, check_broken, marked};

use hgl_analyser::{DeclarationKind, InterfaceKind};

/// The struct the chapter's illustrations publish.
const EVENT: &str = "module m\nstruct Event { who: str\n what: str }\n";

/// Checks `text` after [`EVENT`], as [`marked`] does.
#[track_caller]
fn publishes(text: &str) -> Checked {
    marked(&[("m.hgl", &format!("{EVENT}{text}"))])
}

/// SVC-51, SVC-54: the illustrations the chapter accepts. The parameter
/// is "not narrowed to an atomic type ... nor to a type that a channel
/// carries".
#[test]
fn a_publish_takes_one_stream_of_any_type() {
    let checked = publishes(
        r#"export publish audit(event: Event)
export publish marks(by_symbol: dict<str, f64>)
publish filed(event: atomic<Event>)
publish recent(prices: rolling_window<f64, 5>)
publish held(by_symbol: dict<str, rolling_window<f64, 5>>)
publish sent<T>(value: T)
publish counted<T>(value: T) requires T in {i64, f64}
publish within(values: list<i64?>)
publish changed(change: delta<Event>)
publish status(status: i64)
"#,
    );
    let module = checked
        .program
        .modules
        .iter()
        .find(|module| module.path == "m")
        .expect("the module");
    let audit = module
        .declarations
        .iter()
        .find(|declaration| declaration.name == "audit")
        .expect("the publish");
    assert_eq!(
        audit.kind,
        DeclarationKind::Interface(InterfaceKind::Publish)
    );
}

/// SVC-2 items 5 and 8, SVC-51 item 2: "A `publish` declares no result
/// type and no configuration parameter, and its parameter is a plain
/// one ... Each other form rejects where it is declared."
#[test]
fn a_publish_of_another_form_rejects() {
    publishes(
        r#"publish answered(event: Event) -> i64 #! local:type/interface.form SVC-2
publish leveled{level: i64 = 1}(event: Event) #! local:type/interface.form SVC-2
publish placed{path: str = "x"}(event: Event) #! local:type/interface.form SVC-3
publish empty() #! local:type/interface.form SVC-2
publish two(a: i64, b: i64) #! local:type/interface.form SVC-2
publish marked_const(const a: i64) #! local:type/interface.form SVC-2
publish marked_ref(ref a: i64) #! local:type/interface.form SVC-2
publish defaulted(a: i64 = 1) #! local:type/interface.form SVC-2
publish packed(a: ...i64) #! local:type/interface.form SVC-2
publish called(a: fn(signal) -> i64) #! local:type/interface.form SVC-2
"#,
    );
}

/// SVC-54: "written with no `signal` at any depth, the argument of a
/// `delta` aside (TYPE-12), and it has no `?`". Item 4: "A `publish` that
/// declares another type rejects where it is declared."
#[test]
fn a_publish_of_another_type_rejects() {
    publishes(
        r#"publish beats(beat: signal) #! local:type/interface.parameter SVC-54
publish nested(beats: list<signal>) #! type/signal.position TYPE-12
publish absent(event: Event?) #! local:type/interface.parameter SVC-54
publish maybe(value: i64?) #! local:type/interface.parameter SVC-54
publish window(prices: rolling_window<f64, 3>?) #! local:type/interface.parameter SVC-54
publish open<T>(value: T?) #! local:type/interface.parameter SVC-54
"#,
    );
}

/// SVC-54 item 4: "each instantiation is tested, wherever a call, a
/// `serves` or a `bind` gives its arguments". A `signal` written as a
/// generic argument has TYPE-12's report too, whatever takes it.
#[test]
fn a_generic_publish_is_tested_in_each_instantiation() {
    publishes(
        r#"publish sent<T>(value: T)
fn number(x: i64) { sent<i64>(x) } #! local:module/services.unsupported SVC-51
fn window(x: rolling_window<f64, 5>) { sent<rolling_window<f64, 5>>(x) } #! local:module/services.unsupported SVC-51
fn beat(x: signal) { sent<signal>(x) } #! type/signal.position TYPE-12; local:type/interface.parameter SVC-54
fn maybe(x: i64?) { sent<i64?>(x) } #! local:type/interface.parameter SVC-54
adaptor numbers serves sent<i64> { } #! local:module/services.unsupported SVC-50
adaptor beats serves sent<signal> { } #! type/signal.position TYPE-12; local:type/interface.parameter SVC-54
adaptor every<T> serves sent<T> { } #! local:module/services.unsupported SVC-50
test bound {
    bind every<i64>
    bind every<signal> #! type/signal.position TYPE-12; local:type/interface.parameter SVC-54
}
"#,
    );
}

/// SVC-54 item 4 with GEN-7: a generic function that passes its own
/// parameter on is tested in each instance of it.
#[test]
fn a_generic_publish_is_tested_through_a_generic_caller() {
    publishes(
        r#"publish sent<T>(value: T)
fn wrap<T>(value: T) { sent(value) } #! local:module/services.unsupported SVC-51
fn good(x: i64) { wrap(x) }
fn bad(x: i64?) { wrap(x) } #! local:type/interface.parameter SVC-54
"#,
    );
}

/// #2010: a client and an adaptor of a `publish` are read, and refused
/// once each. A fault of the call's own is reported in its place (ERR-9).
#[test]
fn a_client_and_an_adaptor_are_not_supported_yet() {
    let checked = publishes(
        r#"publish audit(event: Event)
feed seen() -> i64
fn count(events: dict<requestor_id, Event>) -> i64 { when valid(events) { } }
fn log(event: Event) { audit(event) } #! local:module/services.unsupported SVC-51
fn placed(event: Event) { audit{path: "b"}(event) } #! local:module/services.unsupported SVC-51
fn given(events: dict<str, Event>) { map(audit, events) } #! local:module/services.unsupported SVC-51
fn wrong(x: i64) { audit(x) } #! type/type.mismatch EXPR-5
fn hook(event: Event) {
    when all_valid(event) { audit(event) } #! function-kind/call.role FN-3
}
adaptor journal serves audit, seen { #! local:module/services.unsupported SVC-50
    seen = count(audit.event)
}
adaptor assigning serves audit { #! local:module/services.unsupported SVC-50
    audit = 1 #! local:type/adaptor.output SVC-50
}
native adaptor outside serves audit #! local:type/adaptor.serves SVC-30
publish counted(value: i64)
test evaluated {
    eval counted([1, 2]) #! local:module/services.unsupported SVC-51
}
"#,
    );
    assert!(
        checked.report.contains("(hgl-compiler#2010)"),
        "{}",
        checked.report
    );
}

/// SVC-2 item 6, SVC-51 item 1: a `publish` is private unless exported,
/// its name is a declaration's, and the word is a name elsewhere.
#[test]
fn a_publish_is_named_and_exported_as_a_function_is() {
    marked(&[
        (
            "journal.hgl",
            r#"module lib.journal
export publish audit(value: i64)
publish hidden(value: i64)
fn publish(publish: i64) -> i64 => publish
fn called(x: i64) -> i64 => publish(x)
"#,
        ),
        (
            "app.hgl",
            r#"module app.x
use lib.journal::{ audit }
use lib.journal::{ hidden } #! module/import.private UNIT-2
publish twice(value: i64)
fn twice() -> i64 => 3 #! name/name.duplicate UNIT-12
"#,
        ),
    ]);
}

/// ERR-9: a declaration the parser could not read whole is reported once,
/// and its shape is not judged.
#[test]
fn a_broken_publish_has_no_shape() {
    let checked = check_broken(&[(
        "m.hgl",
        "module m\npublish q(: str)\npublish u(x: i64) ->\n",
    )]);
    assert_eq!(checked.front_end_errors, 2, "{}", checked.report);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}
