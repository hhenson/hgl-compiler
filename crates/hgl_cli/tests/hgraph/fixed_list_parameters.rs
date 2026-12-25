//! TYPE-10, GEN-5d, EXPR-9 on the C++ SDK: a fixed-size list given to a
//! `list<T>` or a `list<T>?` parameter, by a call or by a default
//! (hgl-compiler#2376), and brackets given to an `any` candidate
//! (hgl-compiler#2387). A connection of one given to a lifted value
//! function (hgl-compiler#1047), and the default option of a function given
//! as an argument (hgl-compiler#705).

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module probe.fixed_list_parameters

const L: list<i64, 2> = [4, 5]

const fn plain(xs: list<i64> = L) -> i64 => xs[1]
const fn maybe(xs: list<i64>? = L) -> i64 => if xs == null { 0 } else { xs[0] + xs[1] }
const fn braced{xs: list<i64>? = L}(a: i64) -> i64 => if xs == null { a } else { a + xs[1] }
const fn given(v: list<i64, 2>) -> i64 => maybe(v)
fn lifted(a: i64, const v: list<i64, 2>) -> i64 => a + maybe(v)
fn configured(a: i64, const xs: list<i64>? = L) -> i64 => a + maybe(xs)

operator choose(xs: list<i64>?) -> i64
impl const fn choose(xs: list<i64>?) -> i64 => maybe(xs)
const fn chosen(v: list<i64, 2>) -> i64 => choose(v)

struct Lot { size: i64 }
impl const fn convert(value: list<Lot>?) -> str => "lots"
const fn shown(value: list<Lot, 2>) -> str => format("{}", value)

operator pick<T>(x: T) -> str
impl const fn pick(x: any) -> str => "any"
impl const fn pick(x: set<i64>) -> str => "set"
const fn member() -> str {
    let members: set<i64> = [1, 2]
    return pick(members)
}

test a_call_gives_the_entries {
    assert given([7, 8]) == 15
    assert chosen([7, 8]) == 15
    assert braced{xs: L}(1) == 6
    assert maybe(null) == 0
}

test a_default_gives_the_entries {
    assert plain() == 5
    assert maybe() == 9
    assert braced(1) == 6
}

test a_graph_takes_the_entries {
    assert eval lifted(a: [1, 2], v: [7, 8]) == [16, 17]
    assert eval configured(a: [1, 2]) == [10, 11]
}

test a_nullable_converter_formats_a_fixed_list {
    assert shown([Lot(size: 1), Lot(size: 2)]) == "lots"
}

const fn count(xs: list<f64>) -> i64 {
    var found = 0
    for x in xs { found += 1 }
    return found
}
const fn count_maybe(xs: list<f64>?) -> i64 => if xs == null { 0 } else { count(xs) }
fn used(pair: list<f64, 2>) -> i64 => count(pair)
fn used_maybe(pair: list<f64, 2>) -> i64 => count_maybe(pair)
const fn one<T>(xs: T) -> i64 => 1
const fn all<...Ts>(xs: ...Ts) -> i64 => 2
fn used_written(pair: list<f64, 2>) -> i64 => one<list<f64>>(pair) + all<list<f64>>(pair)

const fn priced{const pattern: str = "{:.2f}"}(v: f64) -> str => format(pattern, v)
const fn apply(f: const fn(f64) -> str, v: f64) -> str => f(v)

test a_lifted_function_waits_for_the_whole_list {
    assert eval used(pair: [delta<list<f64, 2>>(updated: {0: 1.0}),
                              delta<list<f64, 2>>(updated: {1: 2.0})]) == [_, 2]
    assert eval used_maybe(pair: [delta<list<f64, 2>>(updated: {0: 1.0}),
                              delta<list<f64, 2>>(updated: {1: 2.0})]) == [_, 2]
    assert eval used_written(pair: [delta<list<f64, 2>>(updated: {0: 1.0}),
                              delta<list<f64, 2>>(updated: {1: 2.0})]) == [_, 3]
}

test a_given_function_takes_its_default_option {
    assert apply(priced, 1.5) == "1.50"
}

test brackets_at_an_any_are_a_list {
    assert pick([1, 2]) == "any"
    assert member() == "set"
}
"#;

/// TYPE-10, GEN-5d, EXPR-9, FN-12, FN-17: the program's cases run and pass.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn fixed_list_parameters_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("fixed-list-parameters");
    let file = write(&root, "probe.fixed_list_parameters.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
