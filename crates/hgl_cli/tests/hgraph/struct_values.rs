//! Structs and value parameters on hgraph: a field's size worked out from a
//! struct's own parameter (TYPE-10), and a value parameter that is a struct
//! (GEN-2, GEN-10).

use super::*;

/// Runs `source`, the module `name`, on the SDK, where each of its `count`
/// cases passes.
fn passes(name: &str, source: &str, count: usize) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("demo.{name}.hgl"), source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with(&format!(
            "executable cases: {count} passed, 0 failed, 0 not run\n"
        )),
        "{stdout}"
    );
}

/// TYPE-10, GEN-10, NUM-1 (#2459): a field's size, a field's generic
/// argument and a parent's are worked out from the struct's own parameter,
/// `//` and `%` rounding down, and such a struct is a node's input and
/// result.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn sizes_worked_out_from_a_parameter_run_on_the_sdk() {
    passes(
        "struct_sizes",
        r#"module demo.struct_sizes
struct Sized<const N: i64> {
    a: list<i64, N>
    b: list<i64, N + 1>
}
struct Box<const N: i64> { v: list<i64, N> }
struct Plain<N> { v: list<i64, N + 1> }
struct Sizes<const N: i64, const M: i64> {
    minus: list<i64, N * 2 - M>
    quotient: list<i64, N // M>
    remainder: list<i64, (N - 7) % M>
    negated: list<i64, -N + 7>
    boxes: list<Box<N + 1>, 1>
    plain: Plain<N - 1>
}
abstract struct Parent<const N: i64> { v: list<i64, N> }
struct Child<const N: i64> : Parent<N + 1> { w: list<str, N + 1> }
struct Row<const N: i64, ...Ts> {
    cells: tuple<...Ts>
    v: list<i64, N + 1>
}

const fn parent(child: Child<1>) -> Parent<2> => child
const fn sizes() -> Sizes<4, 2> => Sizes<4, 2>(
    minus: [1, 2, 3, 4, 5, 6],
    quotient: [1, 2],
    remainder: [9],
    negated: [1, 2, 3],
    boxes: [Box<5>(v: [1, 2, 3, 4, 5])],
    plain: Plain<3>(v: [1, 2, 3, 4]),
)

fn pass(sizes: Sizes<4, 2>) -> Sizes<4, 2> {
    when all_valid(sizes) { return sizes }
}

test a_size {
    let xs: list<i64, 2> = [1, 2]
    let z: list<i64, 3> = [5, 6, 7]
    assert Sized<2>(a: xs, b: z).b == [5, 6, 7]
}

test each_operation {
    assert sizes().minus[5] == 6
    assert sizes().remainder == [9]
    assert sizes().boxes[0].v[4] == 5
    assert sizes().plain.v[3] == 4
}

test a_parent {
    assert parent(Child<1>(v: [1, 2], w: ["a", "b"])).v == [1, 2]
}

test beside_a_pack {
    assert Row<1, str, i64>(cells: ("a", 1), v: [1, 2]).v[1] == 2
}

test a_node { assert eval pass([sizes()]) == [sizes()] }
"#,
        5,
    );
}

/// GEN-2, UNIT-13 (#2476): an instance whose value parameter is a struct, a
/// field of one, a list of them or what a call computes reads the constant
/// it is given, in a value function and in a node.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_instance_of_a_struct_value_runs_on_the_sdk() {
    passes(
        "struct_arguments",
        r#"module demo.struct_arguments
struct Settings { width: i64 }
struct Outer { inner: Settings }
const settings: Settings = Settings(width: 3)
const same: Settings = Settings(width: 3)
const outer: Outer = Outer(inner: Settings(width: 5))
const both: list<Settings> = [settings, same]
const maybe: Settings? = Settings(width: 4)
const fn three() -> i64 => 3
const computed: i64 = three()
const perhaps: i64? = three()

const fn width<const s: Settings>() -> i64 => s.width
const fn total<const xs: list<Settings>>() -> i64 => xs[0].width + xs[1].width
const fn count<const n: i64>() -> i64 => n
const fn more<const s: Settings>() -> i64 => width<s>() + 1
const fn held<const s: Settings?>() -> i64 => if s != null { s.width } else { 0 }
const fn counted<const n: i64?>() -> i64 => if n != null { n } else { 0 }
fn times<const s: Settings>(x: i64) -> i64 {
    when { return x * s.width }
}
fn scaled<const s: Settings?>(x: i64) -> i64 {
    when { return if s != null { x * s.width } else { x } }
}

test a_struct { assert width<settings>() == 3 }
test two_names { assert width<same>() == width<settings>() }
test a_field { assert width<outer.inner>() == 5 }
test a_list { assert total<both>() == 6 }
test what_a_call_computes { assert count<computed>() == 3 }
test passed_on { assert more<settings>() == 4 }
test a_node { assert eval times<settings>([1, 2]) == [3, 6] }
test a_nullable_struct { assert held<maybe>() == 4 }
test a_nullable_number { assert counted<perhaps>() == 3 }
test a_nullable_in_a_node { assert eval scaled<maybe>([1, 2]) == [4, 8] }
"#,
        10,
    );
}
