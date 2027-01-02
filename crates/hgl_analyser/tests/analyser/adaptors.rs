//! Services, stage 1b (hgl-compiler#1995): what an adaptor serves, reads
//! and assigns (SVC-3b, SVC-9, SVC-10, SVC-35, SVC-38, SVC-43). What a
//! client may write is in [`super::services`]'s tests.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::{example_modules, marked};
use hgl_analyser::hir::ValueCategory;

/// The interfaces the adaptors serve.
const SERVICES: &str = r#"module m
struct Pair { a: i64
 b: i64 }
feed limit() -> i64
subscribe scaled(key: i64) -> i64
subscribe held(key: atomic<Pair>) -> f64
subscribe latest<T>(key: str) -> T
request doubled{timeout: duration = 1s}(value: i64) -> response<i64, i64>
request place{timeout: duration = 5s}(order: atomic<Pair>) -> response<atomic<Pair>, str>
fn quiet<R>(x: i64) -> R { when valid(x) { } }
const fn tenfold(keys: set<i64>) -> dict<i64, i64> {
    var entries: dict<i64, i64> = {:}
    for key in keys { entries[key] = key * 10 }
    return entries
}
"#;

/// Checks `text` after [`SERVICES`], as [`marked`] does.
#[track_caller]
fn adaptors(text: &str) {
    marked(&[("m.hgl", &format!("{SERVICES}{text}"))]);
}

// ---- The chapter's module ----

/// The chapter's `examples.services.desk`.
fn desk() -> String {
    example_modules()
        .into_iter()
        .find(|sample| sample.text.starts_with("module examples.services.desk"))
        .expect("the specification has the module")
        .text
}

#[test]
fn the_chapters_desk_is_accepted() {
    marked(&[("desk.hgl", &desk())]);
}

/// The chapter's rejections after `desk` that stage 1b judges, each made
/// of the module by one change.
#[test]
fn the_chapters_changes_to_desk_reject() {
    let desk = desk();
    let added = format!(
        "{desk}{}",
        r#"fn hurried(value: i64, wait: duration) -> result<i64, error> => doubled{timeout: wait}(value).outcome #! phase/connection.as_constant FN-3
fn stalled(value: i64) -> result<i64, error> => doubled{timeout: 0s}(value).outcome #! local:type/service.timeout SVC-7
export subscribe priced(key: f64) -> f64 #! type/key.unstable SVC-42
export request quick(value: i64) -> response<i64, i64> #! local:type/interface.form SVC-7
export request other{timeout: duration = 1s}(value: i64) -> i64 #! local:type/interface.form SVC-2
const fn direct() -> i64 => limit() #! function-kind/call.role FN-3
"#
    );
    marked(&[("desk.hgl", &added)]);

    let limit = "    limit = 100\n";
    assert_eq!(desk.matches(limit).count(), 1);
    // "a second `scaled = ...` in `desk`"
    let twice = "    limit = 100\n    scaled = tenfold(scaled.keys)\n";
    let second = "    scaled = tenfold(scaled.keys) #! local:type/adaptor.output SVC-10\n";
    let changed = desk.replacen(twice, &format!("{twice}{second}"), 1);
    marked(&[("desk.hgl", &changed)]);
    // "`desk` with no `limit = ...`"
    let changed = desk.replacen(limit, "", 1).replacen(
        "adaptor desk serves limit, scaled, doubled {",
        "adaptor desk serves limit, scaled, doubled { #! local:type/adaptor.output SVC-10",
        1,
    );
    marked(&[("desk.hgl", &changed)]);
    // "`if open { limit = 100 }` in `desk`, for a connection `open` of
    // `bool`"
    let changed = desk.replacen(
        limit,
        "    let open = under(1)\n    if open { limit = 100 } #! local:type/adaptor.output SVC-38\n",
        1,
    );
    marked(&[("desk.hgl", &changed)]);
}

// ---- What a body reads and assigns (SVC-9, SVC-10) ----

