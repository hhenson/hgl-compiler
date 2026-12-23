//! An atomic connection of a struct where an atomic of an abstract struct
//! it inherits from is expected (TYPE-3, TYPE-9, GEN-5).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{module, selected};

const NONE: [&str; 0] = [];

const SHAPES: &str = concat!(
    "abstract struct Shape { id: i64 }\n",
    "abstract struct Solid : Shape { volume: i64 }\n",
    "struct Round : Solid { r: f64 }\n",
);

/// TYPE-3: "A struct is a value where an abstract struct it inherits from
/// is expected, through any number of parents": the whole struct an atomic
/// connection carries is one, at a node, a graph, a result, an annotated
/// binding, a field, a branch, an operator's call and a nullable place.
#[test]
fn an_atomic_child_is_taken_where_an_atomic_parent_is_expected() {
    let checked = module(&format!(
        "{SHAPES}\
struct Holder {{ s: atomic<Shape> }}
fn id_of(s: atomic<Shape>) -> i64 {{ when {{ return s.id }} }}
fn id_graph(s: atomic<Shape>) -> i64 => id_of(s)
fn maybe(s: atomic<Shape>?) -> i64 {{ when valid(s) {{ return 1 }} }}

fn to_node(r: atomic<Round>) -> i64 => id_of(r)
fn to_graph(r: atomic<Round>) -> i64 => id_graph(r)
fn to_result(r: atomic<Round>) -> atomic<Shape> => r
fn to_parent(r: atomic<Round>) -> atomic<Solid> => r
fn to_binding(r: atomic<Round>) -> atomic<Shape> {{
    let s: atomic<Shape> = r
    return s
}}
fn to_field(r: atomic<Round>) -> Holder => Holder(s: r)
fn to_branch(c: bool, r: atomic<Round>, s: atomic<Shape>) -> atomic<Shape> =>
    if c {{ r }} else {{ s }}
fn to_nullable(r: atomic<Round>) -> i64 => maybe(r)

operator tag<T>(a: T) -> i64
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 1 }} }}
fn to_candidate(r: atomic<Round>) -> i64 => tag(r)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5: a candidate that takes the atomic as it is outranks one that
/// takes it as its parent, as of a bare struct.
#[test]
fn an_exact_atomic_candidate_outranks_an_atomic_parent() {
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 1 }} }}
impl fn tag(a: atomic<Round>) -> i64 {{ when {{ return 2 }} }}
fn chosen(r: atomic<Round>) -> i64 => tag(r)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5l, TYPE-14: a `?` that marks omission, on the argument or on a
/// parameter, does not stop the candidate for the atomic itself outranking
/// the one for an atomic of its parent.
#[test]
fn an_exact_atomic_candidate_outranks_an_atomic_parent_past_omission_marks() {
    for (exact, parent, given) in [
        ("atomic<Round>", "atomic<Shape>", "atomic<Round>?"),
        ("atomic<Round>?", "atomic<Shape>?", "atomic<Round>?"),
        ("atomic<Round>?", "atomic<Shape>", "atomic<Round>"),
        ("atomic<Round>", "atomic<Shape>?", "atomic<Round>"),
    ] {
        let ready = |ty: &str| if ty.ends_with('?') { " valid(a)" } else { "" };
        let (exact_ready, parent_ready) = (ready(exact), ready(parent));
        let checked = module(&format!(
            "{SHAPES}\
operator tag<T>(a: T) -> i64
impl fn tag(a: {parent}) -> i64 {{ when{parent_ready} {{ return 1 }} }}
impl fn tag(a: {exact}) -> i64 {{ when{exact_ready} {{ return 2 }} }}
fn chosen(r: {given}) -> i64 => tag(r)
"
        ));
        // Two `?` candidates are warned about where they are declared
        // (GEN-6); the call itself is not refused.
        assert!(
            checked
                .summary()
                .iter()
                .all(|line| line.contains("operator.candidates_tie")),
            "{exact} {parent} {given}: {}",
            checked.report
        );
        assert_eq!(
            selected(&checked, "chosen"),
            [format!("tag({exact})")],
            "{}",
            checked.report
        );
    }
    // FN-3: a constant wired into either atomic ranks by what each holds,
    // past the parameter's mark.
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 1 }} }}
impl fn tag(a: atomic<Round>?) -> i64 {{ when valid(a) {{ return 2 }} }}
fn chosen() -> i64 => tag(Round(id: 1, volume: 2, r: 1.0))
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "chosen"),
        ["tag(atomic<Round>?)"],
        "{}",
        checked.report
    );
}

