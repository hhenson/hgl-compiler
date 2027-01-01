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

/// GEN-41: R6 chooses the nearer parent under `atomic`, independent of
/// declaration order. R5 still gives the exact candidate priority.
#[test]
fn nearer_atomic_parent_wins_after_exactness() {
    let checked = module(&format!(
        "{SHAPES}\
operator tag<T>(a: T) -> i64
impl fn tag(a: atomic<Shape>) -> i64 {{ when {{ return 1 }} }}
impl fn tag(a: atomic<Solid>) -> i64 {{ when {{ return 2 }} }}
fn nearer(r: atomic<Round>) -> i64 => tag(r)

operator exact<T, U>(a: T, b: U) -> i64
impl fn exact(a: atomic<Solid>, b: i64) -> i64 {{ when {{ return 1 }} }}
impl fn exact<B>(a: atomic<Round>, b: B) -> i64 {{ when {{ return 2 }} }}
fn unchanged(r: atomic<Round>) -> i64 => exact(r, 1)

operator mixed<T>(a: T) -> i64
impl fn mixed(a: atomic<Shape>) -> i64 {{ when {{ return 1 }} }}
impl const fn mixed(a: Solid) -> i64 => 2
fn lifted_nearer(r: atomic<Round>) -> i64 => mixed(r)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(selected(&checked, "nearer"), ["tag(atomic<Solid>)"]);
    assert_eq!(selected(&checked, "unchanged"), ["exact(atomic<Round>, B)"]);
    assert_eq!(selected(&checked, "lifted_nearer"), ["lifted mixed(Solid)"]);
}

/// GEN-41: parent distance compares instantiated types. A written-out
/// parent still outranks a nearer parent with a generic parameter.
#[test]
fn generic_parent_specificity_uses_the_call_bindings() {
    let checked = module(
        "abstract struct Shape { name: str }
abstract struct Sized<S> : Shape { size: S }
abstract struct Sided<A> : Sized<A> { sides: A }
struct Tile : Sided<i64> {}

operator kind<T, U>(key: U, value: T) -> str
impl const fn kind<A>(key: A, value: Sided<A>) -> str => \"near\"
impl const fn kind<B>(key: B, value: Sized<B>) -> str => \"far\"
const fn nearer(value: Tile) -> str => kind(1, value)

operator written<T, U>(key: U, value: T) -> str
impl const fn written<A>(key: A, value: Sided<A>) -> str => \"near\"
impl const fn written<B>(key: B, value: Shape) -> str => \"written\"
const fn fully_written(value: Tile) -> str => written(1, value)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(selected(&checked, "nearer"), ["kind(A, Sided<A>)"]);
    assert_eq!(selected(&checked, "fully_written"), ["written(B, Shape)"]);
}

/// GEN-41, GEN-5e: unrelated parents tie at their parameter. A nearer
/// parent and another parameter can trade specificity without a winner.
#[test]
fn parent_specificity_combines_with_the_other_parameters() {
    let checked = module(
        "abstract struct Shape { name: str }
abstract struct Flat : Shape { sides: i64 }
abstract struct Priced { price: f64 }
struct Tile : Flat, Priced {}

operator tied<T>(value: T) -> str
impl const fn tied(value: Flat) -> str => \"flat\"
impl const fn tied(value: Priced) -> str => \"priced\"
const fn unrelated(value: Tile) -> str => tied(value)

operator other<T, U>(value: T, key: U) -> str
impl const fn other<B>(value: Flat, key: B) -> str => \"flat\"
impl const fn other(value: Priced, key: i64) -> str => \"priced\"
const fn breaks_tie(value: Tile) -> str => other(value, 1)

operator opposed<T, U>(value: T, key: U) -> str
impl const fn opposed<B>(value: Flat, key: B) -> str => \"near\"
impl const fn opposed(value: Shape, key: i64) -> str => \"far\"
const fn conflict(value: Tile) -> str => opposed(value, 1)
",
    );
    let findings = checked.summary();
    assert_eq!(findings.len(), 2, "{}", checked.report);
    assert!(
        findings
            .iter()
            .all(|line| line.contains("operator.ambiguous")),
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "breaks_tie"), ["other(Priced, i64)"]);
}

/// GEN-41, GEN-5e (hgl_spec#671): each candidate outranks the next on
/// one parameter. All three reach the ambiguity in any declaration order.
#[test]
fn a_cycle_of_parent_preferences_leaves_the_call_ambiguous() {
    let parents = "abstract struct XFar {}
abstract struct XNear : XFar {}
abstract struct XOther {}
struct X : XNear, XOther {}
abstract struct YFar {}
abstract struct YNear : YFar {}
abstract struct YOther {}
struct Y : YNear, YOther {}
abstract struct ZFar {}
abstract struct ZNear : ZFar {}
abstract struct ZOther {}
struct Z : ZNear, ZOther {}
operator pick<A, B, C>(x: A, y: B, z: C) -> i64";
    let candidates = [
        "impl const fn pick(x: XNear, y: YOther, z: ZFar) -> i64 => 1",
        "impl const fn pick(x: XFar, y: YNear, z: ZOther) -> i64 => 2",
        "impl const fn pick(x: XOther, y: YFar, z: ZNear) -> i64 => 3",
    ];
    let call = "const fn choose(x: X, y: Y, z: Z) -> i64 => pick(x, y, z)";
    for [first, second, third] in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let checked = module(
            &[
                parents,
                candidates[first],
                candidates[second],
                candidates[third],
                call,
            ]
            .join("\n"),
        );
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "operator/operator.ambiguous",
            "{}",
            checked.report
        );
        assert!(
            checked
                .report
                .contains("3 value candidates of operator `pick`"),
            "{}",
            checked.report
        );
    }
}

