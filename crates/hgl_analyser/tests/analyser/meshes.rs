//! MESH-1, MESH-9 and MESH-10 at the declaration and at an ask, and the
//! candidates of a mesh with the one that a key takes (GEN-40).

use crate::common::{check, marked};
use hgl_analyser::DeclarationKind;

/// GEN-7, MESH-9: only the temporal implementation makes the option a connection.
#[test]
fn configured_callback_checks_the_selected_implementation() {
    marked(&[(
        "m.hgl",
        r#"module m
operator rate_of<T>(seed: T) -> f64
impl fn rate_of(seed: i64) -> f64 {
    when { return 1.5 }
}
impl const fn rate_of(seed: str) -> f64 => 2.0
mesh price{rate: f64 = 0.0}(id: str) -> result<f64, error> => ok(rate)
fn ask_once(f: fn(str) -> result<f64, error>, id: str) -> result<f64, error> => f(id)
fn quote<T>(const seed: T, id: str) -> result<f64, error>
    requires rate_of(T) -> f64
{
    let r = rate_of(seed)
    return ask_once(price{rate: r}, id)
}
export fn fixed(id: str) -> result<f64, error> => quote("a", id)
export fn live(id: str) -> result<f64, error> => quote(1, id) #! phase/connection.as_constant MESH-9
"#,
    )]);
}

/// MESH-1.1–2: even an unused signature must have a key and a fallible result.
#[test]
fn declarations_and_instantiated_keys() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Pair {
    a: i64
    b: i64
}
mesh whole(k: atomic<Pair>) -> result<i64, error>
mesh empty() -> result<i64, error> #! local:type/interface.form MESH-1
mesh two(a: str, b: str) -> result<i64, error> #! local:type/interface.form MESH-1
mesh split(k: Pair) -> result<i64, error> #! local:type/interface.parameter SVC-42
mesh nullable(k: i64?) -> result<i64, error> #! type/nullable.key SVC-42
mesh unstable(k: f64) -> result<i64, error> #! type/key.unstable SVC-42
mesh plain(k: str) -> f64 #! type/mesh.result MESH-1
mesh wrong(k: str) -> result<i64, str> #! type/mesh.result MESH-1
mesh reserved{path: str}(k: str) -> result<i64, error> #! local:type/interface.form MESH-9
mesh keyed<T>(k: T) -> result<i64, error>
fn bad(k: f64) -> result<i64, error> => keyed(k) #! type/key.unstable SVC-42
"#,
    )]);
    let results: Vec<_> = checked
        .findings
        .iter()
        .filter(|f| f.code == "type/mesh.result")
        .map(|f| f.primary.as_str())
        .collect();
    assert_eq!(results, ["f64", "result<i64, str>"]);
}

/// MESH-1, GEN-8a: only a complete request checks the mesh's requirement.
#[test]
fn explicit_mesh_requests_check_requirements() {
    marked(&[(
        "m.hgl",
        r#"module m
mesh lookup<T>(id: T) -> result<T, error> requires T == i64 => ok(id)
instantiate lookup<_>, lookup<i64>
instantiate lookup<str> #! constraint/requires.unmet GEN-8
"#,
    )]);
}

/// UNIT-3, UNIT-5, GEN-4a, LEX-10, FN-3, MESH-1.3–5 and MESH-9.1.
#[test]
fn imported_asks_and_callback_options() {
    let checked = marked(&[
        (
            "prices.hgl",
            r#"module prices
export mesh price{rate: f64 = 0.0}(id: str) -> result<f64, error>
mesh private_price(id: str) -> result<f64, error>
const fn private_price() -> i64 => 1 #! name/name.duplicate UNIT-5
"#,
        ),
        (
            "m.hgl",
            r#"module m
use prices::{price}
impl fn price{const rate: f64}(id: str) -> result<f64, error> => ok(rate)
fn mesh(id: str) -> result<f64, error> => price{path: "b", rate: 0.02}(id)
fn direct(id: str) -> result<f64, error> => mesh(id)
fn quotes(ids: list<str>) -> list<result<f64, error>> => map(price, ids)
fn other(ids: list<str>) -> list<result<f64, error>> => map(price{path: "b"}, ids)
fn adjusted(ids: list<str>) -> list<result<f64, error>> => map(price{rate: 0.02}, ids)
const fn value(id: str) -> result<f64, error> => price(id) #! function-kind/call.role FN-3
fn hook(id: str) -> result<f64, error> {
    when valid(id) { return price(id) } #! function-kind/call.role FN-3
}
"#,
        ),
        (
            "other.hgl",
            "module other\nuse prices::{private_price} #! module/import.private UNIT-2\n",
        ),
    ]);
    let candidate = checked.program.module("m").unwrap().declarations[0].kind;
    let (_, Some(target)) = candidate.candidate().unwrap() else {
        panic!("unbound mesh candidate")
    };
    assert_eq!(
        checked.program.modules[target.module].declarations[target.declaration].kind,
        DeclarationKind::Mesh
    );
}

/// MESH-1.6, SVC-10, SVC-11: a mesh is neither served nor bound.
#[test]
fn a_mesh_has_no_adaptor() {
    marked(&[(
        "m.hgl",
        r#"module m
mesh price(id: str) -> result<f64, error>
adaptor prices serves price {} #! local:type/adaptor.serves SVC-10
test client {
    bind price #! local:type/bind.adaptor SVC-11
}
"#,
    )]);
}