/// FN-17b, GEN-2b: a generic candidate passed as a callback is given an
/// atomic for its `atomic<...>` place, so the two atomics are matched and
/// say what its parameter is, as they do at a direct call.
#[test]
fn an_atomic_callback_input_binds_a_candidates_parameter() {
    let checked = module(
        "operator size_of<X>(xs: X) -> i64
impl fn size_of<T>(xs: atomic<list<T>>) -> i64 { when { return 1 } }
fn apply(f: fn(atomic<list<i64>>) -> i64, xs: atomic<list<i64>>) -> i64 => f(xs)
fn direct(xs: atomic<list<i64>>) -> i64 => size_of(xs)
fn passed(xs: atomic<list<i64>>) -> i64 => apply(size_of, xs)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5d, GEN-5l: a value candidate takes an `atomic<S>` as its S, which is
/// no widening, so it stays selected beside a candidate for an atomic of S's
/// parent.
#[test]
fn a_lifted_exact_candidate_outranks_an_atomic_parent() {
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl const fn tag(a: Round) -> i64 => 1
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 2 }} }}
fn chosen(r: atomic<Round>) -> i64 => tag(r)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "chosen"),
        ["lifted tag(Round)"],
        "{}",
        checked.report
    );
}

/// GEN-5l, TYPE-14: a `?` on either parameter, or on the argument, marks
/// omission and does not change which candidate takes the value itself.
#[test]
fn a_lifted_candidate_outranks_an_atomic_parent_past_omission_marks() {
    for (value, temporal, ready, given) in [
        ("Round", "atomic<Shape>?", " valid(a)", "atomic<Round>"),
        ("Round?", "atomic<Shape>", "", "atomic<Round>"),
        ("Round?", "atomic<Shape>?", " valid(a)", "atomic<Round>"),
        ("Round?", "atomic<Shape>?", " valid(a)", "atomic<Round>?"),
    ] {
        let checked = module(&format!(
            "{SHAPES}\
operator tag<T>(a: T) -> i64
impl const fn tag(a: {value}) -> i64 => 1
impl fn tag(a: {temporal}) -> i64 {{ when{ready} {{ return 2 }} }}
fn chosen(r: {given}) -> i64 => tag(r)
"
        ));
        // Two `?` candidates are warned about where they are declared
        // (GEN-6); the call itself is not refused.
        assert!(
            checked
                .summary()
                .iter()
                .all(|line| line.contains("operator.candidates_tie")),
            "{value} {temporal}: {}",
            checked.report
        );
        assert_eq!(
            selected(&checked, "chosen"),
            [format!("lifted tag({value})")],
            "{}",
            checked.report
        );
    }
}

