//! What a `publish` is declared as (SVC-2 item 8, SVC-50, SVC-51,
//! SVC-54; hgl-compiler#2009), what a client of one may write, and what an
//! adaptor that serves one reads (SVC-9, SVC-10, SVC-50 to SVC-52;
//! hgl-compiler#2010).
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
fn number(x: i64) { sent<i64>(x) }
fn window(x: rolling_window<f64, 5>) { sent<rolling_window<f64, 5>>(x) }
fn beat(x: signal) { sent<signal>(x) } #! type/signal.position TYPE-12; local:type/interface.parameter SVC-54
fn maybe(x: i64?) { sent<i64?>(x) } #! local:type/interface.parameter SVC-54
adaptor numbers serves sent<i64> { }
adaptor beats serves sent<signal> { } #! type/signal.position TYPE-12; local:type/interface.parameter SVC-54
adaptor every<T> serves sent<T> { }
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
fn wrap<T>(value: T) { sent(value) }
fn good(x: i64) { wrap(x) }
fn bad(x: i64?) { wrap(x) } #! local:type/interface.parameter SVC-54
"#,
    );
}

// ---- A client (SVC-51 items 4 and 5) ----

/// SVC-51 item 4: "A client calls a `publish` as it calls a function that
/// declares no result (FN-7): the call is a statement of composition,
/// `audit(event)`, or `audit{path: "b"}(event)`". A test's `eval` is one.
#[test]
fn a_call_of_a_publish_is_a_statement_of_composition() {
    publishes(
        r#"export publish audit(event: Event)
publish marks(by_symbol: dict<str, f64>)
publish counted(value: i64)
publish filed(event: atomic<Event>)
const VENUE: str = "b"
fn log(event: Event) { audit(event) }
fn placed(event: Event) { audit{path: "b"}(event) }
fn named(event: Event) { audit{path: VENUE}(event: event) }
fn twice(event: Event, prices: dict<str, f64>) {
    audit(event)
    audit(event)
    marks(prices)
}
fn selected(open: bool, event: Event) { if open { audit(event) } }
fn whole(event: atomic<Event>) { filed(event) }
fn constant() { counted(1) }
test evaluated {
    eval counted([1, 2])
}
"#,
    );
}

/// SVC-51 item 4: "`path` is its only option", a compile-time constant
/// (SVC-3 item 2), and "its argument is a temporal input, checked as a
/// call's is (EXPR-2)".
#[test]
fn a_clients_options_and_argument_are_checked() {
    publishes(
        r#"publish audit(event: Event)
fn leveled(event: Event) { audit{level: 1}(event) } #! name/argument.unknown EXPR-2
fn timed(event: Event) { audit{timeout: 1s}(event) } #! name/argument.unknown EXPR-2
fn repeated(event: Event) { audit{path: "a", path: "b"}(event) } #! name/argument.duplicate EXPR-2
fn numbered(event: Event) { audit{path: 1}(event) } #! type/type.mismatch EXPR-5
fn chosen(event: Event, const p: str) { audit{path: p}(event) } #! local:phase/service.path SVC-3
fn wrong(x: i64) { audit(x) } #! type/type.mismatch EXPR-5
fn missing() { audit() } #! type/argument.missing EXPR-2
fn extra(event: Event) { audit(event, event) } #! type/argument.unexpected EXPR-2
"#,
    );
}

/// SVC-51 item 4: "A call written where a value is needed rejects, as that
/// of any function with no result does." `quiet` is that function, and
/// each line of it has the report of the line above.
#[test]
fn a_call_where_a_value_is_needed_rejects() {
    publishes(
        r#"publish audit(event: Event)
fn quiet(event: Event) { audit(event) }
fn taking(x: i64) { }
fn bound(event: Event) { let sent = audit(event) } #! type/type.mismatch FN-7
fn bound_function(event: Event) { let sent = quiet(event) } #! type/type.mismatch FN-7
fn given(event: Event) { taking(audit(event)) } #! type/type.mismatch FN-7
fn given_function(event: Event) { taking(quiet(event)) } #! type/type.mismatch FN-7
fn returned(event: Event) -> i64 { return audit(event) } #! type/type.mismatch FN-7
fn returned_function(event: Event) -> i64 { return quiet(event) } #! type/type.mismatch FN-7
fn arrow(event: Event) -> i64 => audit(event) #! type/type.mismatch FN-7
fn arrow_function(event: Event) -> i64 => quiet(event) #! type/type.mismatch FN-7
"#,
    );
}