/// MESH-1.5, GEN-3, SDOC-1, SDOC-3: the callback's own type argument
/// determines the option type. Both written parameters can be documented.
/// FN-18, FN-8: the reference must supply fallback exactly once.
#[test]
fn generic_callback_options_use_the_specialized_type() {
    marked(&[(
        "m.hgl",
        r#"module m
/** Look up an identifier.
Args:
    id: Identifier to look up.
    fallback: Value to use if the identifier is absent.
*/
mesh lookup<T>{fallback: T}(id: T) -> result<T, error>
fn found(ids: list<str>) -> list<result<str, error>> =>
    map(lookup<str>{fallback: "x"}, ids)
fn unconfigured(ids: list<str>) -> list<result<str, error>> =>
    map(lookup<str>, ids) #! type/type.mismatch FN-18
"#,
    )]);
}

/// TST-1, TST-5, TST-17, FN-3: a mesh is itself a temporal target.
#[test]
fn a_mesh_in_a_named_test() {
    marked(&[(
        "m.hgl",
        r#"module m
test local {
    mesh countdown(n: i64) -> result<i64, error> {
        return if n == 0 { ok(0) } else { countdown(n - 1) }
    }
    assert eval countdown(n: [3]) == [_, ok(0)]
}
integration_test outside {
    mesh echo(n: i64) -> result<i64, error> => ok(n)
    assert run echo(n: [3]) == [_, ok(3)]
}
"#,
    )]);
}

/// GEN-40, TYPE-25.7, SVC-42: the key's parts belong to the mesh. Its body,
/// its candidates and its clients have the plain `atomic`.
#[test]
fn a_key_names_its_parts() {
    marked(&[(
        "m.hgl",
        r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Option : Instrument { strike: f64 }
subscribe spot_of(id: str) -> f64
fn name_of(what: atomic<Instrument>) -> str => what.id
const fn one(what: Instrument) -> set<Instrument with key {.id}> => {what,}
fn same<T>(what: T) -> T => what
mesh price(what: atomic<Instrument> with key {type, .id}) -> result<f64, error> {
    let name = name_of(what)
    let again: atomic<Instrument> = same(what)
    let held = one(what)
    return ok(spot_of(what.id))
}
impl fn price(what: atomic<Option>) -> result<f64, error> =>
    ok(spot_of(what.id) - what.strike)
fn asked(what: atomic<Instrument>) -> result<f64, error> => price(what)
fn derived(what: atomic<Share>) -> result<f64, error> => price(what)
fn quotes(all: list<atomic<Instrument>>) -> list<result<f64, error>> => map(price, all)
"#,
    )]);
}

/// GEN-40, TYPE-25.3: the parts are held to the rules of any key.
#[test]
fn a_key_with_wrong_parts_is_refused() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Option {
    id: str
    strike: f64
}
mesh whole(what: atomic<Option>) -> result<f64, error> #! type/key.unstable SVC-42
mesh by_id(what: atomic<Option> with key {.id}) -> result<f64, error>
mesh floating(what: atomic<Option> with key {.strike}) -> result<f64, error> #! type/key.unstable SVC-42
mesh twice(what: atomic<Option> with key {.id, .id}) -> result<f64, error> #! type/key.form SVC-42
mesh missing(what: atomic<Option> with key {.name}) -> result<f64, error> #! name/member.unknown TYPE-25
mesh scalar(what: str with key {type}) -> result<f64, error> #! type/key.form SVC-42
"#,
    )]);
}

/// TYPE-9, TYPE-25.7 and .9, MESH-1: a `result` is its own atomic, and its
/// parts are the declaration's all the same.
#[test]
fn a_result_key_is_plain_in_the_body_and_for_callers() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Bond { id: str }
mesh echo(x: atomic<result<Bond with key {.id}, error>>) -> result<Bond, error> => x
mesh nested(x: atomic<result<list<Bond with key {.id}>, error>>) -> result<list<Bond>, error> => x
mesh open<T>(x: atomic<result<T with key {.id}, error>>) -> result<i64, error>
subscribe held(x: atomic<result<Bond with key {.id}, error>>) -> i64
fn asked(x: result<Bond, error>) -> result<Bond, error> => echo(x)
fn listed(x: result<list<Bond>, error>) -> result<list<Bond>, error> => nested(x)
fn inferred(x: result<Bond, error>) -> result<i64, error> => open(x)
fn subscribed(x: result<Bond, error>) -> i64 => held(x)
fn wrong(x: result<str, error>) -> result<Bond, error> => echo(x) #! type/type.mismatch EXPR-5
"#,
    )]);
}

/// MESH-1, SVC-42, TYPE-14, TYPE-25.3: a nullable key rejects before its
/// parts are read, for a mesh and a `subscribe`.
#[test]
fn a_nullable_key_with_parts_is_refused() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Bond { id: str }
mesh good(x: atomic<Bond> with key {.id}) -> result<i64, error>
mesh bad(x: atomic<Bond?> with key {.id}) -> result<i64, error> #! type/nullable.key SVC-42
mesh missing(x: atomic<Bond?> with key {.name}) -> result<i64, error> #! type/nullable.key SVC-42
subscribe price(x: atomic<Bond> with key {.id}) -> i64
subscribe worse(x: atomic<Bond?> with key {.id}) -> i64 #! type/nullable.key SVC-42
mesh any_key<T>(x: atomic<T> with key {.id}) -> result<i64, error>
fn asked(x: atomic<Bond?>) -> result<i64, error> => any_key(x) #! type/nullable.key SVC-42
"#,
    )]);
    assert!(
        checked.report.contains("`atomic<Bond?> with key {.id}`"),
        "{}",
        checked.report
    );
}