/// GEN-2b, GEN-2e: an argument at a `T?`, or beside an atomic connection,
/// that does not widen T is read with the type T was decided as, which
/// says what a constructor written there is of.
#[test]
fn a_constructor_that_widens_nothing_is_read_with_the_decided_type() {
    let checked = module(
        "struct Box<T> { value: T }
const fn f<T>(a: T, b: T?) -> i64 => 1
fn node<T>(a: atomic<T>, b: atomic<T>) -> i64 { when { return 1 } }
fn bare<T>(a: T, b: T) -> i64 { when { return 1 } }
const fn optional(p: Box<f64>) -> i64 => f(p, Box(value: 1))
fn wrapped(p: atomic<Box<f64>>) -> i64 => node(p, Box(value: 1))
fn connected(p: atomic<Box<f64>>) -> i64 => bare(p, Box(value: 1))
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-3: "a `list<Child>` is no `list<Base>`", inside an atomic too, and
/// a parent is no child.
#[test]
fn an_atomic_widens_no_part_of_its_payload() {
    let checked = module(&format!(
        "{SHAPES}\
fn down(s: atomic<Shape>) -> atomic<Round> => s
fn listed(s: atomic<list<Round>>) -> atomic<list<Shape>> => s
fn keyed(s: atomic<dict<str, Round>>) -> atomic<dict<str, Shape>> => s
fn entries(s: dict<str, atomic<Round>>) -> dict<str, atomic<Shape>> => s
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:47 type/type.mismatch EXPR-5",
            "m.hgl:6:61 type/type.mismatch EXPR-5",
            "m.hgl:7:70 type/type.mismatch EXPR-5",
            "m.hgl:8:72 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8, TYPE-3: a standalone request for an atomic child makes the
/// candidate written for its atomic parent.
#[test]
fn an_instantiate_request_of_an_atomic_child_makes_the_parent_candidate() {
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl fn tag<const n: i64 = 1>(a: atomic<Shape>) -> i64 {{ when {{ return n }} }}
instantiate tag<atomic<Round>>
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(checked.modules()[0].instantiation_requests.len(), 1);
}

/// GEN-2b, condition 6: "the order of two such arguments does not
/// matter", whatever is written around the parameter: an `atomic<T>`, a
/// `T?`, both, or a bare T given two atomic connections. A function, a
/// graph, an operator and an argument that settles in the graph widen
/// alike.
#[test]
fn a_parent_widens_a_parameter_in_either_order() {
    for (parameter, child, parent) in [
        ("atomic<T>", "atomic<Round>", "atomic<Shape>"),
        ("atomic<T>?", "atomic<Round>", "atomic<Shape>"),
        ("T", "atomic<Round>", "atomic<Shape>"),
        ("T?", "Round", "Shape"),
    ] {
        let checked = module(&format!(
            "{SHAPES}\
fn node<T>(a: {parameter}, b: {parameter}) -> i64 {{ when valid(a) {{ return 1 }} }}
fn graph<T>(a: {parameter}, b: {parameter}) -> i64 => 1
operator tag<T>(a: {parameter}, b: {parameter}) -> i64
impl fn tag<T>(a: {parameter}, b: {parameter}) -> i64 {{ when valid(a) {{ return 1 }} }}

fn same(x: {child}) -> {child} => x
fn node_child(x: {child}, y: {parent}) -> i64 => node(x, y)
fn node_parent(x: {child}, y: {parent}) -> i64 => node(y, x)
fn graph_child(x: {child}, y: {parent}) -> i64 => graph(x, y)
fn graph_parent(x: {child}, y: {parent}) -> i64 => graph(y, x)
fn tag_child(x: {child}, y: {parent}) -> i64 => tag(x, y)
fn tag_parent(x: {child}, y: {parent}) -> i64 => tag(y, x)
fn late_child(x: {child}, y: {parent}) -> i64 => node(same(x), y)
fn late_parent(x: {child}, y: {parent}) -> i64 => node(y, same(x))
"
        ));
        assert_eq!(checked.summary(), NONE, "{parameter}: {}", checked.report);
    }
}

/// Each later parent widens what the arguments before it decided.
#[test]
fn an_atomic_parameter_widens_through_every_parent() {
    let orders = [
        "r, s, h", "r, h, s", "s, r, h", "s, h, r", "h, r, s", "h, s, r",
    ];
    let graphs: String = orders
        .iter()
        .enumerate()
        .map(|(index, order)| {
            format!(
                "fn g{index}(r: atomic<Round>, s: atomic<Solid>, h: atomic<Shape>) \
-> i64 => f({order})\n"
            )
        })
        .collect();
    let checked = module(&format!(
        "{SHAPES}\
fn f<T>(a: atomic<T>, b: atomic<T>, c: atomic<T>) -> i64 {{ when {{ return 1 }} }}
{graphs}"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-3: "a `list<Child>` is no `list<Base>`", so a parameter written
/// as a `list<T>` is not widened, in either order.
#[test]
fn a_listed_parameter_is_not_widened_in_either_order() {
    let checked = module(&format!(
        "{SHAPES}\
fn f<T>(a: atomic<list<T>>, b: atomic<list<T>>) -> i64 {{ when {{ return 1 }} }}
fn child(x: atomic<list<Round>>, y: atomic<list<Shape>>) -> i64 => f(x, y)
fn parent(x: atomic<list<Round>>, y: atomic<list<Shape>>) -> i64 => f(y, x)
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:73 type/type.mismatch EXPR-5",
            "m.hgl:7:74 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-7: a parameter first decided while a generic graph's
/// instance settles its arguments is widened there too, at a `U?` as at a
/// bare `U`.
#[test]
fn a_parent_widens_a_parameter_decided_as_inputs_settle() {
    let checked = module(&format!(
        "{SHAPES}\
operator wanted<T>(input: T) -> bool
impl const fn wanted<T>(input: T) -> bool => false
impl fn wanted(input: i64) -> bool {{ when {{ return input > 0 }} }}
const fn as_shape() -> Shape => Round(id: 2, volume: 3, r: 2.0)
const fn first<U>(a: U?, b: U?) -> i64 => 1
fn wide<T>(const input: T) -> i64 {{
    let chosen = if wanted(input) {{ Round(id: 1, volume: 2, r: 1.0) }}
    let copied = first(chosen, as_shape())
    return 0
}}
fn used() -> i64 => wide(1)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-16: a `delta<atomic<T>>` is the T it is of, so it widens too.
#[test]
fn a_parent_widens_an_atomic_delta_in_either_order() {
    let checked = module(&format!(
        "{SHAPES}\
const fn f<T>(a: delta<atomic<T>>, b: delta<atomic<T>>) -> i64 => 1
fn g(x: atomic<Round>, y: atomic<Shape>) -> i64 {{ when {{ return f(x, y) + f(y, x) }} }}
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5o, FN-4: a value candidate for the parent and a temporal one for
/// its atomic both widen an atomic child, so the connection selects the
/// temporal one, as it does for the parent itself.
#[test]
fn a_temporal_atomic_parent_outranks_a_lifted_parent() {
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl const fn tag(a: Shape) -> i64 => 1
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 2 }} }}
fn child(r: atomic<Round>) -> i64 => tag(r)
fn parent(s: atomic<Shape>) -> i64 => tag(s)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for function in ["child", "parent"] {
        assert_eq!(
            selected(&checked, function),
            ["tag(atomic<Shape>)"],
            "{}",
            checked.report
        );
    }
}