/// SVC-9's table and item 5: `keys` is a set of the key's value type,
/// `requests` a dictionary under each request's key, and each output has
/// the type its kind gives it.
#[test]
fn members_and_outputs_have_the_types_of_the_table() {
    adaptors(
        r#"const fn keys_of(keys: set<Pair>) -> dict<Pair, f64> => {:}
const fn halves(sent: dict<tuple<requestor_id, request_id>, i64>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> => {:}
fn answered(order: atomic<Pair>) -> result<str, error> => ok("done")
adaptor every serves limit, scaled, held, doubled, place {
    limit = 1
    scaled = tenfold(scaled.keys)
    held = keys_of(held.keys)
    doubled = halves(doubled.requests)
    place = map(answered, place.requests)
}
"#,
    );
}

/// SVC-10 item 4: an output is "a connection of the type SVC-9 gives it".
#[test]
fn an_output_of_another_type_rejects() {
    adaptors(
        r#"adaptor a serves limit { limit = "x" } #! type/type.mismatch EXPR-5
adaptor b serves scaled { scaled = scaled.keys } #! type/type.mismatch EXPR-5
adaptor c serves doubled { doubled = doubled.requests } #! type/type.mismatch EXPR-5
adaptor d serves held { held = tenfold({1,}) } #! type/type.mismatch EXPR-5
"#,
    );
}

/// SVC-10 item 1: options are "fixed when the graph is built", and each
/// "is read in the body by its name".
#[test]
fn an_adaptors_options_are_fixed_when_the_graph_is_built() {
    adaptors(
        r#"subscribe quotes(symbol: str) -> i64
fn repeated(const n: i64) -> i64 => n
adaptor marked{const n: i64} serves limit { limit = repeated(n) }
adaptor unmarked{n: i64, m: i64 = 2} serves limit { limit = repeated(n + m) }
adaptor pathed{p: str} serves limit { limit = quotes{path: p}("a") } #! local:phase/service.path SVC-3
"#,
    );
}

/// SVC-10 item 2: the body "is composition, as a graph's is (FN-2,
/// FN-9): a node-only construct rejects there, and so does a `return`".
#[test]
fn an_adaptors_body_is_composition() {
    adaptors(
        r#"adaptor composed serves limit, scaled {
    let wanted = scaled.keys
    var n = 1
    n += 1
    limit = ok_value(doubled(n).outcome)
    scaled = tenfold(wanted)
}
adaptor valued serves limit { return 1 } #! local:phase/adaptor.body SVC-10; local:type/adaptor.output SVC-10
adaptor returning serves limit {
    limit = 1
    return #! local:phase/adaptor.body SVC-10
}
adaptor hooked serves limit {
    limit = 1
    when true { } #! phase/node.in_composition SVC-10
}
adaptor stateful serves limit {
    state s: i64 = 1 #! phase/node.in_composition SVC-10
    limit = 1
}
adaptor clocked serves limit {
    inject clock #! phase/node.in_composition SVC-10
    limit = 1
}
adaptor yielding serves limit {
    limit = 1
    yield 1us: 2 #! local:phase/adaptor.body SVC-10
}
"#,
    );
}

/// SVC-10 item 3: "Any other member rejects ... and so does a member
/// read through the name of an interface the adaptor neither serves nor
/// calls", and SVC-10 item 5: the name "is read only through its
/// members".
#[test]
fn an_adaptor_reads_only_the_members_of_what_it_serves() {
    adaptors(
        r#"const fn size(keys: set<i64>) -> i64 => 1
adaptor kinds serves limit, scaled, doubled {
    limit = limit.keys #! local:name/adaptor.member SVC-10
    scaled = scaled.requests #! local:name/adaptor.member SVC-10
    doubled = doubled.keys #! local:name/adaptor.member SVC-10
}
adaptor others serves limit { limit = size(scaled.keys) } #! local:name/adaptor.member SVC-10
adaptor client serves limit {
    let called = scaled(1)
    limit = size(scaled.keys) #! local:name/adaptor.member SVC-10
}
adaptor itself serves limit { limit = limit } #! type/function.value FN-17
fn outside() -> i64 => size(scaled.keys) #! local:name/adaptor.member SVC-10
"#,
    );
}

/// SVC-10 items 1 and 3, UNIT-8: a member is read in the body, and in no
/// default or condition of the adaptor's header.
#[test]
fn a_member_is_read_in_the_body_alone() {
    adaptors(
        r#"adaptor cold{seed: set<i64> = scaled.keys} serves scaled { scaled = {:} } #! local:name/adaptor.member SVC-10
adaptor called{n: dict<i64, i64> = tenfold(scaled.keys)} serves scaled { scaled = {:} } #! local:name/adaptor.member SVC-10
adaptor inner serves scaled {
    let read = (fn() => scaled.keys)()
    scaled = tenfold(scaled.keys)
}
"#,
    );
}