/// GEN-40.1–2: the generic arguments alone choose. A set that nothing is
/// for is named, and a candidate goes before no other.
#[test]
fn a_candidate_for_each_set_of_generic_arguments() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
mesh quote<T>(id: str) -> result<T, error>
impl fn quote(id: str) -> result<f64, error> => ok(1.0)
impl fn quote(id: str) -> result<i64, error> => ok(1)
fn number(id: str) -> result<f64, error> => quote<f64>(id)
fn count(id: str) -> result<i64, error> => quote<i64>(id)
fn text(id: str) -> result<str, error> => quote<str>(id)
mesh tied<T>(id: str) -> result<T, error>
impl fn tied(id: str) -> result<f64, error> => ok(1.0)
impl fn tied<T>(id: str) -> result<T, error> requires T in {f64, i64} => tied<T>(id)
fn tied_number(id: str) -> result<f64, error> => tied<f64>(id)
fn tied_count(id: str) -> result<i64, error> => tied<i64>(id)
mesh blocked<T>(id: str) -> result<T, error> { return blocked<T>(id) }
impl fn blocked(id: str) -> result<f64, error> => ok(1.0)
impl fn blocked<T>(id: str) -> result<T, error> requires T in {f64, i64} => blocked<T>(id)
fn blocked_number(id: str) -> result<f64, error> => blocked<f64>(id)
fn blocked_text(id: str) -> result<str, error> => blocked<str>(id)
test choices {
    assert eval number(id: ["a"]) == [_, ok(1.0)]
    assert eval count(id: ["a"]) == [_, ok(1)]
    assert eval text(id: ["a"]) == [_, ok("1")] #! operator/impl.missing GEN-40
    assert eval tied_number(id: ["a"]) == [_, ok(1.0)] #! operator/operator.ambiguous GEN-40
    assert eval tied_count(id: ["a"]) == [_, ok(1)]
    assert eval blocked_number(id: ["a"]) == [_, ok(1.0)] #! operator/operator.ambiguous GEN-40
    assert eval blocked_text(id: ["a"]) == [_, ok("1")]
}
"#,
    )]);
    let missing = checked
        .findings
        .iter()
        .find(|finding| finding.code == "operator/impl.missing")
        .unwrap();
    assert_eq!(missing.primary, "text");
    assert!(
        missing.message.contains("mesh `quote<str>`"),
        "{}",
        missing.message
    );
}

/// GEN-40.3: the block takes each set that has no candidate, so the table
/// of `f64` has the candidate and that of `str` the block itself.
#[test]
fn a_block_takes_the_sets_that_are_left() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
mesh quote<T>(id: str) -> result<T, error> { return quote<T>(id) }
impl fn quote(id: str) -> result<f64, error> => ok(1.0)
fn number(id: str) -> result<f64, error> => quote<f64>(id)
fn text(id: str) -> result<str, error> => quote<str>(id)
test both {
    assert eval number(id: ["a"]) == [_, ok(1.0)]
    assert eval text(id: ["a"]) == [_, ok("1")]
}
"#,
    )]);
    let tables = &checked.program.dispatch_tables;
    assert_eq!(tables.len(), 2);
    for table in tables {
        assert!(table.choices.is_empty());
        let chosen = table.default.as_ref().unwrap();
        let block = chosen.declaration == table.dispatch.declaration;
        assert_eq!(block, table.dispatch.generics[0].to_string() == "str");
    }
}

/// GEN-40.3: what restricts nothing is the block's, also where it states
/// what the mesh requires. Without a block it is an implementation.
#[test]
fn only_the_block_is_for_every_set() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
mesh plain{rate: f64 = 0.0}(id: str) -> result<f64, error> => ok(rate)
impl fn plain{const rate: f64}(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.default GEN-40
impl fn plain{const rate: f64}(id: str) -> f64 => 1.0 #! operator/impl.default GEN-40
impl fn plain{const rate: f64}(id: str) -> result<i64, error> => ok(1) #! operator/impl.result GEN-6
mesh open{rate: f64 = 0.0}(id: str) -> result<f64, error>
impl fn open{const rate: f64}(id: str) -> result<f64, error> => ok(rate)
mesh keyed<T>(k: T) -> result<T, error> requires T in {i64, str} => ok(k)
impl fn keyed<U>(k: U) -> result<U, error> requires U in {i64, str} => ok(k) #! operator/impl.default GEN-40
impl fn keyed<U>(k: U) -> result<U, error> requires U == i64 => ok(k)
impl fn keyed(k: str) -> result<str, error> => ok(k)
mesh pair<A, B>(k: A) -> result<B, error> { return pair<A, B>(k) }
impl fn pair<T>(k: T) -> result<T, error> => ok(k)
mesh live<const on: bool = true>(id: str) -> result<f64, error> => ok(0.0)
impl fn live(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.default GEN-40
impl fn live<const on: bool>(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.default GEN-40
impl fn live<const on: bool>(id: str) -> result<f64, error> requires on => ok(1.0)
"#,
    )]);
    assert!(
        checked
            .findings
            .iter()
            .filter(|finding| finding.code == "operator/impl.default")
            .all(|finding| ["plain", "keyed", "live"].contains(&finding.primary.as_str())),
        "{}",
        checked.report
    );
}

