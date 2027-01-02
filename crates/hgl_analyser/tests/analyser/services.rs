//! Services, stage 1b (hgl-compiler#1995): what an interface declares and
//! what a client of one may write (SVC-2 to SVC-8, SVC-42). What an
//! adaptor may write is in [`super::adaptors`]'s tests. Channels, native
//! adaptors and `bind` are reported once each as not supported yet
//! (#1996). A word of the chapter used as a name is untouched (SVC-2
//! item 7, LEX-10).
//!
//! A finding is written `file:line:column category/code rule`. A source
//! with `#!` comments says what is reported of each line, and nothing
//! else is (`common::marked`).

use crate::common;

use common::{check_broken, marked, module};

/// No findings.
const NONE: [&str; 0] = [];

/// UNIT-11, CSVC-4, CSVC-6, CSVC-7, CSVC-23. Ordinary value code sees
/// the service types and both native conversions without an adaptor.
#[test]
fn service_types_and_id_conversions_are_in_the_prelude() {
    let checked = module(concat!(
        "const fn online(status: channel_status) -> bool => status == .connected\n",
        "const fn original(reply: response<str, i64>) -> str => reply.request\n",
        "const fn answer(reply: response<str, i64>) -> result<i64, error> => reply.outcome\n",
        "const fn labels(client: requestor_id, sent: request_id) -> tuple<str, str> =>\n",
        "    (convert<str>(client), convert<str>(sent))\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(checked.prelude_names("m"), NONE);
}

/// CSVC-6, CSVC-23. An ID has neither arithmetic nor order, and
/// converting one kind of ID to the other is forbidden.
#[test]
fn service_ids_have_distinct_types_and_limited_operations() {
    let checked = module(concat!(
        "const fn sum(a: request_id, b: request_id) -> request_id => a + b\n",
        "const fn before(a: requestor_id, b: requestor_id) -> bool => a < b\n",
        "const fn cast(a: request_id) -> requestor_id => convert<requestor_id>(a)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:63 operator/operator.no_candidate OPS-1",
            "m.hgl:3:64 operator/operator.no_candidate OPS-2",
            "m.hgl:4:49 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn the_chapters_words_stay_names() {
    // SVC-2 item 7: "`fn feed() -> i64` declares a function, and a
    // statement `feed(1)` calls one."
    let checked = module(concat!(
        "fn feed(request: i64) -> i64 => request\n",
        "fn channel(adaptor: i64) -> i64 => feed(adaptor)\n",
        "const fn bind(at: i64) -> i64 => at\n",
        "const fn serves() -> i64 {\n",
        "    let subscribe = bind(1)\n",
        "    return subscribe\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

// ---- Declarations (SVC-2, SVC-3 item 1, SVC-7 item 4) ----

/// SVC-2 items 1 to 3: a `feed` has no parameter and a result, a
/// `subscribe` a key and a result, and a `request` a request, a
/// `timeout` and a `response` of it.
#[test]
fn each_kind_of_service_has_its_own_shape() {
    marked(&[(
        "m.hgl",
        r#"module m
export feed ticks() -> i64
export subscribe quotes(symbol: str) -> f64
export request place{timeout: duration = 5s}(order: i64) -> response<i64, bool>
# Item 1.
feed asks(x: i64) -> i64 #! local:type/interface.form SVC-2
feed gives_none() #! local:type/interface.form SVC-2
# Item 2.
subscribe no_key() -> i64 #! local:type/interface.form SVC-2
subscribe two_keys(a: str, b: str) -> i64 #! local:type/interface.form SVC-2
subscribe no_stream(a: str) #! local:type/interface.form SVC-2
# Item 3: "A result of another type, or with another Req, rejects."
request other{timeout: duration = 1s}(value: i64) -> i64 #! local:type/interface.form SVC-2
request swapped{timeout: duration = 1s}(value: i64) -> response<str, i64> #! local:type/interface.form SVC-2
request no_request{timeout: duration = 1s}() -> response<i64, i64> #! local:type/interface.form SVC-2
request no_reply{timeout: duration = 1s}(value: i64) #! local:type/interface.form SVC-2
"#,
    )]);
}

/// SVC-2 item 5: "The parameter in parentheses is a plain one: it has no
/// `const`, `var` or `ref` mark and no default, and is no pack and takes
/// no function."
#[test]
fn the_parameter_of_a_service_is_a_plain_one() {
    marked(&[(
        "m.hgl",
        r#"module m
subscribe marked_const(const a: str) -> i64 #! local:type/interface.form SVC-2
subscribe marked_ref(ref a: str) -> i64 #! local:type/interface.form SVC-2
subscribe defaulted(a: str = "x") -> i64 #! local:type/interface.form SVC-2
subscribe packed(a: ...str) -> i64 #! local:type/interface.form SVC-2
subscribe called(a: fn(i64) -> i64) -> i64 #! local:type/interface.form SVC-2
request sent{timeout: duration = 1s}(const a: i64) -> response<i64, i64> #! local:type/interface.form SVC-2
"#,
    )]);
}

/// SVC-2 item 5, SVC-3 item 1: "a `request` no other than `timeout`",
/// and "an interface that declares a configuration parameter of that
/// name [`path`] rejects".
#[test]
fn a_service_declares_no_option_but_a_timeout() {
    marked(&[(
        "m.hgl",
        r#"module m
feed sized{n: i64 = 1}() -> i64 #! local:type/interface.form SVC-2
subscribe deep{depth: i64 = 1}(key: str) -> i64 #! local:type/interface.form SVC-2
feed timed{timeout: duration = 1s}() -> i64 #! local:type/interface.form SVC-2
request more{timeout: duration = 1s, depth: i64 = 1}(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-2
feed placed{path: str = "x"}() -> i64 #! local:type/interface.form SVC-3
request sent{timeout: duration = 1s, path: str = "x"}(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-3
"#,
    )]);
}

/// SVC-7 item 4: "A `request` that declares no `timeout`, one of another
/// type, or one with no default rejects. A `timeout` of zero or less
/// rejects: a declared default where it is declared".
#[test]
fn a_request_declares_a_timeout_with_a_default_above_zero() {
    marked(&[(
        "m.hgl",
        r#"module m
const SLOW: duration = 0s
const FAST: duration = 2s
request quick(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-7
request counted{timeout: i64 = 1}(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-7
request open{timeout: duration}(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-7
request zero{timeout: duration = 0s}(value: i64) -> response<i64, i64> #! local:type/service.timeout SVC-7
request less{timeout: duration = -1s}(value: i64) -> response<i64, i64> #! local:type/service.timeout SVC-7
request named{timeout: duration = SLOW}(value: i64) -> response<i64, i64> #! local:type/service.timeout SVC-7
request fine{timeout: duration = FAST}(value: i64) -> response<i64, i64>
request marked{const timeout: duration = 1s}(value: i64) -> response<i64, i64>
"#,
    )]);
}

/// SVC-7 item 4, UNIT-8: check computed defaults even without a client.
#[test]
fn a_timeout_computed_by_a_value_function_is_checked_at_declaration() {
    let checked = module(concat!(
        "const fn zero() -> duration => 0s\n",
        "const fn positive() -> duration => 1s\n",
        "request ask{timeout: duration = zero()}(x: i64) -> response<i64, i64>\n",
        "request wait_for{timeout: duration = positive()}(x: i64) -> response<i64, i64>\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:33 local:type/service.timeout SVC-7"],
        "{}",
        checked.report
    );
}

/// ERR-9: a declaration the parser could not read whole is reported once,
/// and its shape is not judged.
#[test]
fn a_broken_declaration_has_no_shape() {
    let checked = check_broken(&[(
        "m.hgl",
        "module m\nsubscribe q(: str) -> i64\nrequest t{timeout duration = 1s}(v: i64) -> \
         response<i64, i64>\nfeed u() ->\n",
    )]);
    assert_eq!(checked.front_end_errors, 3, "{}", checked.report);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// SVC-2 item 6: an interface "is private unless exported, as a function
/// is (UNIT-3). Its name is a declaration's (UNIT-5, UNIT-12)."
#[test]
fn an_interface_is_named_and_exported_as_a_function_is() {
    marked(&[
        (
            "market.hgl",
            r#"module lib.market
export feed ticks() -> i64
feed hidden() -> i64
"#,
        ),
        (
            "app.hgl",
            r#"module app.x
use lib.market as market
use lib.market::{ ticks }
use lib.market::{ hidden } #! module/import.private UNIT-2
fn read() -> i64 => market::ticks()
fn named() -> i64 => ticks()
fn peeked() -> i64 => market::hidden() #! module/import.private UNIT-2
feed twice() -> i64
fn twice() -> i64 => 3 #! name/name.duplicate UNIT-12
"#,
        ),
    ]);
}

// ---- The type of a key and of a request (SVC-42) ----

/// Structs the type rules are read against.
const PAIRS: &str = "module m\nstruct Pair { a: i64\n b: i64 }\nstruct Priced { p: f64 }\n";

/// SVC-42 items 1 to 3, 6: a type that is its own atomic and `atomic<V>`
/// are admitted; an `f64` is a request and no key; and a result is not
/// narrowed.
#[test]
fn keys_and_requests_are_one_atomic_argument() {
    let text = format!(
        "{PAIRS}{}",
        r#"enum Side { buy = 0, sell = 1 }
subscribe by_side(key: Side) -> i64
subscribe held(key: atomic<Pair>) -> i64
subscribe nested(key: atomic<list<Pair>>) -> Priced
request summed{timeout: duration = 1s}(pair: atomic<Pair>) -> response<atomic<Pair>, i64>
request quote{timeout: duration = 1s}(price: f64) -> response<f64, Pair>
request priced{timeout: duration = 1s}(order: atomic<Priced>) -> response<atomic<Priced>, i64?>
feed window() -> rolling_window<f64, 5>
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// SVC-42 item 4: "A key whose value type no set is written with has the
/// code a `set` of that type has", and any other type that is not one
/// atomic argument rejects, with the chapter's own rejections among
/// them.
#[test]
fn a_key_of_another_type_rejects_where_it_is_declared() {
    let text = format!(
        "{PAIRS}{}",
        r#"subscribe priced(key: f64) -> f64 #! type/key.unstable SVC-42
subscribe inside(key: atomic<Priced>) -> f64 #! type/key.unstable SVC-42
subscribe maybe(key: str?) -> f64 #! type/nullable.key SVC-42
subscribe within(key: atomic<Pair?>) -> f64 #! type/nullable.key SVC-42
subscribe windowed(key: rolling_window<i64, 5>) -> f64 #! type/type.not_ordinary SVC-42
subscribe signalled(key: signal) -> f64 #! type/type.not_ordinary SVC-42
subscribe twice(key: atomic<list<atomic<Pair>>>) -> f64 #! type/type.not_ordinary TYPE-9
subscribe split(key: Pair) -> i64 #! local:type/interface.parameter SVC-42
subscribe absent(key: atomic<Pair>?) -> i64 #! local:type/interface.parameter SVC-42
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// SVC-42 item 4: "A request whose value type is a `T?`, `i64?` or
/// `atomic<Pair?>`, rejects", and so does one that is not atomic.
#[test]
fn a_request_of_another_type_rejects_where_it_is_declared() {
    let text = format!(
        "{PAIRS}{}",
        r#"request parts{timeout: duration = 1s}(pair: Pair) -> response<Pair, i64> #! local:type/interface.parameter SVC-42
request maybe{timeout: duration = 1s}(value: i64?) -> response<i64?, i64> #! local:type/interface.parameter SVC-42
request within{timeout: duration = 1s}(value: atomic<Pair?>) -> response<atomic<Pair?>, i64> #! local:type/interface.parameter SVC-42
request absent{timeout: duration = 1s}(value: atomic<Pair>?) -> response<atomic<Pair>?, i64> #! local:type/interface.parameter SVC-42; type/type.not_ordinary TYPE-14
request ask{timeout: duration = 1s}(w: rolling_window<f64, 5>) -> response<rolling_window<f64, 5>, i64> #! local:type/interface.parameter SVC-42
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// SVC-42 item 5: "Each instantiation is tested, wherever a call, a
/// `serves` or a `bind` gives its arguments ... A type that is another
/// whatever the arguments ... rejects where it is declared."
#[test]
fn a_generic_key_is_tested_in_each_instantiation() {
    let text = format!(
        "{PAIRS}{}",
        r#"subscribe table<K, V>(key: K) -> V
subscribe tupled<T>(key: atomic<tuple<T, i64>>) -> i64
subscribe always<T>(key: atomic<tuple<T, f64>>) -> f64 #! type/key.unstable SVC-42
subscribe named<N, V>(name: N) -> V
fn quiet<R>(x: i64) -> R { when valid(x) { } }
fn plain(k: str) -> i64 => table<str, i64>(k)
fn written(k: f64) -> i64 => table<f64, i64>(k) #! type/key.unstable SVC-42
fn inferred(k: f64) -> i64 => table(k) #! type/key.unstable SVC-42
fn composite(k: Pair) -> i64 => table<Pair, i64>(k) #! local:type/interface.parameter SVC-42
fn deeper(k: atomic<tuple<f64, i64>>) -> i64 => tupled<f64>(k) #! type/key.unstable SVC-42
fn given(ks: list<f64>) -> list<i64> => map(named<f64, i64>, ks) #! type/key.unstable SVC-42
adaptor unstable serves table<f64, i64> { table = quiet(1) } #! type/key.unstable SVC-42
adaptor whole serves table<Pair, i64> { table = quiet(1) } #! local:type/interface.parameter SVC-42
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// SVC-42 item 5 with GEN-7: a generic function that passes its own
/// parameter on is tested in each instance of it, at any depth.
#[test]
fn a_generic_key_is_tested_through_a_generic_caller() {
    marked(&[(
        "m.hgl",
        r#"module m
subscribe table<K, V>(key: K) -> V
fn wrap<K>(k: K) -> i64 => table<K, i64>(k)
fn outer<K>(k: K) -> i64 => wrap(k)
fn good(k: str) -> i64 => outer(k)
fn bad(k: f64) -> i64 => outer(k) #! type/key.unstable SVC-42
"#,
    )]);
}

/// SVC-42 items 1 and 2 with TYPE-12: "A dictionary's value and the
/// argument of `delta` are any type", so a delta that is a type of its
/// own is a key and a request whatever it is of.
#[test]
fn a_delta_of_any_type_is_an_ordinary_key() {
    let text = format!(
        "{PAIRS}{}",
        r#"subscribe changed(key: delta<atomic<list<i64>?>>) -> i64
request sent{timeout: duration = 1s}(value: delta<atomic<list<i64>?>>) -> response<delta<atomic<list<i64>?>>, i64>
subscribe inside(key: atomic<list<delta<atomic<list<i64>?>>>>) -> i64
subscribe windowed(key: atomic<dict<str, rolling_window<i64, 5>>>) -> i64 #! type/type.not_ordinary TYPE-9
subscribe unstable(key: delta<atomic<list<f64>?>>) -> i64 #! type/key.unstable SVC-42
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// SVC-42 item 5 with TYPE-16: a delta of a generic parameter "stays as
/// written until T is known", so whether it is atomic is each
/// instantiation's.
#[test]
fn a_delta_of_a_generic_parameter_is_tested_in_each_instantiation() {
    let text = format!(
        "{PAIRS}{}",
        r#"subscribe changed<T>(key: delta<T>) -> i64
subscribe arrived<T>(key: delta<atomic<T>>) -> i64
request sent<T>{timeout: duration = 1s}(value: delta<T>) -> response<delta<T>, i64>
fn scalar(k: i64) -> i64 => changed<i64>(k) + arrived<i64>(k)
fn sent_scalar(k: i64) -> result<i64, error> => sent<i64>(k).outcome
fn listed(k: delta<list<i64>>) -> i64 => changed<list<i64>>(k)
fn unstable(k: f64) -> i64 => changed<f64>(k) #! type/key.unstable SVC-42
fn paired(k: delta<tuple<i64, i64>>) -> i64 => changed<tuple<i64, i64>>(k)
fn widened(k: tuple<i64?, i64?>) -> i64 => changed<tuple<i64, i64>>(k)
fn unstable_part(k: delta<tuple<f64, i64>>) -> i64 => changed<tuple<f64, i64>>(k) #! type/key.unstable SVC-42
fn whole(k: Pair) -> i64 => arrived<Pair>(k) #! local:type/interface.parameter SVC-42
"#
    );
    marked(&[("m.hgl", &text)]);
}

/// GEN-13: a key too large to be read is reported, and is not taken for
/// one that holds no `f64`.
#[test]
fn a_key_past_the_instance_bound_is_reported() {
    let types = vec!["i64"; 5_000].join(", ");
    let text = format!(
        "module m\nstruct Pick<const i: i64, ...Ts> {{ value: Ts[i] }}\n\
         subscribe wide(key: atomic<Pick<0, f64, {types}>>) -> i64 #! type/generic.instance_limit GEN-13\n\
         subscribe few(key: atomic<Pick<0, f64, i64>>) -> i64 #! type/key.unstable SVC-42\n\
         request sent{{timeout: duration = 1s}}(value: atomic<Pick<0, f64, i64>>) -> response<atomic<Pick<0, f64, i64>>, i64>\n"
    );
    marked(&[("m.hgl", &text)]);
}

/// TYPE-10, OPS-1: a size in an interface's header is checked as one in a
/// function's is.
#[test]
fn a_size_in_an_interfaces_header_is_checked() {
    marked(&[(
        "m.hgl",
        r#"module m
fn plain(x: list<i64, 6us // 2>) -> i64 => 1 #! operator/operator.no_candidate OPS-1
feed held() -> list<i64, 6us // 2> #! operator/operator.no_candidate OPS-1
subscribe key(k: atomic<list<i64, 6us // 2>>) -> i64 #! operator/operator.no_candidate OPS-1
request option{timeout: duration = 1s}(k: atomic<list<i64, 6us // 2>>) -> response<atomic<list<i64, 6us // 2>>, i64> #! operator/operator.no_candidate OPS-1; operator/operator.no_candidate OPS-1
feed free<T>() -> i64
adaptor served serves free<list<i64, 6us // 2>> { free = 1 } #! operator/operator.no_candidate OPS-1
adaptor chosen{n: list<i64, 6us // 2>} serves free<i64> { free = 1 } #! operator/operator.no_candidate OPS-1
"#,
    )]);
}

/// SVC-2 item 3, ERR-9: a result that is no `response`, or one of
/// another Req, rejects whatever a size in it is, and a part that is not
/// read is reported alone.
#[test]
fn a_size_hides_no_other_result_of_a_request() {
    marked(&[(
        "m.hgl",
        r#"module m
request quotient{timeout: duration = 1s}(x: i64) -> list<i64, 6us // 2us> #! local:type/interface.form SVC-2
request unread{timeout: duration = 1s}(x: i64) -> list<i64, (2h * 0.5) // 1h> #! local:type/interface.form SVC-2
request other{timeout: duration = 1s}(x: i64) -> response<atomic<list<i64, (2h * 0.5) // 1h>>, i64> #! local:type/interface.form SVC-2
request element{timeout: duration = 1s}(x: atomic<list<str, 1>>) -> response<atomic<list<i64, (2h * 0.5) // 1h>>, i64> #! local:type/interface.form SVC-2
request open<const N: i64>{timeout: duration = 1s}(x: atomic<list<i64, N>>) -> response<atomic<list<i64, 3>>, i64> #! local:type/interface.form SVC-2
request longer{timeout: duration = 1s}(x: atomic<list<i64, 3>>) -> response<atomic<list<i64, 9us // 2us>>, i64> #! local:type/interface.form SVC-2
request sized{timeout: duration = 1s}(x: atomic<list<i64, 3>>) -> response<atomic<list<i64, 6us // 2us>>, i64>
request may_be{timeout: duration = 1s}(x: atomic<list<i64, 1>>) -> response<atomic<list<i64, (2h * 0.5) // 1h>>, i64>
request missing{timeout: duration = 1s}(x: atomic<Missing>) -> response<i64, i64> #! name/name.unknown UNIT-10
"#,
    )]);
}

/// MESH-1, GEN-40, ERR-9: the warning at a mesh's key does not hide that a
/// key takes no default. An error inside a result does hide that the result
/// is of no fallible type.
#[test]
fn an_error_and_no_warning_hides_the_form_of_an_interface() {
    let checked = module(concat!(
        "abstract struct Instrument { id: str }\n",
        "struct Option : Instrument {}\n",
        "mesh defaulted(what: atomic<Instrument> with key {.id} = Option(id: \"a\")) -> result<i64, error>\n",
        "impl fn defaulted(what: atomic<Option>) -> result<i64, error> => ok(1)\n",
        "mesh missing(k: str) -> Missing\n",
    ));
    // What is said of the default itself is not this test's.
    let mut found = checked.summary();
    found.retain(|line| line.starts_with("m.hgl:4:16 ") || line.starts_with("m.hgl:6:"));
    assert_eq!(
        found,
        [
            "m.hgl:4:16 warning/mesh.key_struct GEN-40",
            "m.hgl:4:16 local:type/interface.form MESH-1",
            "m.hgl:6:25 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
}

// ---- Clients (SVC-3 to SVC-7) ----

/// The interfaces the client tests call.
const SERVICES: &str = r#"module m
struct Pair { a: i64
 b: i64 }
feed limit() -> i64
subscribe quotes(symbol: str) -> f64
subscribe latest<T>(key: str) -> T
request place{timeout: duration = 5s}(order: atomic<Pair>) -> response<atomic<Pair>, i64>
request doubled{timeout: duration = 1s}(value: i64) -> response<i64, i64>
feed pick<const n: i64>() -> list<i64, n>
const VENUE: str = "venue.b"
const SLOW: duration = 0s
"#;

/// Checks `text` after [`SERVICES`], as [`marked`] does.
#[track_caller]
fn clients(text: &str) {
    marked(&[("m.hgl", &format!("{SERVICES}{text}"))]);
}

/// SVC-3 items 1, 3 and 5, SVC-3b item 1, SVC-4, SVC-5 and SVC-7 items
/// 1, 3 and 4: a call of a service is a temporal function's call, with
/// its options in braces, and has the type its declaration gives it.
#[test]
fn a_service_is_called_as_a_temporal_function() {
    clients(
        r#"fn shared() -> i64 => limit()
fn keyed(s: str) -> f64 => quotes(s)
fn constant() -> f64 => quotes(symbol: "ABC")
fn outcome(o: atomic<Pair>) -> result<i64, error> => place(o).outcome
fn request_of(o: atomic<Pair>) -> atomic<Pair> => place(o).request
fn whole(v: i64) -> response<i64, i64> => doubled(v)
fn generic(s: str) -> f64 => latest<f64>(s)
fn resolved(s: str) -> f64 => latest(s)
fn placed(s: str) -> f64 => latest<f64>{path: "b"}(s)
fn at_constant(s: str) -> f64 => quotes{path: VENUE}(s)
fn hurried(v: i64) -> result<i64, error> => doubled{timeout: 2s, path: "x"}(v).outcome
fn sized() -> list<i64, 3> => pick<3>()
fn fixed(v: i64, const wait: duration) -> result<i64, error> => doubled{timeout: wait}(v).outcome
fn chosen(c: bool, s: str) -> f64 => if c { quotes(s) } else { 0.0 }
fn nested() -> result<i64, error> => doubled(ok_value(doubled(limit()).outcome)).outcome
"#,
    );
}

/// SVC-3 item 5: the argument "is checked as a call's is (EXPR-2)".
#[test]
fn the_argument_of_a_service_is_checked_as_a_calls_is() {
    clients(
        r#"fn missing() -> f64 => quotes() #! type/argument.missing EXPR-2
fn wrong(x: i64) -> f64 => quotes(x) #! type/type.mismatch EXPR-5
fn extra(x: i64) -> i64 => limit(x) #! type/argument.unexpected EXPR-2
fn misnamed(s: str) -> f64 => quotes(sym: s) #! name/argument.unknown EXPR-2; type/argument.missing EXPR-2
fn text() -> str => limit() #! type/type.mismatch EXPR-5
fn option(s: str) -> f64 => quotes{host: "h"}(s) #! name/argument.unknown EXPR-2
fn untimed() -> i64 => limit{timeout: 1s}() #! name/argument.unknown EXPR-2
"#,
    );
}

/// SVC-3 item 5: "In value code and in a hook it rejects (`call.role`)."
#[test]
fn a_service_is_called_in_composition_only() {
    clients(
        r#"const fn direct() -> i64 => limit() #! function-kind/call.role FN-3
fn hook(x: i64) -> i64 {
    when valid(x) { return x + limit() } #! function-kind/call.role FN-3
}
test asserted {
    assert limit() == 3 #! function-kind/call.role TST-3
}
"#,
    );
}

/// SVC-3 item 2: "A `path` is a `str` and a compile-time constant ... A
/// value known only when the graph is built, a `const` parameter among
/// them, rejects."
#[test]
fn a_path_is_a_compile_time_constant() {
    clients(
        r#"const fn named(a: str) -> str => a
fn parameter(s: str, const p: str) -> f64 => quotes{path: p}(s) #! local:phase/service.path SVC-3
fn connection(s: str, p: str) -> f64 => quotes{path: p}(s) #! phase/connection.as_constant FN-3
fn called(s: str) -> f64 => quotes{path: named("x")}(s) #! local:phase/service.path SVC-3
fn other(s: str) -> f64 => quotes{path: 5}(s) #! type/type.mismatch EXPR-5
fn joined(s: str) -> f64 => quotes{path: VENUE + ".x"}(s)
"#,
    );
}

/// SVC-7 item 4: a call's `timeout` "is never a connection ... and a
/// connection given to it rejects ... A `timeout` of zero or less
/// rejects ... a call's where the call is checked".
#[test]
fn a_calls_timeout_is_fixed_and_above_zero() {
    clients(
        r#"fn connection(v: i64, wait: duration) -> result<i64, error> => doubled{timeout: wait}(v).outcome #! phase/connection.as_constant FN-3
fn zero(v: i64) -> result<i64, error> => doubled{timeout: 0s}(v).outcome #! local:type/service.timeout SVC-7
fn less(v: i64) -> result<i64, error> => doubled{timeout: -1s}(v).outcome #! local:type/service.timeout SVC-7
fn constant(v: i64) -> result<i64, error> => doubled{timeout: SLOW}(v).outcome #! local:type/service.timeout SVC-7
fn generic<const W: duration>(v: i64) -> result<i64, error> => doubled{timeout: W}(v).outcome
fn instance(v: i64) -> result<i64, error> => generic<1s>(v)
fn instances(v: i64) -> result<i64, error> => generic<0s>(v) #! local:type/service.timeout SVC-7
"#,
    );
}

/// SVC-7 item 4: a declared `timeout` a generic argument decides is
/// judged where a call or a reference leaves the option out, and in each
/// instance of a generic caller (GEN-7).
#[test]
fn an_omitted_timeout_is_judged_with_the_generic_arguments() {
    clients(
        r#"request held<const W: duration>{timeout: duration = W}(x: i64) -> response<i64, i64>
request less<const W: duration>{timeout: duration = W - 1s}(x: i64) -> response<i64, i64>
request hurried{timeout: duration = 0s}(x: i64) -> response<i64, i64> #! local:type/service.timeout SVC-7
request ever<T>{timeout: duration = 0s}(x: T) -> response<T, i64> #! local:type/service.timeout SVC-7
fn long_held(x: i64) -> result<i64, error> => held<1s>(x).outcome
fn long_less(x: i64) -> result<i64, error> => less<2s>(x).outcome
fn short(x: i64) -> result<i64, error> => held<0s>(x).outcome #! local:type/service.timeout SVC-7
fn shorter(x: i64) -> result<i64, error> => less<1s>(x).outcome #! local:type/service.timeout SVC-7
fn given(x: i64) -> result<i64, error> => held<0s>{timeout: 1s}(x).outcome
fn declared(x: i64) -> result<i64, error> => ever<i64>(x).outcome
fn wrap<const W: duration>(x: i64) -> result<i64, error> => held<W>(x).outcome
fn outer<const W: duration>(x: i64) -> result<i64, error> => wrap<W>(x)
fn good(x: i64) -> result<i64, error> => outer<1s>(x)
fn bad(x: i64) -> result<i64, error> => outer<0s>(x) #! local:type/service.timeout SVC-7
fn mapped(xs: list<i64>) -> list<response<i64, i64>> => map(held<1s>, xs)
fn hasty(xs: list<i64>) -> list<response<i64, i64>> => map(held<0s>, xs) #! local:type/service.timeout SVC-7
fn patient(xs: list<i64>) -> list<response<i64, i64>> => map(held<0s>{timeout: 1s}, xs)
"#,
    );
}

/// SVC-7 item 4, OPS-1, OPS-10, OPS-13: a `timeout` worked out from a
/// generic argument is judged by its value, a remainder and a quotient
/// among them.
#[test]
fn an_omitted_timeout_is_worked_out() {
    clients(
        r#"request rest<const W: duration>{timeout: duration = W % 1s}(x: i64) -> response<i64, i64>
request half<const W: duration>{timeout: duration = W / 2}(x: i64) -> response<i64, i64>
request count<const W: duration>{timeout: duration = 1s * (W // 1s)}(x: i64) -> response<i64, i64>
request nothing{timeout: duration = 2s % 1s}(x: i64) -> response<i64, i64> #! local:type/service.timeout SVC-7
fn below_positive(x: i64) -> result<i64, error> => rest<500ms>(x).outcome
fn below_negative(x: i64) -> result<i64, error> => rest<-1ms>(x).outcome
fn whole(x: i64) -> result<i64, error> => rest<1s>(x).outcome #! local:type/service.timeout SVC-7
fn halved(x: i64) -> result<i64, error> => half<3us>(x).outcome
fn to_even(x: i64) -> result<i64, error> => half<1us>(x).outcome #! local:type/service.timeout SVC-7
fn once(x: i64) -> result<i64, error> => count<1500ms>(x).outcome
fn none(x: i64) -> result<i64, error> => count<999ms>(x).outcome #! local:type/service.timeout SVC-7
fn wrap<const W: duration>(x: i64) -> result<i64, error> => rest<W>(x).outcome
fn good(x: i64) -> result<i64, error> => wrap<1500ms>(x)
fn bad(x: i64) -> result<i64, error> => wrap<2s>(x) #! local:type/service.timeout SVC-7
"#,
    );
}

/// SVC-3 item 1, EXPR-10: braces give the option `path`, and parentheses
/// a key of that name.
#[test]
fn a_key_named_path_is_not_the_option() {
    clients(
        r#"subscribe at(path: str) -> i64
subscribe by<const path: str>(key: str) -> i64
fn placed(s: str) -> i64 => at{path: "venue"}(s)
fn both(s: str) -> i64 => at{path: "venue"}(path: s)
fn named(s: str) -> i64 => at(path: s)
fn missing() -> i64 => at{path: "venue"}() #! type/argument.missing EXPR-2
fn varying(s: str) -> i64 => at{path: s}(s) #! phase/connection.as_constant FN-3
fn twice(s: str) -> i64 => at{path: "a", path: "b"}(s) #! name/argument.duplicate EXPR-2
fn option(s: str) -> i64 => quotes_at(path: s) #! name/argument.unknown FN-18; type/argument.missing EXPR-2
subscribe quotes_at(symbol: str) -> i64
fn mapped(ss: list<str>) -> list<i64> => map(at{path: "venue"}, ss)
fn generic(s: str) -> i64 => by<"k">{path: "venue"}(s)
fn by_name(s: str) -> i64 => by(s, path: "k")
fn callback(f: fn(path: str) -> i64, s: str) -> i64 => f(path: s)
fn passed(s: str) -> i64 => callback(at{path: "venue"}, s)
"#,
    );
}

/// SVC-3b item 7: "A call ... whose generic arguments do not meet an
/// interface's `requires` rejects as a call of such a function does."
#[test]
fn a_call_meets_the_requires_of_an_interface() {
    clients(
        r#"subscribe number<T>(k: str) -> T requires T in {i64, f64}
fn met(k: str) -> i64 => number<i64>(k)
fn unmet(k: str) -> str => number<str>(k) #! constraint/requires.unmet GEN-3
fn unknown<T>(k: str) -> T => number<T>(k) #! constraint/requires.unmet GEN-7
fn known<T>(k: str) -> T requires T in {i64, f64} => number<T>(k)
"#,
    );
}

/// `eval` runs a graph that calls a service, and a service itself, as it
/// does a temporal function. What serves one is `bind`'s (#1996).
#[test]
fn a_test_evaluates_a_client() {
    clients(
        r#"fn priced(s: str) -> f64 => quotes(s)
test evaluated {
    assert eval priced(s: ["x"]) == [_]
    assert eval limit() == [_]
}
"#,
    );
}

// ---- A service as a function (SVC-3a) ----

/// GEN-7, SVC-3a, SVC-7: a request callback fixes its timeout when wired.
#[test]
fn request_callback_rejects_a_temporal_timeout_in_an_instance() {
    clients(
        r#"operator delay_of<T>(seed: T) -> duration
impl fn delay_of(seed: i64) -> duration {
    when { return 2s }
}
fn send_once(f: fn(i64) -> response<i64, i64>, v: i64) -> result<i64, error> => f(v).outcome
fn timed<T>(const seed: T, v: i64) -> result<i64, error> requires delay_of(T) -> duration {
    let wait = delay_of(seed)
    return send_once(doubled{timeout: wait}, v)
}
export fn live(v: i64) -> result<i64, error> => timed(1, v) #! phase/connection.as_constant SVC-7
"#,
    );
}

/// SVC-3a items 1 to 3: a service "fits a function type (FN-17) and is
/// given where a function is taken", by its name or with its options in
/// braces after it.
#[test]
fn a_service_is_given_where_a_function_is_taken() {
    clients(
        r#"fn once(f: fn(str) -> f64, s: str) -> f64 => f(s)
fn by_name(f: fn(symbol: str) -> f64, s: str) -> f64 => f(symbol: s)
fn source(f: fn() -> i64) -> i64 => f()
fn sending(f: fn(atomic<Pair>) -> response<atomic<Pair>, i64>, o: atomic<Pair>) -> result<i64, error> => f(o).outcome
fn given_a(s: str) -> f64 => once(quotes, s)
fn given_b(s: str) -> f64 => by_name(quotes, s)
fn given_c() -> i64 => source(limit)
fn given_d(o: atomic<Pair>) -> result<i64, error> => sending(place, o)
fn given_e(ss: list<str>) -> list<f64> => map(quotes, ss)
fn given_f(ss: list<str>) -> list<f64> => map(quotes{path: "venue.b"}, ss)
fn given_g(s: str) -> f64 => once(latest<f64>{path: VENUE}, s)
fn given_h(vs: list<i64>) -> list<response<i64, i64>> => map(doubled{timeout: 3s, path: "b"}, vs)
"#,
    );
}

/// SVC-3a items 3 and 4: what a call's options are held to holds for a
/// reference's, and a service rejects "where `const fn(...)` is expected
/// ... (`type.mismatch`, FN-17a)", with options written or not.
#[test]
fn a_reference_to_a_service_is_held_to_its_rules() {
    clients(
        r#"fn valued(f: const fn(str) -> f64, s: str) -> f64 => f(s)
fn counted(f: fn(i64) -> f64, x: i64) -> f64 => f(x)
fn plain{n: i64 = 1}(x: i64) -> f64 => 1.0
fn given_a(s: str) -> f64 => valued(quotes, s) #! type/type.mismatch FN-17
fn given_b(s: str) -> f64 => valued(quotes{path: "b"}, s) #! type/type.mismatch FN-17
fn given_c(x: i64) -> f64 => counted(quotes, x) #! type/type.mismatch FN-17
fn given_d(ss: list<str>, const p: str) -> list<f64> => map(quotes{path: p}, ss) #! local:phase/service.path SVC-3
fn given_e(ss: list<str>, p: str) -> list<f64> => map(quotes{path: p}, ss) #! phase/connection.as_constant SVC-3
fn given_f(vs: list<i64>) -> list<response<i64, i64>> => map(doubled{timeout: 0s}, vs) #! local:type/service.timeout SVC-7
fn given_g(ss: list<str>) -> list<f64> => map(quotes{host: "x"}, ss) #! name/argument.unknown EXPR-2
fn given_h(ss: list<str>) -> list<f64> => map(quotes{path: "x", path: "y"}, ss) #! name/argument.duplicate EXPR-2
fn given_i(x: i64) -> f64 => counted(plain{n: 2}, x) #! type/function.argument FN-17
"#,
    );
}

/// SVC-3a item 3: a reference "is written only as such an argument", and
/// a service's name is no value. SVC-3a item 5: "A channel is given to no
/// parameter".
#[test]
fn a_service_is_no_value_and_a_channel_no_argument() {
    clients(
        r#"channel wire(send: i64) -> i64
fn once(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
fn named() -> i64 {
    let q = quotes #! type/function.value FN-17
    return 1
}
fn given(x: i64) -> i64 => once(wire, x) #! local:type/service.reference SVC-3a
"#,
    );
}

/// SVC-3a item 3: only a service is given with options, and a function
/// parameter is none, whatever is given for it.
#[test]
fn a_function_parameter_is_given_no_options() {
    clients(
        r#"fn take(f: fn() -> i64) -> i64 => f()
fn plain(g: fn() -> i64) -> i64 => take(g)
fn forward(g: fn() -> i64) -> i64 => take(g{path: "x"}) #! type/function.argument FN-17
fn each(g: fn(i64) -> i64, xs: list<i64>) -> list<i64> => map(g{path: "x"}, xs) #! type/function.argument FN-17
fn used() -> i64 => plain(limit)
"#,
    );
}

/// SVC-2 item 3, TYPE-10: a size worked out through a fraction is
/// compared by its value.
#[test]
fn a_size_through_a_fraction_is_compared() {
    marked(&[(
        "m.hgl",
        r#"module m
request one{timeout: duration = 1s}(x: atomic<list<i64, 1>>) -> response<atomic<list<i64, (2h * 0.5) // 1h>>, i64>
request two{timeout: duration = 1s}(x: atomic<list<i64, 2>>) -> response<atomic<list<i64, (2h * 0.5) // 1h>>, i64> #! local:type/interface.form SVC-2
"#,
    )]);
}

/// SVC-7 item 4, OPS-1: a `timeout` that scales a generic argument by a
/// fraction is judged by its value.
#[test]
fn a_timeout_scaled_by_a_fraction_is_judged() {
    clients(
        r#"request r<const W: duration>{timeout: duration = W * 0.5}(x: i64) -> response<i64, i64>
fn zero(x: i64) -> result<i64, error> => r<0s>(x).outcome #! local:type/service.timeout SVC-7
fn two(x: i64) -> result<i64, error> => r<2s>(x).outcome
"#,
    );
}
