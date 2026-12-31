//! The analyser against GEN-3e: `requires T is S` holds where T is the
//! struct S, or a struct that inherits from it. It is judged at a call, of a
//! candidate and of a struct's application, and in a body by what the
//! `requires` states of a T (GEN-7b, GEN-7c, GEN-7d; hgl-compiler#2773).

use crate::common;

use common::{as_annotated, check, marked};

/// GEN-3e: the example of the rule. Its test runs once the target reads a
/// field through a type parameter (#2777).
#[test]
fn the_example_of_the_rule_is_judged_as_it_says() {
    as_annotated(
        "examples.requires_parent.hgl",
        include_str!("fixtures/examples.requires_parent.hgl"),
    );
}

/// GEN-3e, conditions 1 to 4: a call, a candidate, an operator's own
/// `requires`, a struct's, a pack's and the fields of a struct.
#[test]
fn the_relation_is_judged_where_the_types_are_known() {
    as_annotated(
        "requires_is.calls.hgl",
        include_str!("fixtures/requires_is.calls.hgl"),
    );
}

/// GEN-3e, condition 5, GEN-7b, GEN-7c, GEN-7d: what a body states of a T.
#[test]
fn a_body_uses_what_it_states() {
    as_annotated(
        "requires_is.bodies.hgl",
        include_str!("fixtures/requires_is.bodies.hgl"),
    );
}

/// The structs and callees that the cases below share.
const SHAPES: &str = "\
module m
abstract struct Shape { name: str }
abstract struct Flat : Shape { sides: i64 }
abstract struct Tagged { tag: i64 }
struct Round : Shape { radius: f64 }
struct Square : Flat { side: f64 }
struct Other { size: i64 }
abstract struct Base<T> { v: T }
struct Whole : Base<i64> { n: i64 }
struct Gen<T> : Base<T> { n: i64 }
abstract struct Many<...Ts> { t: tuple<...Ts> }
struct Two<A, B> : Many<A, B> { n: i64 }
struct Fwd<...Ts> : Many<...Ts> { n: i64 }
const fn name_of(shape: Shape) -> str => shape.name
const fn kept<T>(x: T) -> T requires T is Shape => x
const fn not_round<T>(x: T) -> T requires T is Shape && T != Round => x
const fn no_flat<T>(x: T) -> T requires !(T is Flat) => x
const fn no_square<T>(x: T) -> T requires !(T is Square) => x
const fn no_tagged<T>(x: T) -> T requires !(T is Tagged) => x
const fn no_other<T>(x: T) -> T requires !(T is Other) => x
const fn based<T, A>(x: T, a: A) -> T requires T is Base<A> => x
const fn many<T>(x: T) -> T requires T is Many<i64, str> => x
const fn all_shapes<...Ts>(xs: ...Ts) -> i64 requires each T in types(Ts) { T is Shape } => 1
const fn listed<T>(x: T) -> T requires T in {Shape, Round, Square, Flat} => x
const fn bare<T>(x: T) -> T requires strip_null(T) is Shape => x
";

#[track_caller]
fn shapes(text: &str) {
    marked(&[("m.hgl", &format!("{SHAPES}{text}"))]);
}