/// GEN-6d, GEN-40.3: a parameter that the mesh writes twice, a requirement that the
/// candidate repeats, and a condition that no argument fails.
#[test]
fn a_candidate_restricts_what_some_set_fails() {
    marked(&[(
        "m.hgl",
        r#"module m
mesh source<R>(id: str) -> result<R, error>
mesh couple<T>(id: str) -> result<tuple<T, T>, error> { return couple<T>(id) }
impl fn couple<U>(id: str) -> result<tuple<U, i64>, error> => source<tuple<U, i64>>(id) #! operator/impl.result GEN-6
impl fn couple(id: str) -> result<tuple<i64, i64>, error> => source<tuple<i64, i64>>(id)
impl fn couple<U>(id: str) -> result<tuple<U, U>, error> => source<tuple<U, U>>(id) #! operator/impl.default GEN-40
mesh summed<T>(k: T) -> result<T, error> requires add_(T, T) -> T => ok(k + k)
impl fn summed<U>(k: U) -> result<U, error> requires add_(U, U) -> U => ok(k + k) #! operator/impl.default GEN-40
impl fn summed<U>(k: U) -> result<U, error> requires add_(U, U) -> U && mul_(U, U) -> U => ok(k * k + k)
mesh level<const n: i64 = 1>(id: str) -> result<f64, error> => ok(0.0)
impl fn level<const n: i64>(id: str) -> result<f64, error> requires n == n => ok(1.0) #! operator/impl.default GEN-40
impl fn level<const n: i64>(id: str) -> result<f64, error> requires n == 1 || !(n != n) => ok(1.0) #! operator/impl.default GEN-40
impl fn level<const n: i64>(id: str) -> result<f64, error> requires n == n && n == 1 => ok(1.0)
impl fn level<const n: i64>(id: str) -> result<f64, error> requires n != n || n == 2 => ok(1.0)
"#,
    )]);
}

/// GEN-40.3: a condition that lists every value of a `bool` or an enum, or
/// all that the mesh itself admits, restricts nothing. One short of it does.
#[test]
fn a_candidate_that_lists_every_set_is_the_block() {
    marked(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
mesh live<const on: bool = true>(id: str) -> result<f64, error> => ok(0.0)
impl fn live<const on: bool>(id: str) -> result<f64, error> requires on == true || on == false => ok(1.0) #! operator/impl.default GEN-40
impl fn live<const on: bool>(id: str) -> result<f64, error> requires on in {true, false} => ok(1.0) #! operator/impl.default GEN-40
impl fn live<const on: bool>(id: str) -> result<f64, error> requires on in {true} => ok(1.0)
impl fn live<const on: bool>(id: str) -> result<f64, error> requires on == false => ok(1.0)
mesh taken<const side: Side = .buy>(id: str) -> result<f64, error> => ok(0.0)
impl fn taken<const side: Side>(id: str) -> result<f64, error> requires side in {.buy, .sell} => ok(1.0) #! operator/impl.default GEN-40
impl fn taken<const side: Side>(id: str) -> result<f64, error> requires side == .sell => ok(1.0)
mesh keyed<T>(k: T) -> result<T, error> requires T in {i64, str} => ok(k)
impl fn keyed<U>(k: U) -> result<U, error> requires U == str || U == i64 => ok(k) #! operator/impl.default GEN-40
impl fn keyed<U>(k: U) -> result<U, error> requires U == str || U == bool => ok(k)
"#,
    )]);
}

/// GEN-40.3: an option that the mesh ties to another is read with each value
/// of it, and an enum with no member has none to try.
#[test]
fn tied_and_empty_options_are_tried_together() {
    marked(&[(
        "m.hgl",
        r#"module m
enum Empty {}
mesh tied<const a: bool, const b: bool>(id: str) -> result<f64, error> requires a == b => ok(0.0)
impl fn tied<const a: bool, const b: bool>(id: str) -> result<f64, error> requires b == false => ok(1.0)
impl fn tied<const a: bool, const b: bool>(id: str) -> result<f64, error> requires a == true => ok(1.0)
impl fn tied<const a: bool, const b: bool>(id: str) -> result<f64, error> requires a == true || b == false => ok(1.0) #! operator/impl.default GEN-40
mesh void<const e: Empty, const b: bool>(id: str) -> result<f64, error> requires b => ok(0.0)
impl fn void<const e: Empty, const b: bool>(id: str) -> result<f64, error> requires b == true => ok(1.0) #! operator/impl.default GEN-40
mesh bare<const e: Empty, const f: Empty>(id: str) -> result<f64, error> => ok(0.0)
impl fn bare<const e: Empty, const f: Empty>(id: str) -> result<f64, error> requires e == f => ok(1.0) #! operator/impl.default GEN-40
"#,
    )]);
}

/// Checks a mesh with `count` options `o0`, `o1` and so on, each a `bool`, an
/// option `n` that is an `i64`, and a candidate for each condition: whether it takes every set.
#[track_caller]
fn check_many(count: usize, candidates: &[(&str, bool)]) {
    let options: Vec<_> = (0..count).map(|n| format!("const o{n}: bool")).collect();
    let head = format!(
        "many<{}, const n: i64>(id: str) -> result<f64, error>",
        options.join(", ")
    );
    let mut text = format!("module m\nmesh {head} => ok(0.0)\n");
    for (condition, every) in candidates {
        let mark = if *every {
            " #! operator/impl.default GEN-40"
        } else {
            ""
        };
        text += &format!("impl fn {head} requires {condition} => ok(1.0){mark}\n");
    }
    marked(&[("m.hgl", &text)]);
}