/// Functions that take a value callback, and a value and temporal pair whose
/// results tell which of the two a call selects.
const CALLBACKS: &str = r#"const fn count(keys: set<i64>) -> i64 {
    var n = 0
    for key in keys { n += 1 }
    return n
}
const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
fn fixed(const n: i64) -> i64 => n
const fn choose(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
fn choose(f: fn(i64) -> i64, x: i64) -> str => "temporal"
"#;

/// Value callbacks whose one connection is `scaled.keys` (#2760): read in the
/// function, read in a function within it, and read through a `let` before it.
const READERS: [&str; 3] = [
    "fn(x: i64) => x + count(scaled.keys)",
    "fn(x: i64) => apply(fn(y: i64) => y + count(scaled.keys), x)",
    "fn(x: i64) => x + count(asked)",
];

/// Checks `text` once for each of [`READERS`], put in place of `READER`.
#[track_caller]
fn each_reader(text: &str, judge: impl Fn(&common::Checked, &str)) {
    for reader in READERS {
        let text = text.replace("READER", reader);
        let text = format!("{SERVICES}{CALLBACKS}{text}");
        judge(&marked(&[("m.hgl", &text)]), reader);
    }
}

/// SVC-10, FN-6, EXPR-3: a call given a value callback that reads a member
/// is lifted, and a `let` of the call is a connection.
#[test]
fn a_let_of_a_call_whose_function_reads_a_member_is_a_connection() {
    each_reader(
        r#"adaptor desk serves limit, scaled {
    let asked = scaled.keys
    let n = apply(READER, 3)
    let plain = apply(fn(x: i64) => x + 1, 3)
    limit = n
    scaled = tenfold(scaled.keys)
}
"#,
        |checked, reader| {
            let locals = &common::body(checked, "desk").locals;
            for (name, category) in [
                ("n", ValueCategory::Connection),
                ("plain", ValueCategory::Value),
            ] {
                let local = locals.iter().find(|local| local.name == name);
                assert_eq!(local.expect("the local").category, category, "{reader}");
            }
        },
    );
}

/// SVC-10, FN-3: such a call has no value while the graph is built, so a
/// `const` parameter rejects it, given at once or through a `let`.
#[test]
fn a_const_parameter_rejects_a_call_whose_function_reads_a_member() {
    each_reader(
        r#"adaptor direct serves limit, scaled {
    let asked = scaled.keys
    limit = fixed(apply(READER, 3)) #! phase/connection.as_constant FN-3
    scaled = tenfold(scaled.keys)
}
adaptor bound serves limit, scaled {
    let asked = scaled.keys
    let n = apply(READER, 3)
    limit = fixed(n) #! phase/connection.as_constant FN-3
    scaled = tenfold(scaled.keys)
}
adaptor plain serves limit { limit = fixed(apply(fn(x: i64) => x + 1, 3)) }
"#,
        |_, _| {},
    );
}

/// SVC-10, FN-4, FN-17: of a value and temporal pair, a callback whose only
/// connection is a member selects the temporal definition.
#[test]
fn a_function_that_reads_a_member_selects_the_temporal_definition() {
    each_reader(
        r#"adaptor desk serves scaled {
    let asked = scaled.keys
    let chosen: str = choose(READER, 1)
    let plain: i64 = choose(fn(x: i64) => x + 1, 1)
    scaled = tenfold(scaled.keys)
}
"#,
        |_, _| {},
    );
}

/// SVC-10 items 4 to 6, SVC-38: each output "is assigned exactly once",
/// "takes no index, member or compound operator there", and "stands in no
/// block inside" the body.
#[test]
fn an_output_is_assigned_once_by_a_statement_of_the_body() {
    adaptors(
        r#"fn open() -> bool => limit() > 3
adaptor missing serves limit, scaled { limit = 1 } #! local:type/adaptor.output SVC-10
adaptor empty serves limit { } #! local:type/adaptor.output SVC-10
adaptor twice serves limit {
    limit = 1
    limit = 2 #! local:type/adaptor.output SVC-10
}
adaptor branched serves limit { if open() { limit = 100 } } #! local:type/adaptor.output SVC-38
adaptor looped serves limit { for x in [1, 2] { limit = x } } #! local:type/adaptor.output SVC-38
adaptor compound serves limit { limit += 1 } #! local:type/adaptor.output SVC-10
adaptor indexed serves scaled { scaled[1] = 1 } #! local:type/adaptor.output SVC-10
adaptor membered serves limit { limit.x = 1 } #! local:type/adaptor.output SVC-10
adaptor unserved serves limit {
    limit = 1
    scaled = quiet(1) #! local:type/adaptor.output SVC-10
}
"#,
    );
}

/// SVC-38, SVC-43 item 1: an anonymous function in the body assigns no
/// output.
#[test]
fn an_anonymous_function_assigns_no_output() {
    adaptors(
        r#"fn once(f: fn(i64) -> i64) -> i64 => f(1)
adaptor a serves limit {
    let x = once(fn(y: i64) -> i64 {
        limit = y #! local:type/adaptor.output SVC-38
        return y
    })
}
"#,
    );
}