/// SVC-3 item 5: "In value code and in a hook it rejects (`call.role`)."
#[test]
fn a_call_in_value_code_or_in_a_hook_rejects() {
    publishes(
        r#"publish audit(event: Event)
publish counted(value: i64)
const fn valued(x: i64) { counted(x) } #! function-kind/call.role FN-3
fn hook(event: Event) {
    when all_valid(event) { audit(event) } #! function-kind/call.role FN-3
}
fn started(x: i64) {
    start { counted(1) } #! function-kind/call.role FN-3
    when valid(x) { }
}
"#,
    );
}

/// SVC-51 item 5, SVC-3a: a `publish` "fits a function type that writes no
/// result (FN-17c), `fn(Event)` for `publish audit(event: Event)`", by its
/// name or with its `path`. It fits none whose result needs a type, and no
/// `const fn` (SVC-3a item 4).
#[test]
fn a_publish_fits_a_function_type_with_no_result() {
    publishes(
        r#"publish audit(event: Event)
publish sent<T>(value: T)
fn each(f: fn(Event), event: Event) { f(event) }
fn valued(f: fn(Event) -> i64, event: Event) -> i64 => f(event)
fn code(f: const fn(Event), event: Event) { when valid(event) { } }
fn by_name(event: Event) { each(audit, event) }
fn by_path(event: Event) { each(audit{path: "b"}, event) }
fn generic(event: Event) { each(sent, event) }
fn mapped(events: list<Event, 3>) { map(audit, events) }
fn mapped_at(events: list<Event, 3>) { map(audit{path: "b"}, events) }
fn typed(event: Event) -> i64 => valued(audit, event) #! type/type.mismatch FN-17
fn constant(event: Event) { code(audit, event) } #! type/type.mismatch FN-17
fn leveled(event: Event) { each(audit{level: 1}, event) } #! name/argument.unknown EXPR-2
"#,
    );
}

// ---- An adaptor (SVC-10, SVC-50, SVC-52) ----

/// The chapter's fragment of SVC-53, with a body for `count_of` and no
/// channel call, then with the call.
#[test]
fn the_chapters_journal_is_accepted() {
    publishes(
        r#"export publish audit(event: Event)
export feed seen() -> i64
struct Batch { events: list<Event> }
channel journal_wire(send: atomic<Batch>)
fn count_of(events: dict<requestor_id, Event>) -> i64 { when valid(events) { return events.length } }
fn batch_of(events: dict<requestor_id, Event>) -> atomic<Batch> { when valid(events) { return Batch(events: []) } }
export adaptor counter serves audit, seen {
    seen = count_of(audit.event)
}
export adaptor journal serves audit, seen {
    journal_wire(batch_of(audit.event))
    seen = count_of(audit.event)
}
adaptor silent serves audit { }
"#,
    );
}

/// SVC-52: the member "has the name of the `publish`'s parameter", which
/// may be any, `status` and the names of other kinds' members among them,
/// and is a `dict<requestor_id, T>` for the T written.
#[test]
fn the_member_has_the_parameters_name_and_the_dictionarys_type() {
    publishes(
        r#"publish held(status: i64)
publish keyed(keys: str)
publish asked(requests: atomic<Event>)
publish failed(error_rate: f64)
publish marks(by_symbol: dict<str, f64>)
publish recent(prices: rolling_window<f64, 5>)
fn a(x: dict<requestor_id, i64>) { }
fn b(x: dict<requestor_id, str>) { }
fn c(x: dict<requestor_id, atomic<Event>>) { }
fn d(x: dict<requestor_id, f64>) { }
fn e(x: dict<requestor_id, dict<str, f64>>) { }
fn f(x: dict<requestor_id, rolling_window<f64, 5>>) { }
fn one(x: i64) -> i64 => x + 1
adaptor every serves held, keyed, asked, failed, marks, recent {
    a(held.status)
    b(keyed.keys)
    c(asked.requests)
    d(failed.error_rate)
    e(marks.by_symbol)
    f(recent.prices)
    let statuses = held.status
    if held.status.length > 1 { let more = map(one, held.status) }
    let each = map(fn(x: i64) => x + 1, held.status)
}
adaptor other serves held {
    b(held.status) #! type/type.mismatch EXPR-5
}
"#,
    );
}