/// A condition that each of the options `range` meets with both its values.
fn both_values(range: std::ops::Range<usize>) -> String {
    let each: Vec<_> = range
        .map(|n| format!("(o{n} == true || o{n} == false)"))
        .collect();
    each.join(" && ")
}

/// GEN-40.3: only the options that a condition names are tried, so others do
/// not hide what it says, however many they are.
#[test]
fn options_that_no_condition_names_are_not_tried() {
    check_many(
        40,
        &[
            ("o0 == o0", true),
            ("o0 == true || o0 == false", true),
            ("o0 == true", false),
        ],
    );
}

/// GEN-40.3: the type of an option can be a parameter that the mesh bounds.
#[test]
fn an_option_is_tried_with_the_type_the_mesh_gives_it() {
    marked(&[(
        "m.hgl",
        r#"module m
mesh typed<T, const on: T>(k: T) -> result<T, error> requires T == bool => ok(k)
impl fn typed<U, const on: U>(k: U) -> result<U, error> requires U == bool && (on == true || on == false) => ok(k) #! operator/impl.default GEN-40
impl fn typed<U, const on: U>(k: U) -> result<U, error> requires U == bool && on == true => ok(k)
"#,
    )]);
}

/// GEN-40.3: conditions that share no option are judged apart, joined by
/// `&&` or by `||`, so their number does not multiply what is tried.
#[test]
fn conditions_that_share_no_option_are_judged_apart() {
    let restricted = format!("(o0 == false && {}) || o13 == false", both_values(1..13));
    check_many(
        40,
        &[
            (&both_values(0..40), true),
            (&format!("{} && o39 == true", both_values(0..39)), false),
            (&format!("({}) || o39 == true", both_values(0..39)), true),
            (&format!("!({}) || o39 == true", both_values(0..39)), false),
            (&restricted, false),
            (
                "(o0 == true && o1 == true) || o0 == false || o1 == false",
                true,
            ),
            ("(o0 == true && o1 == true) || o0 == false", false),
        ],
    );
}

/// GEN-40.3: where one option ties two conditions together, those that only
/// one of them names do not multiply what is tried. `n` has no list of values.
#[test]
fn conditions_that_share_one_option_come_apart_at_it() {
    let (a, b) = (both_values(0..19), both_values(19..39));
    check_many(
        40,
        &[
            (
                &format!("({a} && o39 == true) || ({b} && o39 == false)"),
                true,
            ),
            (
                &format!("({a} && o39 == true) || ({b} && o38 == true && o39 == false)"),
                false,
            ),
            (&format!("({a} && n == 1) || ({b} && !(n == 1))"), true),
            (&format!("({a} && n == 1) || ({b} && n == 2)"), false),
        ],
    );
}

/// GEN-16b.1–3, GEN-40.3: a graph's requirement may have a temporal
/// candidate, which that of a node may not. So the node is for fewer sets.
#[test]
fn a_requirement_repeated_in_a_node_restricts() {
    marked(&[(
        "m.hgl",
        r#"module m
operator tick<V>(value: V) -> V
impl fn tick(value: i64) -> i64 {
    when { return value }
}
impl const fn tick(value: str) -> str => value
mesh passed<T>(k: T) -> result<T, error> requires tick(T) -> T => ok(tick(k))
impl fn passed<U>(k: U) -> result<U, error> requires tick(U) -> U => ok(tick(k)) #! operator/impl.default GEN-40
impl fn passed<U>(k: U) -> result<U, error> requires tick(U) -> U {
    when { return ok(tick(k)) }
}
"#,
    )]);
}

/// GEN-40, GEN-39b.5–7: the key as it is declared, no option of the
/// candidate's own, `path` among them (MESH-9), and no value candidate.
#[test]
fn a_candidate_takes_the_key_as_declared() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Pair {
    a: i64
    b: i64
}
mesh price<const live: bool = true>(id: str) -> result<f64, error>
impl fn price(id: i64) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price(id: any) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price(id: str?) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price(const id: str) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price{const path: str}(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price(id: str, more: str) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl fn price<const live: bool = false>(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.parameter GEN-40
impl const fn price(id: str) -> result<f64, error> => ok(1.0) #! operator/impl.role GEN-40
mesh rated{rate: f64 = 0.0}(id: str) -> result<f64, error>
impl fn rated{const rate: f64}(held: str) -> result<f64, error> => ok(rate)
fn configured(id: str) -> result<f64, error> => rated{path: "b", rate: 2.0}(id)
mesh whole(k: atomic<Pair>) -> result<i64, error>
impl fn whole(k: Pair) -> result<i64, error> => ok(1) #! operator/impl.parameter GEN-40
impl fn whole(held: atomic<Pair>) -> result<i64, error> => ok(held.a)
test asked {
    assert eval configured(id: ["a"]) == [_, ok(2.0)]
    assert eval whole(k: [Pair(a: 1, b: 2)]) == [_, ok(1)]
}
"#,
    )]);
}