/// GEN-3e, condition 1, TYPE-3: a parent has the arguments the struct below
/// gives it, those of a type pack among them.
#[test]
fn a_parents_arguments_count() {
    shapes(
        "const fn whole(w: Whole) -> Whole => based(w, 1)
const fn text(w: Whole) -> Whole => based(w, \"a\") #! constraint/requires.unmet GEN-3
const fn own<A>(x: Gen<A>, a: A) -> Gen<A> => based(x, a)
const fn fixed<A>(x: Gen<A>) -> Gen<A> => based(x, 1) #! constraint/requires.unmet GEN-7
const fn two(t: Two<i64, str>) -> i64 => many(t).n
const fn turned(t: Two<str, i64>) -> i64 => many(t).n #! constraint/requires.unmet GEN-3
const fn passed(t: Fwd<i64, str>) -> i64 => many(t).n
const fn short(t: Fwd<i64>) -> i64 => many(t).n #! constraint/requires.unmet GEN-3
",
    );
}

/// GEN-7c, condition 2: what a body states makes the callee's `requires`
/// known where it holds "for S and for every struct that may inherit from
/// it", which a module not read here may add to.
#[test]
fn a_callee_is_known_to_be_met_for_every_struct_that_may_inherit() {
    shapes(
        "const fn a<T>(x: T) -> T requires T is Flat => not_round(x)
const fn b<T>(x: T) -> T requires !(T is Flat) => no_square(x)
const fn c<T>(x: T) -> T requires !(T is Square) => no_flat(x) #! constraint/requires.unmet GEN-7
const fn d<T>(x: T) -> T requires T is Shape => no_other(x)
const fn e<T>(x: T) -> T requires T is Shape => no_tagged(x) #! constraint/requires.unmet GEN-7
const fn f<T>(x: T) -> T requires T is Shape => listed(x) #! constraint/requires.unmet GEN-7
const fn g<T, U>(x: T, y: U) -> T requires T == U && U is Shape => kept(x)
const fn h<T, U>(x: T, y: U) -> T requires U is Shape => kept(x) #! constraint/requires.unmet GEN-7
const fn i<T, A>(x: T, a: A) -> T requires T is Base<A> => based(x, a)
const fn j<T>(x: T) -> T requires T is Flat || T is Round => kept(x)
const fn k<T>(x: T) -> T requires T is Flat || T is Tagged => kept(x) #! constraint/requires.unmet GEN-7
const fn l<T>(x: T) -> T requires T is Shape => bare(x)
const fn m<...Ts>(xs: ...Ts) -> i64 requires each T in types(Ts) { T is Shape } => all_shapes(...xs)
",
    );
}

/// GEN-7d, conditions 1 and 3: a T is given where a parent of what the body
/// states is expected, under a membership too, where each listed type that
/// the rest of the `requires` does not rule out is one.
#[test]
fn a_stated_t_is_given_where_a_parent_is_expected() {
    shapes(
        "const fn a<T>(x: T) -> str requires T is Flat || T is Round => name_of(x)
const fn b<T>(x: T) -> str requires T is Flat || T is Tagged => name_of(x) #! type/type.mismatch EXPR-5
const fn c<T>(x: T) -> str requires T in {Round, Square} => name_of(x)
const fn d<T>(x: T) -> str requires T in {Round, Other} => name_of(x) #! type/type.mismatch EXPR-5
const fn e<T>(x: T) -> str requires T in {Round, Other} && T != Other => name_of(x)
const fn f<T>(x: T) -> Shape requires T == Round => x
const fn g<T>(x: T) -> Flat requires T is Shape => x #! type/type.mismatch EXPR-5
const fn h<T>(x: T) -> Shape? requires T is Shape => x
const fn i<T>(x: T?) -> Shape? requires T is Shape => x
const fn j<T>(x: T) -> T requires T is Shape => Round(name: \"a\", radius: 1.0) #! type/type.mismatch EXPR-5
fn k<T>(x: atomic<T>) -> atomic<Shape> requires T == Round => x
",
    );
}

/// GEN-3e, condition 5, GEN-10h: an `each` states as much of what it ranges
/// over in a loop over the same fields, and of nothing else.
#[test]
fn an_each_states_it_in_a_loop_over_the_same_fields() {
    shapes(
        "const fn fields<S>(x: S) -> i64 requires each U in field_types(S) { U is Shape } {
    for name, value in x { let s: Shape = value }
    return 1
}
const fn alternatives<S>(x: S) -> i64 requires each U in field_types(S) { U is Shape || U == i64 } {
    for name, value in x {
        let s: Shape = value #! type/type.mismatch EXPR-5
    }
    return 1
}
const fn another<S, R>(x: S, y: R) -> i64 requires S in struct && each U in field_types(R) { U is Shape } {
    for name, value in x {
        let s: Shape = value #! type/type.mismatch EXPR-5
    }
    return 1
}
const fn itself<S>(x: S) -> i64 requires S is Shape {
    for name, value in x {
        let s: Shape = value #! type/type.mismatch EXPR-5
    }
    return 1
}
",
    );
}

/// GEN-17: the member of a pack at a key is a type that a `requires` speaks of
/// too, by its key, or by an `each` where the pack is known to have that key.
#[test]
fn a_member_of_a_pack_is_what_is_stated_of_it() {
    let member = |name: &str, body: &str, condition: &str| {
        let result = if body == "kept(x)" { "Ps[k]" } else { "str" };
        format!(
            "const fn {name}<const k: str, ...Ps>(f: const fn(...{{Ps}}) -> i64, x: Ps[k]) \
             -> {result} requires {condition} => {body}"
        )
    };
    let has = "k in arg_keys(Ps)";
    let mut text = String::new();
    for (index, (condition, met)) in [
        (has.to_string(), false),
        (format!("{has} && Ps[k] is Shape"), true),
        (
            format!("{has} && each j in arg_keys(Ps) {{ Ps[j] is Flat }}"),
            true,
        ),
        (
            format!("{has} && each U in types(Ps) {{ U is Shape }}"),
            true,
        ),
        (
            format!("{has} && any j in arg_keys(Ps) {{ Ps[j] is Shape }}"),
            false,
        ),
        // The pack may have no such key.
        (
            "each j in arg_keys(Ps) { Ps[j] is Shape }".to_string(),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for (kind, body, refused) in [
            ("given", "name_of(x)", "type/type.mismatch EXPR-5"),
            ("called", "kept(x)", "constraint/requires.unmet GEN-7"),
        ] {
            text += &member(&format!("{kind}_{index}"), body, &condition);
            if !met {
                text += &format!(" #! {refused}");
            }
            text += "\n";
        }
    }
    shapes(&text);
}

/// GEN-3d, GEN-7c, GEN-17: what an instance still gives, a `strip_null(U)`
/// or the member of a pack, tells no two types apart, at any depth.
#[test]
fn what_an_instance_gives_is_not_told_where_it_is_declared() {
    shapes(
        "const fn need<U>(x: U) -> U requires strip_null(U) is i64? => x
const fn bad<T>(x: T) -> T requires T is i64? => need(x) #! constraint/requires.unmet GEN-7
const fn plain<U>(x: U) -> U requires strip_null(U) is i64 => x
const fn kept_plain<T>(x: T) -> T requires T is i64 => plain(x)
const fn of_u<T, U>(x: T, y: U) -> i64 requires strip_null(T) is U => 1
const fn bad_u<T, U>(x: T, y: U) -> i64 requires T is U => of_u(x, y) #! constraint/requires.unmet GEN-7
const fn other<U>(x: U) -> U requires !(U is list<i64>) => x
const fn in_list<const k: str, ...Ps>(f: const fn(...{Ps}) -> i64, x: list<Ps[k]>) -> list<Ps[k]> requires k in arg_keys(Ps) => other(x) #! constraint/requires.unmet GEN-7
const fn keyed<const k: str, ...Ps>(f: const fn(...{Ps}) -> i64, x: dict<str, Ps[k]>) -> dict<str, Ps[k]> requires k in arg_keys(Ps) => other(x)
const fn nonint<V>(x: V) -> V requires V != i64 => x
const fn bad_bound<T, U>(x: T, y: U) -> T requires T is strip_null(U) => nonint(x) #! constraint/requires.unmet GEN-7
const fn bad_name<T, U>(x: T, y: U) -> T requires T is U => nonint(x) #! constraint/requires.unmet GEN-7
const fn through<T, U>(x: T, y: U) -> str requires T is U && U is Shape => name_of(x)
",
    );
}

/// GEN-3e, GEN-7c: equalities are followed as far as the condition states
/// them, and a ring of them says nothing by itself.
#[test]
fn equalities_are_followed_to_their_end() {
    let chain = |length: usize, last: &str| {
        let names: Vec<_> = (0..length).map(|index| format!("T{index}")).collect();
        let equal: Vec<_> = (names.windows(2))
            .map(|pair| format!("{} == {}", pair[0], pair[1]))
            .collect();
        let given: Vec<_> = (names.iter())
            .map(|name| format!("{}: {name}", name.to_lowercase()))
            .collect();
        format!(
            "<{}>({}) -> T0 requires {} && {last} => kept(t0)",
            names.join(", "),
            given.join(", "),
            equal.join(" && ")
        )
    };
    shapes(&format!(
        "const fn six{}\nconst fn long{}\n\
         const fn ring{} #! constraint/requires.unmet GEN-7\n",
        chain(6, "T5 is Shape"),
        chain(60, "T59 is Shape"),
        chain(6, "T5 == T0"),
    ));
}

/// GEN-3e, TYPE-6: a struct has any number of parents above it, each looked
/// at once; and structs that inherit from one another, each turn with larger
/// arguments, are reported and end the walk.
#[test]
fn the_walk_of_the_parents_ends() {
    let mut text = String::from("abstract struct Top0 {}\nabstract struct Side0 {}\n");
    for level in 1..60 {
        let below = level - 1;
        text += &format!(
            "abstract struct Top{level} : Top{below}, Side{below} {{}}\n\
             abstract struct Side{level} : Top{below}, Side{below} {{}}\n"
        );
    }
    text += "struct Leaf : Top59 { n: i64 }\n\
             const fn top<T>(x: T) -> T requires T is Top0 => x\n\
             const fn leaf(x: Leaf) -> Leaf => top(x)\n\
             const fn none<T>(x: T) -> T requires T is Other => x\n\
             const fn not(x: Leaf) -> Leaf => none(x) #! constraint/requires.unmet GEN-3\n";
    shapes(&text);

    let checked = check(&[(
        "m.hgl",
        "module m\n\
         abstract struct A<T> : B<list<T>> {}\n\
         abstract struct B<T> : A<set<T>> {}\n\
         struct Leaf : A<i64> { n: i64 }\n\
         abstract struct Shape {}\n\
         const fn kept<T>(x: T) -> T requires T is Shape => x\n\
         const fn leaf(x: Leaf) -> Leaf => kept(x)\n",
    )]);
    let cycle = checked.findings.iter();
    let cycle = cycle.filter(|finding| finding.code.ends_with("struct.inheritance_cycle"));
    assert_eq!(cycle.count(), 1, "{}", checked.report);
}

/// GEN-3e, GEN-7b, GEN-7c: a recursive generic candidate keeps substituted
/// compound types when judging `requires ... is S`, accepting inherited
/// compound types while rejecting unrelated ones (#3063).
#[test]
fn a_recursive_candidate_is_requires_keeps_substituted_compound_types() {
    shapes(
        "struct Wrap<X> : Shape { value: X }\n\
         struct Plain<X> { value: X }\n\
         operator inspect<V>(value: V, n: i64) -> i64\n\
         impl const fn inspect<V>(value: V, n: i64) -> i64 requires V is Shape {\n\
             if n <= 0 { return 1 }\n\
             return inspect(Wrap(name: \"w\", value: value), n - 1)\n\
         }\n\
         operator wrapped<V>(value: V, n: i64) -> i64\n\
         impl const fn wrapped<V>(value: V, n: i64) -> i64 requires Wrap<V> is Shape {\n\
             if n <= 0 { return 1 }\n\
             return wrapped(Wrap(name: \"w\", value: value), n - 1)\n\
         }\n\
         operator bad_inspect<V>(value: V, n: i64) -> i64\n\
         impl const fn bad_inspect<V>(value: V, n: i64) -> i64 requires V is Shape {\n\
             if n <= 0 { return 1 }\n\
             return bad_inspect(Plain(value: value), n - 1) #! operator/operator.no_candidate GEN-5\n\
         }\n\
         operator unsupplied_shape<T, U>(x: T, n: i64) -> U?\n\
         impl const fn unsupplied_shape<T, U>(x: T, n: i64) -> U? requires U is Shape {\n\
             if n <= 0 { return null }\n\
             let ignored = unsupplied_shape(x, n - 1) #! operator/operator.no_candidate GEN-5\n\
             return null\n\
         }\n",
    );
}

/// GEN-2b, GEN-2e, GEN-7b, GEN-7d: a stated parent widens an earlier
/// argument, but taking T itself is exact at R5.
/// GEN-5e, GEN-5l, GEN-5n, GEN-6h: (Shape, i64) ties at R6 because
/// each candidate has one concrete parameter. In ranked, T is a
/// concrete child, so the exact match wins at R5.
/// LEX-5: separate the two fields with a line break.
#[test]
fn a_stated_parent_widens_in_either_order() {
    shapes(
        "const fn same<U>(a: U, b: U) -> U => a
struct Pair<U> { first: U
    second: U }
const fn child<T>(x: T, s: Shape) -> Shape requires T is Shape => same(x, s)
const fn parent<T>(x: T, s: Shape) -> Shape requires T is Shape => same(s, x)
const fn pair<T>(x: T, s: Shape) -> Pair<Shape> requires T is Shape {
    let p = Pair(first: x, second: s)
    return p
}
fn both_atomic<U>(a: atomic<U>, b: atomic<U>) -> i64 => 1
fn wired<T>(x: atomic<T>, s: atomic<Shape>) -> i64 requires T is Shape => both_atomic(x, s)
operator both<A, B>(a: A, b: B) -> str
impl const fn both<U>(a: U, b: i64) -> str => \"exact\" #! warning/operator.candidates_tie GEN-6
impl const fn both<V>(a: Shape, b: V) -> str => \"parent\" #! warning/operator.candidates_tie GEN-6
const fn ranked<T>(x: T) -> str requires T is Shape && T in struct => both(x, 1)
",
    );
}

/// GEN-3e, GEN-7c, GEN-7d, GEN-5j: follow equalities through a parent
/// and distinguish a type test from an option guard.
#[test]
fn stated_parents_use_equated_types_and_constants() {
    shapes(
        "const fn via_is<T, U>(x: T, y: U) -> T requires T is U && U is Shape => kept(x)
const fn disjoint<T, U>(x: T, y: U) -> T requires T is U && U is Flat => not_round(x)
const fn possible<T, U>(x: T, y: U) -> T requires T is U && U is Shape && U != Round => not_round(x) #! constraint/requires.unmet GEN-7
const fn via_equal<T, U>(x: T, y: U) -> T requires T == U && U is Flat => not_round(x)
abstract struct Sized<const K: i64> { v: i64 }
const fn read_three(s: Sized<3>) -> i64 => s.v
const fn equated<T, const N: i64>(x: T) -> i64 requires N == 3 && T is Sized<N> => read_three(x)
operator dbl<T>(v: T) -> str
impl const fn dbl<T, const K: i64 = 3>(v: T) -> str requires T is Sized<K> => \"sized\"
impl const fn dbl(v: f64) -> str => \"float\"
const fn retry() -> str => dbl(1)
operator guarded<T>(v: T) -> str
impl const fn guarded<T, const K: i64 = 3>(v: T) -> str requires T is Sized<K> && K == 3 => \"sized\"
impl const fn guarded(v: f64) -> str => \"float\"
const fn retry_guarded() -> str => guarded(1)
operator negated<T>(v: T) -> str
impl const fn negated<T, const K: i64 = 3>(v: T) -> str requires !(!(T is Sized<K>)) && K == 3 => \"sized\"
impl const fn negated(v: f64) -> str => \"float\"
const fn retry_negated() -> str => negated(1)
",
    );
}

/// GEN-3e, GEN-7d, TYPE-14: a concrete bound is exact in both
/// directions and its graph value needs a nullable view.
#[test]
fn a_concrete_bound_retains_the_nullable_widening() {
    use hgl_analyser::hir::walk_statements;
    for bound in ["T is Round", "T == Round", "T in {Round}"] {
        let checked = check(&[(
            "m.hgl",
            &format!(
                "{SHAPES}\
const fn back<T>(x: T) -> T requires {bound} => Round(name: \"r\", radius: 1.0)
fn widen<T>(x: T) -> Round? requires {bound} => x
fn graph(r: Round) -> Round? => widen(r)
"
            ),
        )]);
        assert!(!checked.rejected, "{bound}: {}", checked.report);
        let mut widened = false;
        walk_statements(&common::body(&checked, "widen").statements, &mut |value| {
            widened |= value.widened;
        });
        assert!(widened, "{bound}");
    }
}

/// GEN-3e.3, GEN-7d, TYPE-14: a concrete parent can name an open
/// type or a constant fixed by the same requirement.
#[test]
fn a_dependent_concrete_bound_retains_the_nullable_widening() {
    for source in [
        "struct Box<U> { item: U }
fn widen<T, U>(x: T, y: U) -> Box<U>? requires T is Box<U> => x
fn graph(x: Box<i64>) -> Box<i64>? => widen(x, 1)
",
        "struct Box<const N: i64> { item: i64 }
fn widen<T, const N: i64>(x: T) -> Box<N>? requires N == 3 && T is Box<N> => x
fn graph(x: Box<3>) -> Box<3>? => widen<Box<3>, 3>(x)
",
    ] {
        let checked = common::module(source);
        assert!(!checked.rejected, "{}", checked.report);
        let mut widened = false;
        hgl_analyser::hir::walk_statements(
            &common::body(&checked, "widen").statements,
            &mut |value| {
                widened |= value.widened;
            },
        );
        assert!(widened, "{source}");
    }
}
