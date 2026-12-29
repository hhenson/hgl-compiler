//! MESH-1, MESH-9 and MESH-10 at the declaration and at an ask.

use crate::common::marked;
use hgl_analyser::DeclarationKind;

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