const KEYS: &str = "abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Derivative : Instrument { strike: i64 }
struct Option : Derivative {}
struct Future : Derivative {}
";

/// GEN-40, GEN-39b.1–4: the key in the selector's place.
#[test]
fn a_candidate_narrows_the_struct_of_the_key() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{KEYS}{}",
            r#"
struct Unrelated { id: str }
mesh price(what: atomic<Instrument>) -> result<i64, error>
impl fn price(what: atomic<Derivative>) -> result<i64, error> => ok(what.strike)
impl fn price<T>(what: atomic<T>) -> result<i64, error> requires T in {Share, Future} => ok(1)
impl fn price(what: atomic<Instrument>) -> result<i64, error> => ok(1) #! operator/impl.default GEN-40
impl fn price<T>(what: atomic<T>) -> result<i64, error> => ok(1) #! operator/impl.default GEN-40
impl fn price(what: Option) -> result<i64, error> => ok(1) #! operator/impl.parameter GEN-40
impl fn price(what: atomic<Unrelated>) -> result<i64, error> => ok(1) #! operator/impl.parameter GEN-40
"#
        ),
    )]);
    for finding in &checked.findings {
        assert_eq!(finding.primary, "what");
    }
}

/// GEN-40, GEN-39c, GEN-39d: the table of a dispatch, by the key's struct.
/// A struct that the program does not know takes the block (GEN-39f).
#[test]
fn the_struct_of_the_key_chooses() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{KEYS}{}",
            r#"
mesh price(what: atomic<Instrument>) -> result<i64, error> => ok(0)
impl fn price(what: atomic<Derivative>) -> result<i64, error> => ok(what.strike)
impl fn price(what: atomic<Future>) -> result<i64, error> => ok(1)
fn quoted(what: atomic<Instrument>) -> result<i64, error> => price(what)
test asked {
    assert eval quoted(what: [Share(id: "a")]) == [_, ok(0)]
}
"#
        ),
    )]);
    let [table] = checked.program.dispatch_tables.as_slice() else {
        panic!("{}", checked.report)
    };
    let mut chosen: Vec<_> = table
        .choices
        .iter()
        .map(|(ty, target)| {
            let (module, declaration) = target.declaration;
            let hgl_analyser::Detail::Callable(signature) =
                &checked.program.modules[module].details[declaration]
            else {
                unreachable!()
            };
            (ty.to_string(), signature.parameters[0].ty.to_string())
        })
        .collect();
    chosen.sort();
    let expected = [
        ("Future", "atomic<Future>"),
        ("Option", "atomic<Derivative>"),
        ("Share", "atomic<Instrument>"),
    ];
    assert_eq!(
        chosen,
        expected.map(|(ty, taken)| (ty.to_string(), taken.to_string()))
    );
    assert_eq!(table.default.as_ref(), Some(&table.dispatch));
}

/// GEN-40.1–2: a key whose type is a generic argument is the key of that set
/// alone. The struct that it inherits from is the key of another.
#[test]
fn a_parent_is_another_key() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{KEYS}{}",
            r#"
mesh absent<T>(k: T) -> result<i64, error>
impl fn absent(k: atomic<Instrument>) -> result<i64, error> => ok(1)
fn absent_share(k: atomic<Share>) -> result<i64, error> => absent<atomic<Share>>(k)
mesh price<T>(k: T) -> result<i64, error>
impl fn price(k: atomic<Instrument>) -> result<i64, error> => ok(1)
impl fn price(k: atomic<Share>) -> result<i64, error> => ok(2)
fn share(k: atomic<Share>) -> result<i64, error> => price<atomic<Share>>(k)
test asked {
    assert eval absent_share(k: [Share(id: "a")]) == [_, ok(1)] #! operator/impl.missing GEN-40
    assert eval share(k: [Share(id: "a")]) == [_, ok(2)]
}
"#
        ),
    )]);
    let program = &checked.program;
    let chosen: Vec<_> = program
        .dispatch_tables
        .iter()
        .filter_map(|table| table.default.as_ref())
        .map(|target| {
            let (module, declaration) = target.declaration;
            &program.modules[module].details[declaration]
        })
        .collect();
    let [hgl_analyser::Detail::Callable(signature)] = chosen.as_slice() else {
        panic!("{}", checked.report)
    };
    assert_eq!(signature.parameters[0].ty.to_string(), "atomic<Share>");
}

/// GEN-39d.2, GEN-39d.7, GEN-40: one report names each struct that is left,
/// and a struct of one test is none of another's.
#[test]
fn a_struct_that_no_candidate_takes_is_missing() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{KEYS}{}",
            r#"
mesh price(what: atomic<Instrument>) -> result<i64, error>
impl fn price(what: atomic<Derivative>) -> result<i64, error> => ok(what.strike)
impl fn price(what: atomic<Share>) -> result<i64, error> => ok(1)
mesh uncalled(what: atomic<Instrument>) -> result<i64, error>
fn quoted(what: atomic<Instrument>) -> result<i64, error> => price(what)
test covered {
    assert eval quoted(what: [Share(id: "a")]) == [_, ok(1)]
}
test one_more {
    struct Bond : Instrument {}
    struct Note : Instrument {}
    assert eval quoted(what: [Share(id: "a")]) == [_, ok(1)] #! operator/impl.missing GEN-40
}
"#
        ),
    )]);
    let report = &checked.findings[0];
    assert_eq!(report.primary, "quoted");
    for part in ["mesh `price`", "Bond", "Note"] {
        assert!(report.message.contains(part), "{}", report.message);
    }
}