/// SVC-52: "No member name is fixed", and item 3: it is "the only member
/// that the name of a served `publish` gives". GEN-19c: "Such a read binds
/// no candidate of `getattr_`" (SVC-10 item 3).
#[test]
fn another_member_of_a_publish_rejects() {
    let checked = publishes(
        r#"publish audit(event: Event)
publish other(event: Event)
adaptor journal serves audit {
    let a = audit.published #! local:name/adaptor.member SVC-10
    let b = audit.keys #! local:name/adaptor.member SVC-10
    let c = audit.requests #! local:name/adaptor.member SVC-10
    let d = audit.status #! local:name/adaptor.member SVC-10
    let e = other.event #! local:name/adaptor.member SVC-10
}
fn outside() { let a = audit.event } #! local:name/adaptor.member SVC-10
adaptor early{n: i64 = audit.event.length} serves audit { } #! local:name/adaptor.member SVC-10
"#,
    );
    assert!(
        checked.report.contains(
            "`audit` has no member `published`: a `publish` gives an adaptor `event`, as its \
             parameter is named"
        ),
        "{}",
        checked.report
    );
}

/// SVC-50 item 3 and SVC-52 item 3: "nothing is assigned to that name:
/// `audit = x` rejects", nor to its member. A native adaptor serves one
/// channel (SVC-30).
#[test]
fn nothing_is_assigned_for_a_publish() {
    publishes(
        r#"publish audit(event: Event)
publish held(status: result<channel_status, error>)
adaptor whole serves audit {
    audit = 1 #! local:type/adaptor.output SVC-50
}
adaptor member serves audit {
    audit.event = audit.event #! local:type/adaptor.output SVC-50
}
adaptor link serves held {
    held.status = held.status #! local:type/adaptor.output SVC-50
}
native adaptor outside serves audit #! local:type/adaptor.serves SVC-30
"#,
    );
}

/// SVC-43: no name of the body hides that of a served `publish`.
#[test]
fn no_binding_hides_a_served_publish() {
    publishes(
        r#"publish audit(event: Event)
adaptor option{audit: i64} serves audit { } #! local:name/adaptor.hides_served SVC-43
adaptor local serves audit {
    let audit = 1 #! local:name/adaptor.hides_served SVC-43
}
"#,
    );
}

/// SVC-35 and SVC-3b item 3: an adaptor serves a generic `publish` with
/// its own parameters or for given arguments, which the member's type has.
#[test]
fn a_generic_publish_is_served_as_any_interface_is() {
    publishes(
        r#"publish sent<T>(value: T)
publish ranged<T, const n: i64>(prices: list<T, n>)
fn numbers(x: dict<requestor_id, i64>) { }
fn lists(x: dict<requestor_id, list<f64, 3>>) { }
fn whatever<T>(x: dict<requestor_id, T>) { }
adaptor counts serves sent<i64> { numbers(sent.value) }
adaptor threes serves ranged<f64, 3> { lists(ranged.prices) }
adaptor every<T> serves sent<T> { whatever(sent.value) }
adaptor words serves sent<str> { numbers(sent.value) } #! type/type.mismatch EXPR-5
adaptor open serves sent { } #! local:type/adaptor.generics SVC-35
adaptor spare<T, U> serves sent<T> { } #! local:type/adaptor.generics SVC-35
test bound {
    bind every<i64>
    bind threes
}
"#,
    );
}

/// UNIT-2, SVC-10: a `publish` of another module is called, given and
/// served through an import or an alias.
#[test]
fn a_publish_of_another_module() {
    marked(&[
        (
            "journal.hgl",
            "module lib.journal\nexport publish audit(event: i64)\nexport publish noted(text: str)\n",
        ),
        (
            "m.hgl",
            r#"module m
use lib.journal as journal
use lib.journal::{ noted }
fn each(f: fn(i64), x: i64) { f(x) }
fn client(x: i64) {
    journal::audit(x)
    journal::audit{path: "b"}(x)
    each(journal::audit, x)
    noted("a")
}
fn taken(x: dict<requestor_id, i64>) { }
adaptor here serves journal::audit, noted {
    taken(journal::audit.event)
    let texts = noted.text
}
adaptor assigning serves journal::audit {
    journal::audit = 1 #! local:type/adaptor.output SVC-50
}
"#,
        ),
    ]);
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
/// and its shape is not judged, nor a member read of it.
#[test]
fn a_broken_publish_has_no_shape() {
    let checked = check_broken(&[(
        "m.hgl",
        "module m\npublish q(: str)\nadaptor a serves q { let x = q.text }\npublish u(x: i64) ->\n",
    )]);
    assert_eq!(checked.front_end_errors, 2, "{}", checked.report);
    assert!(checked.findings.is_empty(), "{}", checked.report);
}