/// GEN-5l.2, GEN-5e.3, GEN-41: opposing widenings in written tuple
/// entries make the call ambiguous at R5.
#[test]
fn crossed_tuple_widenings_precede_parent_specificity() {
    let checked = module(
        "abstract struct Shape {}
abstract struct Flat : Shape {}
struct Square : Flat {}
operator pick<T, P>(s: T, pair: P) -> i64
impl const fn pick(s: Flat, pair: tuple<i64?, i64>) -> i64 => 1
impl const fn pick(s: Shape, pair: tuple<i64, i64?>) -> i64 => 2
const fn call(s: Square) -> i64 => pick(s, (1, 2))
",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
}

/// GEN-5l.2, GEN-5e.3, GEN-41: a list entry can cross the widening
/// preference of its enclosing tuple's other entry in either order.
#[test]
fn crossed_tuple_and_list_widenings_precede_parent_specificity() {
    let parents = "abstract struct Shape {}
abstract struct Flat : Shape {}
struct Square : Flat {}
operator pick<T, P>(s: T, pair: P) -> i64";
    let flat = "impl const fn pick(s: Flat, pair: tuple<i64?, list<i64>>) -> i64 => 1";
    let shape = "impl const fn pick(s: Shape, pair: tuple<i64, list<i64?>>) -> i64 => 2";
    let call = "const fn call(s: Square) -> i64 => pick(s, (1, [2]))";
    for [first, second] in [[flat, shape], [shape, flat]] {
        let checked = module(&[parents, first, second, call].join("\n"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
    }
}

/// GEN-5l.2 and GEN-5e.3: a dictionary value can widen in the opposite
/// direction from an entry in a sibling list.
#[test]
fn crossed_list_and_dictionary_widenings_are_ambiguous() {
    let operator = "operator pick<P>(pair: P) -> i64";
    let left = "impl const fn pick(pair: tuple<list<i64?>, dict<i64, i64>>) -> i64 => 1";
    let right = "impl const fn pick(pair: tuple<list<i64>, dict<i64, i64?>>) -> i64 => 2";
    let call = "const fn call() -> i64 => pick(([1], {2: 3}))";
    for [first, second] in [[left, right], [right, left]] {
        let checked = module(&[operator, first, second, call].join("\n"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
    }
}

/// GEN-5l.2, GEN-5l.6 and GEN-5e.3: a contextual member in a list
/// compares its nullable and nonnullable places like a direct argument.
#[test]
fn crossed_list_and_contextual_member_widenings_are_ambiguous() {
    let declarations = "enum Color { red, green }
operator shade<P>(pair: P) -> i64";
    let left = "impl const fn shade(pair: tuple<list<i64?>, list<Color>>) -> i64 => 1";
    let right = "impl const fn shade(pair: tuple<list<i64>, list<Color?>>) -> i64 => 2";
    let call = "const fn colors() -> i64 => shade(([1], [.red]))";
    for [first, second] in [[left, right], [right, left]] {
        let checked = module(&[declarations, first, second, call].join("\n"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
    }
}

/// GEN-41 and TYPE-14: contextual literals with no struct to widen
/// give neither candidate a nearer parent.
#[test]
fn parent_specificity_needs_an_actual_struct_to_widen() {
    let checked = module(
        "abstract struct Shape {}
abstract struct Flat : Shape {}
struct Square : Flat {}
operator optional<T>(x: T) -> i64
impl const fn optional(x: Flat?) -> i64 => 1
impl const fn optional(x: Shape?) -> i64 => 2
const fn nothing() -> i64 => optional(null)

operator listed<T>(x: T) -> i64
impl const fn listed(x: list<Flat>) -> i64 => 1
impl const fn listed(x: list<Shape>) -> i64 => 2
const fn empty() -> i64 => listed([])
const fn with_element(x: Square) -> i64 => listed([x])
struct Triangle : Flat {}
const fn mixed(x: Square, y: Triangle) -> i64 => listed([x, y])
operator grouped<T>(x: T) -> i64
impl const fn grouped(x: set<Shape>) -> i64 => 1
impl const fn grouped(x: set<Flat>) -> i64 => 2
const fn group(x: Square) -> i64 => grouped([x])
",
    );
    let errors: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code.starts_with("operator/"))
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        errors,
        ["operator/operator.ambiguous", "operator/operator.ambiguous"],
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "with_element"), ["listed(list<Flat>)"]);
    assert_eq!(selected(&checked, "mixed"), ["listed(list<Flat>)"]);
    assert_eq!(selected(&checked, "group"), ["grouped(set<Flat>)"]);
}

/// TYPE-3, TYPE-11, GEN-5d: a window of a child lifts to a list of it, and a
/// `list<Child>` is no `list<Base>`. Neither candidate admits it, so GEN-41
/// has nothing to rank. A list of the child itself does.
#[test]
fn a_lifted_window_of_a_child_is_no_list_of_its_parent() {
    let types = "abstract struct Shape {}
abstract struct Flat : Shape {}
struct Square : Flat {}
operator tier<T>(xs: T) -> i64
impl const fn tier(xs: list<Flat>) -> i64 => 1
impl const fn tier(xs: list<Shape>) -> i64 => 2
";
    let call = "fn windowed(w: rolling_window<Square, 3>) -> i64 => tier(w)\n";
    let checked = module(&format!("{types}{call}"));
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
    let own = "impl const fn tier(xs: list<Square>) -> i64 => 3\n";
    let checked = module(&format!("{types}{own}{call}"));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "windowed"),
        ["lifted tier(list<Square>)"]
    );
}

/// GEN-5e.4 and GEN-41: the fourth candidate outranks each generic
/// parent candidate, whose preferences among themselves form a cycle.
#[test]
fn an_outright_r6_winner_survives_a_cycle_among_the_losers() {
    let parents = "abstract struct Far<T> { far: T }
abstract struct Near<T> : Far<T> {}
abstract struct Other<T> { other: T }
struct Leaf : Near<i64>, Other<i64> {}
operator pick<T, A, B, C>(key: T, a: A, b: B, c: C) -> i64";
    let cycle = "impl const fn pick<T>(key: T, a: Near<T>, b: Other<T>, c: Far<T>) -> i64 => 1
impl const fn pick<T>(key: T, a: Far<T>, b: Near<T>, c: Other<T>) -> i64 => 2
impl const fn pick<T>(key: T, a: Other<T>, b: Far<T>, c: Near<T>) -> i64 => 3";
    let winner =
        "impl const fn pick(key: i64, a: Near<i64>, b: Near<i64>, c: Near<i64>) -> i64 => 4";
    let call = "const fn choose(x: Leaf) -> i64 => pick(1, x, x, x)";
    for [first, second] in [[winner, cycle], [cycle, winner]] {
        let checked = module(&[parents, first, second, call].join("\n"));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert_eq!(
            selected(&checked, "choose"),
            ["pick(i64, Near<i64>, Near<i64>, Near<i64>)"]
        );
    }
}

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
    assert_eq!(selected(&checked, "chosen"), ["tag(atomic<Round>)"]);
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

/// GEN-5l, TYPE-14: omission on an atomic is ignored. Taking its
/// payload as a nullable widens it, tying a parent widening.
#[test]
fn a_lifted_nullable_is_not_an_exact_match() {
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
        let errors: Vec<_> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .filter(|code| !code.contains("operator.candidates_tie"))
            .collect();
        if value == "Round" {
            assert!(errors.is_empty(), "{}", checked.report);
            assert_eq!(selected(&checked, "chosen"), ["lifted tag(Round)"]);
        } else {
            assert_eq!(
                errors,
                ["operator/operator.ambiguous"],
                "{}",
                checked.report
            );
        }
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

/// GEN-2b.6, TYPE-3: T becomes Shape in either order. The list stays
/// invariant, so the mismatch belongs to x even when it comes first.
#[test]
fn the_child_list_fails_in_either_order_after_widening() {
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
            "m.hgl:6:70 type/type.mismatch EXPR-5",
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

/// GEN-2b.6–7, GEN-5, EXPR-9: a parent under a list widens T for
/// functions and operators alike. An open dictionary key still infers.
#[test]
fn nested_parents_and_open_dictionary_keys() {
    let checked = module(&format!(
        "{SHAPES}\
const fn keyed<T, K>(x: T, d: dict<K, T>) -> i64 => 1
const fn pair<T>(a: T, b: tuple<T, list<T>>) -> i64 => 1
operator tag<T>(a: T, b: list<T>) -> i64
impl const fn tag<T>(a: T, b: list<T>) -> i64 => 1
const fn key(x: Round) -> i64 => keyed(x, {{1: x}})
const fn wider_value(x: Round, y: Shape) -> i64 => keyed(x, {{1: y}})
const fn wider_pair(x: Round, y: Shape) -> i64 => keyed(x, [1: y])
const fn repeated(x: Round, xs: list<Shape>) -> i64 => pair(x, (x, xs))
const fn by_operator(x: Round, xs: list<Shape>) -> i64 => tag(x, xs)
"
    ));
    // EXPR-9 (#4062): keep the bracketed pair as well as the braced dictionary.
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:60 local:warning/sequence.braces_expected EXPR-9"],
        "{}",
        checked.report
    );
}

/// GEN-2b.7, GEN-5: operator input inference cannot widen a written
/// parameter or one decided by the expected result.
#[test]
fn nested_operator_parents_leave_fixed_bindings_alone() {
    for (call, result) in [("pick<Round>(x, xs)", "Shape"), ("pick(x, xs)", "Round")] {
        let checked = module(&format!(
            "{SHAPES}\
operator pick<T>(a: T, b: list<T>) -> T
impl const fn pick<T>(a: T, b: list<T>) -> T => a
const fn fixed(x: Round, xs: list<Shape>) -> {result} => {call}
"
        ));
        assert!(
            checked.report.contains("operator.no_candidate"),
            "{call}: {}",
            checked.report
        );
    }
}

/// EXPR-9, GEN-2b.7: inferring the dictionary key leaves the written
/// value parameter fixed.
#[test]
fn a_dictionary_value_cannot_widen_a_written_type() {
    let checked = module(&format!(
        "{SHAPES}\
const fn keyed<T, K>(x: T, d: dict<K, T>) -> i64 => 1
const fn fixed(x: Round, y: Shape) -> i64 => keyed<Round>(x, {{1: y}})
"
    ));
    assert!(
        checked.report.contains("type.mismatch"),
        "{}",
        checked.report
    );
}

/// GEN-2b.6–7, GEN-5, GEN-10: the third tuple fixes the split of
/// both earlier tuples. One decides T and the other supplies its parent.
#[test]
fn operator_tuples_can_decide_then_widen_a_type_after_splitting() {
    let signature = "tag<T, ...Us, ...Vs>(a: tuple<...Us, T, ...Vs>, b: tuple<...Us, list<T>, ...Vs>, c: tuple<...Us>) -> i64";
    let checked = module(&format!(
        "{SHAPES}\
operator {signature}
impl const fn {signature} => 1
const fn choose(x: Round, xs: list<Shape>) -> i64 => tag((1, x, true), (1, xs, true), (1,))
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