/// GEN-39d.5, GEN-40, MESH-1.5: an ask counts where it stands in an
/// implementation of a mesh that is called, and where a mesh is given as a
/// function or taken by the `eval` itself.
#[test]
fn every_ask_that_is_reached_is_a_call() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
mesh absent(id: str) -> result<f64, error>
mesh outer(id: str) -> result<f64, error>
impl fn outer(id: str) -> result<f64, error> => absent(id)
fn asked(id: str) -> result<f64, error> => outer(id)
fn quotes(ids: list<str>) -> list<result<f64, error>> => map(absent, ids)
test calls {
    assert eval asked(id: ["a"]) == [_, ok(1.0)] #! operator/impl.missing GEN-40
    assert eval quotes(ids: [["a"]]) == [_, [ok(1.0)]] #! operator/impl.missing GEN-40
    assert eval absent(id: ["a"]) == [_, ok(1.0)] #! operator/impl.missing GEN-40
}
"#,
    )]);
    let mut names: Vec<_> = checked
        .findings
        .iter()
        .map(|f| f.primary.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["absent", "asked", "quotes"]);
    for finding in &checked.findings {
        assert!(
            finding
                .message
                .contains("mesh `absent` has no implementation"),
            "{}",
            finding.message
        );
    }
}

/// GEN-40, GEN-39g.2: a call of a mesh ends the search for rounds, so a
/// dispatch may be called again with its whole selector by way of a member.
/// A round inside one member is still one.
#[test]
fn an_ask_ends_the_search_for_rounds() {
    let checked = marked(&[(
        "m.hgl",
        &format!(
            "module m\n{KEYS}{}",
            r#"
dispatch label(what: atomic<Instrument>) -> result<i64, error> => price(what)
mesh price(what: atomic<Instrument>) -> result<i64, error> => label(what)
fn shown(what: atomic<Instrument>) -> result<i64, error> => label(what)
dispatch again(what: atomic<Instrument>) -> i64 => again(what) #! operator/dispatch.recursive GEN-39g
mesh around(what: atomic<Instrument>) -> result<i64, error> => ok(again(what))
fn turned(what: atomic<Instrument>) -> result<i64, error> => around(what)
test calls {
    assert eval shown(what: [Share(id: "a")]) == [_, ok(1)]
    assert eval turned(what: [Share(id: "a")]) == [_, ok(1)]
}
"#
        ),
    )]);
    assert_eq!(checked.findings[0].primary, "again");
}

/// GEN-40: the key's parts change neither the candidates nor the table. What
/// no candidate takes is still missing, and the key's own struct is the block's.
#[test]
fn the_struct_of_a_key_with_parts_chooses() {
    for parts in ["{type, .id}", "{type}"] {
        let checked = marked(&[(
            "m.hgl",
            &format!(
                "module m\n{KEYS}{}",
                r#"
mesh price(what: atomic<Instrument> with key PARTS) -> result<i64, error>
impl fn price(what: atomic<Derivative>) -> result<i64, error> => ok(what.strike)
impl fn price(what: atomic<Future>) -> result<i64, error> => ok(1)
mesh whole(what: atomic<Instrument> with key PARTS) -> result<i64, error> => ok(0)
impl fn whole(what: atomic<Instrument>) -> result<i64, error> => ok(1) #! operator/impl.default GEN-40
impl fn whole(what: Option) -> result<i64, error> => ok(1) #! operator/impl.parameter GEN-40
fn quoted(what: atomic<Instrument>) -> result<i64, error> => price(what)
fn optional(what: atomic<Option>) -> result<i64, error> => price(what)
test asked {
    assert eval quoted(what: [Share(id: "a")]) == [_, ok(0)] #! operator/impl.missing GEN-40
}
"#
                .replace("PARTS", parts)
            ),
        )]);
        assert!(
            checked.report.contains("has no implementation for Share"),
            "{}",
            checked.report
        );
        let [table] = checked.program.dispatch_tables.as_slice() else {
            panic!("{}", checked.report)
        };
        let mut chosen: Vec<_> = table.choices.iter().map(|(ty, _)| ty.to_string()).collect();
        chosen.sort();
        assert_eq!(chosen, ["Future", "Option"]);
    }
}

/// GEN-40.1–2, TYPE-25.7: a key with parts whose type chooses nothing is
/// taken as its plain `atomic`, and the generic arguments choose.
#[test]
fn a_concrete_key_with_parts_leaves_the_choice_to_the_arguments() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
struct Bond { id: str }
mesh quote<T>(what: atomic<Bond> with key {.id}) -> result<T, error>
impl fn quote(what: atomic<Bond>) -> result<i64, error> => ok(1)
fn count(what: atomic<Bond>) -> result<i64, error> => quote<i64>(what)
fn text(what: atomic<Bond>) -> result<str, error> => quote<str>(what)
test both {
    assert eval count(what: [Bond(id: "a")]) == [_, ok(1)]
    assert eval text(what: [Bond(id: "a")]) == [_, ok("a")] #! operator/impl.missing GEN-40
}
"#,
    )]);
    assert!(
        checked.report.contains("mesh `quote<str>`"),
        "{}",
        checked.report
    );
}