/// SVC-10 item 4: only an adaptor assigns an output.
#[test]
fn nothing_but_an_adaptor_assigns_an_output() {
    marked(&[
        (
            "lib.hgl",
            concat!(
                "module lib\n",
                "export feed ticks() -> i64\n",
                "export const fn one() -> i64 => 1\n",
                "export abstract struct Item { id: str }\n",
                "export dispatch choose(x: atomic<Item>) -> str\n",
                "export adaptor source serves ticks { ticks = 1 }\n",
            ),
        ),
        (
            "m.hgl",
            r#"module m
use lib as lib
feed limit() -> i64
fn graph() -> i64 {
    limit = 3 #! local:type/adaptor.output SVC-10
    lib::ticks = 3 #! local:type/adaptor.output SVC-10
    lib::one = 3 #! name/binding.immutable EXPR-3
    lib::choose = 3 #! name/binding.immutable EXPR-3
    lib::source = 3 #! name/binding.immutable EXPR-3
    return 1
}
const fn value() -> i64 {
    limit = 3 #! local:type/adaptor.output SVC-10
    return 1
}
test block { limit = 3 } #! local:type/adaptor.output SVC-10
"#,
        ),
    ]);
}

/// SVC-10 item 7: "A name that is no interface, and an interface named
/// twice, reject."
#[test]
fn serves_names_interfaces_and_each_once() {
    adaptors(
        r#"adaptor function serves quiet { } #! local:type/adaptor.serves SVC-10
adaptor structure serves Pair { } #! local:type/adaptor.serves SVC-10
adaptor unknown serves nothing { } #! name/name.unknown UNIT-10
adaptor twice serves limit, limit { limit = 1 } #! local:type/adaptor.serves SVC-10
adaptor instances serves latest<i64>, latest<f64> { latest = quiet(1) } #! local:type/adaptor.serves SVC-10
"#,
    );
}

/// SVC-10 item 8: "An adaptor is no function. It is not called and is
/// given to no parameter ... Its name is a declaration's".
#[test]
fn an_adaptor_is_no_function() {
    adaptors(
        r#"adaptor a serves limit { limit = 1 }
fn once(f: fn() -> i64) -> i64 => f()
fn called() -> i64 => a() #! local:type/adaptor.use SVC-10
const fn valued() -> i64 => a() #! local:type/adaptor.use SVC-10
fn given() -> i64 => once(a) #! local:type/adaptor.use SVC-10
fn bound() -> i64 {
    let q = a #! local:type/adaptor.use SVC-10
    return 1
}
const a: i64 = 1 #! name/name.duplicate UNIT-12
"#,
    );
}

// ---- Two modules, and a test's own adaptor ----

/// A module whose interfaces another serves.
const MARKET: &str = r#"module lib.market
export feed ticks() -> i64
export subscribe quotes(symbol: str) -> f64
feed hidden() -> i64
export const fn none(k: set<str>) -> dict<str, f64> => {:}
export adaptor std serves ticks { ticks = 1 }
adaptor own serves hidden { hidden = 1 }
"#;

/// Checks `text` as module `app` beside [`MARKET`], as [`marked`] does.
#[track_caller]
fn beside_market(text: &str) {
    marked(&[
        ("market.hgl", MARKET),
        (
            "app.hgl",
            &format!("module app\nuse lib.market as market\n{text}"),
        ),
    ]);
}

/// SVC-3, SVC-10 items 4, 5 and 7: an interface is one by its module and
/// name, however it is written, and its output's name "is written as
/// `serves` writes it".
#[test]
fn an_interface_is_served_through_its_module() {
    beside_market(
        r#"use lib.market::{ ticks, std }
feed quotes() -> i64
adaptor qualified serves market::ticks, market::quotes {
    market::ticks = 3
    market::quotes = market::none(market::quotes.keys)
}
adaptor imported serves ticks { ticks = 3 }
adaptor mixed serves market::ticks { ticks = 3 } #! local:type/adaptor.output SVC-10
adaptor alone serves ticks { market::ticks = 3 } #! local:type/adaptor.output SVC-10
adaptor both serves market::quotes, quotes {
    quotes = 1
    market::quotes = market::none(market::quotes.keys)
}
adaptor twice serves market::ticks, ticks { ticks = 3 } #! local:type/adaptor.serves SVC-10
adaptor private serves market::hidden { market::hidden = 1 } #! module/import.private UNIT-2; module/import.private UNIT-2
fn client(s: str) -> f64 => market::quotes{path: "x"}(s)
fn clients(s: list<str>) -> list<f64> => map(market::quotes{path: "x"}, s)
"#,
    );
}