/// GEN-40: parts without the bare `type` let two structs share a member, so a
/// candidate below the key's struct warns, once and at the key. A field that
/// is called `type` is not the struct.
#[test]
fn a_key_without_type_warns_of_a_candidate_for_a_struct() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
abstract struct Instrument {
    id: str
    type: str
}
struct Share : Instrument {}
struct Option : Instrument {}
mesh by_id(what: atomic<Instrument> with key {.id}) -> result<i64, error> => ok(0) #! warning/mesh.key_struct GEN-40
impl fn by_id(what: atomic<Option>) -> result<i64, error> => ok(1)
impl fn by_id<T>(what: atomic<T>) -> result<i64, error> requires T is Share => ok(2)
mesh by_field(what: atomic<Instrument> with key {.type}) -> result<i64, error> #! warning/mesh.key_struct GEN-40
impl fn by_field(what: atomic<Option>) -> result<i64, error> => ok(1)
mesh by_struct(what: atomic<Instrument> with key {type, .id}) -> result<i64, error>
impl fn by_struct(what: atomic<Option>) -> result<i64, error> => ok(1)
mesh whole(what: atomic<Instrument>) -> result<i64, error>
impl fn whole(what: atomic<Option>) -> result<i64, error> => ok(1)
mesh block(what: atomic<Instrument> with key {.id}) -> result<i64, error> => ok(0)
mesh refused(what: atomic<Instrument> with key {.id}) -> result<i64, error> => ok(0)
impl fn refused(what: atomic<Instrument>) -> result<i64, error> => ok(1) #! operator/impl.default GEN-40
mesh concrete<T>(what: atomic<Share> with key {.id}) -> result<T, error>
impl fn concrete(what: atomic<Share>) -> result<i64, error> => ok(1)
mesh by_both(what: atomic<Instrument> with key {type, .type}) -> result<i64, error>
impl fn by_both(what: atomic<Option>) -> result<i64, error> => ok(1)
"#,
    )]);
    for finding in &checked.findings {
        assert_eq!(finding.primary, "what");
    }
    let related = checked
        .report
        .matches("a candidate for a struct below the key's");
    assert_eq!(related.count(), 3, "{}", checked.report);
}

/// GEN-13d, MESH-9.5: generic arguments that change without end reject where
/// the program is compiled, in the block and in a candidate.
#[test]
fn a_mesh_that_asks_for_ever_new_arguments_rejects() {
    for implementation in [
        "mesh quote<const N: i64>(id: str) -> result<i64, error> => quote<(N + 1)>(id)",
        "mesh quote<const N: i64>(id: str) -> result<i64, error>\n\
         impl fn quote<const N: i64>(id: str) -> result<i64, error> => quote<(N + 1)>(id)",
    ] {
        let checked = check(&[(
            "m.hgl",
            &format!(
                "module m\n{implementation}\n\
                 fn first(id: str) -> result<i64, error> => quote<0>(id)\n\
                 test t {{ assert eval first(id: [\"a\"]) == [_, ok(1)] }}\n"
            ),
        )]);
        let found = checked.summary();
        assert!(!found.is_empty(), "{implementation}");
        for report in found {
            assert!(
                report.contains("type/generic.instance_limit"),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-8, GEN-40.3, GEN-3e.3: the key binds a size by position. Only
/// an abstract struct can leave room for another type under an is bound.
#[test]
fn inferred_sizes_and_exact_struct_bounds_cover_the_block() {
    marked(&[(
        "m.hgl",
        r#"module m
mesh quote<const N: i64>(ids: atomic<list<i64, N>>) -> result<i64, error> requires N in {1, 2} => ok(0)
impl fn quote<const M: i64>(ids: atomic<list<i64, M>>) -> result<i64, error> requires M == 1 || M == 2 => ok(1) #! operator/impl.default GEN-40
mesh source<R>(id: str) -> result<R, error>
mesh sized<const N: i64>(id: str) -> result<list<i64, N>, error> requires N in {1, 2} => source<list<i64, N>>(id)
impl fn sized<const M: i64>(id: str) -> result<list<i64, M>, error> requires M == 1 || M == 2 => source<list<i64, M>>(id) #! operator/impl.default GEN-40
struct Leaf { x: i64 }
mesh item<T>(id: atomic<T>) -> result<i64, error> requires T is Leaf => ok(0)
impl fn item<U>(id: atomic<U>) -> result<i64, error> requires U == Leaf => ok(1) #! operator/impl.default GEN-40
"#,
    )]);
}

/// GEN-40: a name reused for the other size cannot override the key
/// and result bindings when the program selects its implementation.
#[test]
fn a_mesh_can_swap_the_names_of_two_inferred_sizes() {
    let checked = marked(&[(
        "m.hgl",
        r#"module m
mesh sized<const N: i64, const M: i64>(ids: atomic<list<i64, N>>) -> result<list<i64, M>, error>
impl fn sized<const M: i64, const N: i64>(ids: atomic<list<i64, M>>) -> result<list<i64, N>, error> => sized<M, N>(ids)
fn first(ids: atomic<list<i64, 2>>) -> result<list<i64, 3>, error> => sized<2, 3>(ids)
test choose {
    assert eval first(ids: [[1, 2]]) == [_, ok([1, 2, 3])]
}
"#,
    )]);
    let tables = &checked.program.dispatch_tables;
    assert_eq!(tables.len(), 1);
    let selected = tables[0].default.as_ref().unwrap();
    assert_eq!(selected.generics, tables[0].dispatch.generics);
}