/// SVC-10 item 8: private unless exported (UNIT-3).
#[test]
fn a_private_adaptor_is_not_imported() {
    beside_market("use lib.market::{ own } #! module/import.private UNIT-2\n");
}

/// SVC-2 item 6: "An interface is declared where a function is, in a
/// module or an application", and an adaptor there too.
#[test]
fn an_application_declares_interfaces_and_adaptors() {
    marked(&[
        ("market.hgl", MARKET),
        (
            "live.hgl",
            r#"application live.app
use lib.market as market
feed own() -> i64
subscribe priced(key: f64) -> i64 #! type/key.unstable SVC-42
adaptor desk serves market::ticks, own {
    own = 1
    market::ticks = own.keys #! local:name/adaptor.member SVC-10
}
fn beat() -> i64 => market::ticks() + own()
run beat()
"#,
        ),
    ]);
}

/// TST-1, SVC-2 item 7: a test declares an adaptor of its own, held to
/// the same rules.
#[test]
fn a_test_declares_an_adaptor() {
    beside_market(
        r#"fn read() -> i64 => market::ticks()
test served {
    adaptor stub serves market::ticks { market::ticks = 7 }
    assert eval read() == [_]
}
test unserved {
    adaptor empty serves market::ticks { } #! local:type/adaptor.output SVC-10
    assert true
}
"#,
    );
}

// ---- Nothing hides what an adaptor serves (SVC-43) ----

/// SVC-43: "No generic parameter or option of the adaptor, and no
/// binding of its body, takes a name that `serves` writes alone", and
/// item 1: those of every block and anonymous function are its own.
#[test]
fn no_binding_hides_a_served_interface() {
    adaptors(
        r#"feed ticks() -> i64
adaptor option{ticks: i64 = 1} serves ticks { ticks = 1 } #! local:name/adaptor.hides_served SVC-43
adaptor variable serves ticks {
    var ticks = 1 #! local:name/adaptor.hides_served SVC-43
    ticks = 2
}
adaptor constant serves limit, ticks {
    let ticks = 1 #! local:name/adaptor.hides_served SVC-43
    limit = 2
    ticks = 3
}
adaptor iterated serves limit {
    for limit in [1, 2] { } #! local:name/adaptor.hides_served SVC-43
    limit = 2
}
adaptor parameter serves scaled {
    scaled = map(fn(scaled: i64) -> i64 => scaled + 1, tenfold(scaled.keys)) #! local:name/adaptor.hides_served SVC-43
}
adaptor block serves limit {
    let mapped = map(fn(k: i64) -> i64 {
        let limit = k #! local:name/adaptor.hides_served SVC-43
        return k
    }, [1, 2])
    limit = 1
}
"#,
    );
}

/// SVC-43: nor an alias "that qualifies a name in `serves`". Item 2: "A
/// name that is written only qualified ... is left to a binding", which
/// SVC-10 item 5 then assigns and reads.
#[test]
fn no_binding_hides_the_alias_of_a_served_interface() {
    beside_market(
        r#"struct Keyed { keys: i64 }
adaptor option{market: str = "ny"} serves market::ticks { market::ticks = 2 } #! local:name/adaptor.hides_served SVC-43
adaptor local serves market::ticks {
    let market = 1 #! local:name/adaptor.hides_served SVC-43
    market::ticks = 2
}
adaptor assigned serves market::ticks {
    var ticks = 1
    ticks = 2
    market::ticks = ticks
}
adaptor read serves market::ticks {
    let ticks = Keyed(keys: 2)
    market::ticks = ticks.keys
}
"#,
    );
}

// ---- Generic adaptors (SVC-3b, SVC-35) ----

/// The interfaces of SVC-35's table.
const TABLE: &str = r#"module m
feed first<T>() -> T
feed second<U>() -> U
subscribe latest<T>(key: str) -> T
subscribe table<K, V>(key: K) -> V
feed fixed<const n: i64>() -> list<i64, n>
feed item<const n: i64?>() -> i64
subscribe lately<T, const n: i64 = 5>(key: str) -> list<T, n>
feed sized<N>() -> list<i64, N>
feed tagged<N>() -> i64 requires type(N) in {i64, str}
feed span<N>() -> rolling_window<f64, N>
feed packed<...Ts>() -> tuple<...Ts>
feed free<X>() -> i64
fn quiet<R>(x: i64) -> R { when valid(x) { } }
"#;

/// Checks `text` after [`TABLE`], as [`marked`] does.
#[track_caller]
fn generic_adaptors(text: &str) {
    marked(&[("m.hgl", &format!("{TABLE}{text}"))]);
}

/// SVC-35's table: each row "rejects where the adaptor is declared".
#[test]
fn a_generic_adaptor_that_is_not_one_for_one_rejects() {
    generic_adaptors(
        r#"adaptor pair<T, U> serves first<T>, second<U> { #! local:type/adaptor.generics SVC-35; local:type/adaptor.generics SVC-35
    first = quiet(1)
    second = quiet(1)
}
adaptor list_store<T> serves latest<list<T>> { latest = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor str_keys<V> serves table<str, V> { table = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor zero<const n: i64> serves fixed<n * 0> { fixed = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor twin<T> serves table<T, T> { table = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor numbers<const n: i64> serves item<n> { item = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor half<T> serves lately<T> { lately = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor ints<const N: i64> serves tagged<N> { tagged = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor texts<const N: str> serves sized<N> { sized = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor counts<const N: i64> serves span<N> { span = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor mix<N> serves sized<N>, tagged<N> { #! local:type/adaptor.generics SVC-35
    sized = quiet(1)
    tagged = quiet(1)
}
adaptor wide<...Ts> serves packed<...Ts> { packed = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor every<X> serves free<X> { free = quiet(1) } #! local:type/adaptor.generics SVC-35
"#,
    );
}

/// SVC-35: the forms that "are each accepted".
#[test]
fn a_generic_adaptor_that_is_one_for_one_is_accepted() {
    generic_adaptors(
        r#"adaptor store<K, V> serves table<K, V> { table = quiet(1) }
adaptor swapped<V, K> serves table<K, V> { table = quiet(1) }
adaptor optional<const n: i64?> serves item<n> { item = quiet(1) }
adaptor whole<T, const n: i64> serves lately<T, n> { lately = quiet(1) }
adaptor five serves lately<f64, 5> { lately = quiet(1) }
adaptor lists<N> serves sized<N> { sized = quiet(1) }
adaptor counted<const N: i64> serves sized<N> { sized = quiet(1) }
adaptor tags<N> serves tagged<N> requires type(N) in {i64, str} { tagged = quiet(1) }
adaptor windows<N> serves span<N> { span = quiet(1) }
adaptor both serves packed<i64, str> { packed = quiet(1) }
adaptor one serves free<i64> { free = quiet(1) }
"#,
    );
}

/// SVC-35: "An adaptor with no generic parameter writes every generic
/// argument of a served interface ... and none is left to a default".
#[test]
fn an_adaptor_without_generics_writes_every_argument() {
    generic_adaptors(
        r#"adaptor none serves latest { latest = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor left serves lately<f64> { lately = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor more serves latest<i64, i64> { latest = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor kind serves fixed<i64> { fixed = quiet(1) } #! type/generic.argument_kind GEN-14
adaptor size serves fixed<-1> { fixed = quiet(1) } #! type/list.size TYPE-10
"#,
    );
}

/// SVC-3b item 3: an adaptor serves an interface with its own generic
/// parameters, or one instantiation, and its members and outputs have
/// those arguments in place.
#[test]
fn a_served_interface_has_its_generic_arguments_in_place() {
    generic_adaptors(
        r#"fn keep<T>(k: set<str>) -> dict<str, T> => quiet(1)
const fn counts(k: set<str>) -> dict<str, i64> => {:}
adaptor generic<T> serves latest<T> { latest = keep<T>(latest.keys) }
adaptor inferred<T> serves latest<T> { latest = keep(latest.keys) }
adaptor whole serves latest<i64> { latest = counts(latest.keys) }
adaptor other serves latest<f64> { latest = counts(latest.keys) } #! type/type.mismatch EXPR-5
adaptor fewer<T> serves latest<T> { latest = counts(latest.keys) } #! type/type.mismatch EXPR-5
"#,
    );
}

/// SVC-3b item 7: "A `serves` that gives the adaptor's own generic
/// parameters is judged where the adaptor is declared ... (GEN-7c): the
/// adaptor's `requires` states enough to make the interface's known to
/// hold, and where it does not the adaptor rejects (`requires.unmet`)."
#[test]
fn a_serves_meets_the_requires_of_its_interface() {
    generic_adaptors(
        r#"subscribe number<T>(k: str) -> T requires T in {i64, f64}
adaptor unmet<T> serves number<T> { number = quiet(1) } #! constraint/requires.unmet GEN-7
adaptor met<T> serves number<T> requires T in {i64, f64} { number = quiet(1) }
adaptor narrower<T> serves number<T> requires T in {i64} { number = quiet(1) }
adaptor written serves number<str> { number = quiet(1) } #! constraint/requires.unmet GEN-3
adaptor open<N> serves tagged<N> { tagged = 1 } #! constraint/requires.unmet GEN-7
adaptor real serves tagged<1.5> { tagged = 1 } #! constraint/requires.unmet GEN-3
"#,
    );
}

/// SVC-35 item 1: "a value parameter has that parameter's type", which
/// may be another of the interface's parameters, the adaptor's own as
/// the two pair off.
#[test]
fn a_value_parameter_of_a_paired_type_is_accepted() {
    generic_adaptors(
        r#"feed of<T, const n: T>() -> T
feed many<T, const n: list<T>>() -> T
adaptor same<T, const n: T> serves of<T, n> { of = n }
adaptor other<U, const m: U> serves of<U, m> { of = m }
adaptor inferred<U, m> serves of<U, m> { of = m }
adaptor swapped<const m: U, U> serves of<U, m> { of = m }
adaptor nested<U, const m: list<U>> serves many<U, m> { many = quiet(1) }
adaptor both<U, m> serves of<U, m>, again<m, U> { of = m
 again = m }
feed again<const k: V, V>() -> V
adaptor narrow<U, const m: i64> serves of<U, m> { of = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor shape<U, const m: U> serves many<U, m> { many = quiet(1) } #! local:type/adaptor.generics SVC-35
"#,
    );
}

/// SVC-35 item 1, GEN-13b: the type a struct's place gives a value
/// parameter is read with the struct's own arguments in place, at each
/// struct on the way.
#[test]
fn a_value_parameter_placed_in_a_generic_struct_is_accepted() {
    generic_adaptors(
        r#"struct Held<T, const n: T> { v: T }
struct Outer<T, n> { held: Held<list<T>, n> }
feed sample<N>() -> Held<i64, N>
feed deep<N>() -> Outer<i64, N>
feed open<K, N>() -> Held<K, N>
adaptor written<const m: i64> serves sample<m> { sample = Held<i64, m>(v: m) }
adaptor bare<m> serves sample<m> { sample = Held<i64, m>(v: m) }
adaptor lists<const m: list<i64>> serves deep<m> { deep = quiet(1) }
adaptor both<U, const m: U> serves open<U, m> { open = Held<U, m>(v: m) }
adaptor text<const m: str> serves sample<m> { sample = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor inner<const m: i64> serves deep<m> { deep = quiet(1) } #! local:type/adaptor.generics SVC-35
"#,
    );
}

/// SVC-35, GEN-8b: the arguments from a pack's place on are the pack's,
/// so that a parameter after it is left to a default or to nothing.
#[test]
fn a_parameter_after_a_pack_has_no_argument() {
    generic_adaptors(
        r#"feed tail<...Ts, const n: i64 = 1>() -> tuple<...Ts>
feed typed<...Ts, K>() -> dict<str, K>
adaptor a serves tail<i64, str> { tail = 42 } #! local:type/adaptor.generics SVC-35
adaptor b serves typed<i64, str> { typed = quiet(1) } #! local:type/adaptor.generics SVC-35
adaptor c serves tail<i64, str, 2> { tail = quiet(1) } #! type/generic.argument_kind GEN-14
adaptor e serves packed<i64, str> { packed = 42 } #! type/type.mismatch EXPR-5
"#
        .replace("feed first", "feed firsts")
        .as_str(),
    );
}

/// SVC-9, SVC-42 item 1: the value type of a key is that of the type the
/// generic arguments give it, V where that is an `atomic<V>`.
#[test]
fn a_generic_keys_value_type_is_its_arguments() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Pair { x: i64 }
subscribe q<K>(k: K) -> i64
subscribe held<K>(k: atomic<K>) -> i64
request r<Q>{timeout: duration = 1s}(k: Q) -> response<Q, i64>
const fn answer(keys: set<Pair>) -> dict<Pair, i64> => {:}
fn reply(sent: dict<tuple<requestor_id, request_id>, atomic<Pair>>) -> dict<tuple<requestor_id, request_id>, result<i64, error>> => map(done, sent)
fn done(p: atomic<Pair>) -> result<i64, error> => ok(1)
adaptor a serves q<atomic<Pair>> { q = answer(q.keys) }
adaptor b serves held<Pair> { held = answer(held.keys) }
adaptor c serves q<i64> { q = answer(q.keys) } #! type/type.mismatch EXPR-5; type/type.mismatch EXPR-5
adaptor d serves r<atomic<Pair>> { r = reply(r.requests) }
"#,
    )]);
}

// ---- What a `serves` is held to as a call is (#2509) ----

/// SVC-3b item 7, GEN-3: a `serves` meets the `requires` of an interface
/// with no generic parameter too, as a call of it does.
#[test]
fn a_serves_meets_the_requires_of_an_interface_without_generics() {
    marked(&[(
        "m.hgl",
        r#"module m
feed unmet() -> i64 requires add_(bool, bool) -> bool
feed met() -> i64 requires add_(i64, i64) -> i64
adaptor a serves unmet { unmet = 1 } #! constraint/requires.unmet GEN-3
adaptor b serves met { met = 1 }
fn call() -> i64 => unmet() #! constraint/requires.unmet GEN-3
"#,
    )]);
}

/// GEN-17b item 5: a `serves` that selects a member its pack does not
/// have is reported, as a call that does is.
#[test]
fn a_serves_selects_a_member_its_pack_has() {
    marked(&[(
        "m.hgl",
        r#"module m
feed pick<const i: i64, ...Ts>() -> Ts[i]
adaptor a serves pick<1, i64> { pick = 1 } #! type/pack.name GEN-17
adaptor b serves pick<0, i64> { pick = 1 }
fn call() -> i64 => pick<1, i64>() #! type/pack.name GEN-17
"#,
    )]);
}

/// TYPE-18, GEN-8, OPS-1: a type query a `serves` writes is worked out.
#[test]
fn a_type_query_in_a_serves_is_checked() {
    marked(&[(
        "m.hgl",
        r#"module m
feed f<const K: Type>() -> i64
adaptor a serves f<type(1 + true)> { f = 1 } #! operator/operator.no_candidate OPS-1
adaptor b serves f<type(1)> { f = 1 }
adaptor grouped serves f<(type((1 + true)))> { f = 1 } #! operator/operator.no_candidate OPS-1
adaptor query serves held<type(type(1) == type(2))> { held = 1 }
adaptor generic<const n: i64> serves f<type(n)> { f = 1 } #! local:type/adaptor.generics SVC-35
struct Tagged<const K: Type> { x: i64 }
feed held<T>() -> i64
adaptor nested serves held<Tagged<type(1 + true)>> { held = 1 } #! operator/operator.no_candidate OPS-1
adaptor whole serves sent<Tagged<type(1)>> { sent = Tagged<type(1)>(x: 1) }
adaptor other serves sent<Tagged<type(1)>> { sent = Tagged<type("a")>(x: 1) } #! type/type.mismatch EXPR-5
feed sent<T>() -> T
feed sized<const n: i64>() -> i64
adaptor kind serves sized<type(1)> { sized = 1 } #! type/type.mismatch EXPR-5
fn call() -> i64 => f<type(1 + true)>() #! operator/operator.no_candidate OPS-1
"#,
    )]);
}

/// TYPE-16, TYPE-18, TYPE-19: the operand of a `delta` in an interface's
/// signature is held to its rule with the arguments of a `serves`.
#[test]
fn a_delta_of_a_served_instance_is_checked() {
    marked(&[(
        "m.hgl",
        r#"module m
feed f<T>() -> delta<atomic<T>>
adaptor a serves f<Type> { f = type(1) } #! shape/delta.unsupported_shape TYPE-16
adaptor b serves f<i64> { f = 1 }
adaptor c<T> serves f<T> { f = quiet(1) }
fn quiet<R>(x: i64) -> R { when valid(x) { } }
fn call() -> i64 {
    let v = f<Type>() #! shape/delta.unsupported_shape TYPE-16
    return 1
}
"#,
    )]);
}

/// SVC-35 item 1, GEN-13b: an argument written for a parameter whose
/// type its use gives has that type.
#[test]
fn a_written_argument_has_the_type_its_use_gives() {
    generic_adaptors(
        r#"struct Held<T, const n: T> { v: T }
feed sample<N>() -> Held<i64, N>
adaptor bad serves sample<"bad"> { sample = quiet(1) } #! type/type.mismatch EXPR-5
adaptor good serves sample<1> { sample = Held<i64, 1>(v: 1) }
adaptor named serves sample<LIMIT> { sample = quiet(1) }
adaptor float serves sample<1.5> { sample = quiet(1) } #! type/type.mismatch EXPR-5
feed open<K, N>() -> Held<K, N>
adaptor texts serves open<str, "a"> { open = quiet(1) }
adaptor other serves open<i64, "a"> { open = quiet(1) } #! type/type.mismatch EXPR-5
feed real<N>() -> Held<f64, N>
adaptor whole serves real<1> { real = Held<f64, 1.0>(v: 1.0) }
adaptor length serves sized<"a"> { sized = quiet(1) } #! type/type.mismatch EXPR-5
adaptor queried serves sample<type(1)> { sample = quiet(1) } #! type/type.mismatch EXPR-5
adaptor any_kind serves tagged<"a"> { tagged = 1 }
const LIMIT: i64 = 3
"#,
    );
}
