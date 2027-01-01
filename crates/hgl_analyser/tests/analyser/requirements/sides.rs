//! An `||` in a `requires`: each of its sides makes known what it states, and
//! a use in the body has to be known on each (GEN-7b and GEN-7c, condition 2).
//! Also what a requirement on each entry of a pack makes known of a second
//! operator's, and the type of a value linked to another. Part of [`super`].

use super::*;

const UNMET: &str = "constraint/requires.unmet";
const NO_CANDIDATE: &str = "operator/operator.no_candidate";

/// Checks each declaration beside `shared`: accepted, or rejected with the code.
fn judge(shared: &str, cases: &[(&str, Option<&str>)]) {
    let mut wrong = Vec::new();
    for (declaration, expected) in cases {
        let checked = module(&format!("{shared}{declaration}\n"));
        let found: Vec<_> = (checked.judging())
            .map(|finding| finding.code.as_str())
            .collect();
        let wanted: Vec<_> = expected.iter().copied().collect();
        if found != wanted {
            wrong.push(format!("{declaration}\n{}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// GEN-7c, condition 2: a call is proved once for each side, with what the rest
/// of the `requires` states beside it (#2985). Evidence on one side alone, or a
/// side that admits more than the callee does, proves nothing.
#[test]
fn a_call_is_proved_on_each_side_of_a_disjunction() {
    judge(
        "struct Flat { x: i64 }\n\
         const fn need<T>(v: T) -> i64 requires T in {str, f64} => 1\n\
         const fn shape<T>(v: T) -> i64 requires T in struct || T == i64 => 1\n\
         const fn same<A, B>(a: A, b: B) -> i64 requires A == B => 1\n",
        &[
            (
                "const fn direct<T>(v: T) -> i64 requires T in {str} || T == f64 => need(v)\n\
                 test t { assert direct(\"a\") == 1 && direct(1.5) == 1 }",
                None,
            ),
            (
                "const fn three<T>(v: T) -> i64 requires T == str || T == f64 || T in {f64, str} => need(v)",
                None,
            ),
            (
                "const fn beside<T, U>(v: T, u: U) -> i64 requires (T == U || T == f64) && U == str => need(v)",
                None,
            ),
            (
                "const fn denied<T>(v: T) -> i64 requires !(T != str && T != f64) => need(v)",
                None,
            ),
            (
                "const fn turned<T>(v: T) -> i64 requires T == i64 || T in struct => shape(v)",
                None,
            ),
            (
                "const fn linked<A, B>(a: A, b: B) -> i64 requires A == B || A == i64 && B == i64 => same(a, b)",
                None,
            ),
            // A side that no type meets is no way in which the whole holds.
            (
                "const fn empty<T>(v: T) -> i64 requires T in {str} || T == i64 && T == bool => need(v)",
                None,
            ),
            (
                "const fn wider<T>(v: T) -> i64 requires T in {str} || T in {f64, i64} => need(v)",
                Some(UNMET),
            ),
            (
                "const fn one<T, U>(v: T, u: U) -> i64 requires T in {str} || U == f64 => need(v)",
                Some(UNMET),
            ),
            (
                "const fn apart<T>(v: T) -> i64 requires !(T == str || T == f64) => need(v)",
                Some(UNMET),
            ),
            (
                "const fn unlinked<A, B>(a: A, b: B) -> i64 requires A == B || A == i64 => same(a, b)",
                Some(UNMET),
            ),
        ],
    );
    let refused = module(
        "const fn need<T>(v: T) -> i64 requires T in {str, f64} => 1\n\
         const fn direct<T>(v: T) -> i64 requires T in {str} || T == f64 => need(v)\n\
         const fn wrong() -> i64 => direct(true)\n",
    );
    assert_eq!(
        refused.summary(),
        ["m.hgl:4:28 constraint/requires.unmet GEN-3"],
        "{}",
        refused.report
    );
}

/// GEN-7c, GEN-10, GEN-17: each side has its own bounds of a pack member, of
/// the parameter they name and of a value's type (#1698).
#[test]
fn each_side_bounds_a_pack_member_and_a_value_together() {
    let shared = "const key: str = \"item\"\n\
         const fn same_pair<T, M>(x: T) -> bool requires type(M) == T => true\n\
         const fn configuration<N>() -> bool requires type(N) in {i64, str} => true\n";
    let branches = |types: &str| {
        format!(
            "const fn branches<U, N, ...Ps>(u: U, f: const fn(...{{Ps}}) -> i64, x: Ps[key]) -> bool\n    \
             requires (U in {types} && key in arg_keys(Ps) && each k in arg_keys(Ps) {{ Ps[k] in {{U}} }} && type(N) == i64)\n        \
             || (key in arg_keys(Ps) && each k in arg_keys(Ps) {{ Ps[k] == str }} && type(N) == str)\n    \
             => same_pair<Ps[key], N>(x)"
        )
    };
    let through = |ty: &str| {
        format!(
            "const fn through<N, ...Ps>(f: const fn(...{{Ps}}) -> i64) -> bool\n    \
             requires (type(N) == Ps[key] && each k in arg_keys(Ps) {{ Ps[k] == {ty} }}) || type(N) == str\n    \
             => configuration<N>()"
        )
    };
    judge(
        shared,
        &[
            (&branches("{i64}"), None),
            (&branches("{i64, f64}"), Some(UNMET)),
            (&through("i64"), None),
            (&through("f64"), Some(UNMET)),
        ],
    );
}

/// GEN-7b, condition 2: a use of an operator is known where each side makes a
/// candidate known to take it, each in its own way (#2988).
#[test]
fn an_operator_is_known_on_each_side_of_a_disjunction() {
    judge(
        "struct Tag { text: str }\n\
         operator show<T>(x: T) -> str\n\
         impl const fn show(x: i64) -> str => \"i64\"\n\
         impl const fn show(x: str) -> str => \"str\"\n\
         operator wrap<T>(x: T) -> str\n\
         impl const fn wrap<T>(x: T) -> str requires show(T) -> str => show(x)\n",
        &[
            (
                "const fn less<T>(a: T, b: T) -> bool requires T in {i64} || lt_(T, T) -> bool => a < b\n\
                 test t { assert less(1, 2) && less(1.5, 2.5) }",
                None,
            ),
            (
                "const fn named<T>(x: T) -> str requires show(T) -> str || T == i64 => show(x)",
                None,
            ),
            (
                "const fn within<T>(x: list<T>) -> str requires T in {str} || show(T) -> str => show(x[0])",
                None,
            ),
            // The candidate's own requirement is known on each side.
            (
                "const fn second<T>(x: T) -> str requires T in {str} || show(T) -> str => wrap(x)\n\
                 test t { assert second(1) == \"i64\" }",
                None,
            ),
            (
                "const fn half_less<T>(a: T, b: T) -> bool requires T in {i64} || T in {Tag} => a < b",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn other<T>(a: T, b: T) -> bool requires T in {i64} || add_(T, T) -> T => a < b",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn refused<T>(x: T) -> str requires T in {i64} || !(show(T) -> str) => show(x)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn some<T>(x: T) -> str requires T in {i64} || T in {str, bool} => show(x)",
                Some(NO_CANDIDATE),
            ),
        ],
    );
}

/// GEN-7b, condition 2: within an `each` the sides are asked of each entry. The
/// next entry may meet the other side, so what both or all entries meet alike
/// is not known.
#[test]
fn the_sides_within_an_each_are_those_of_one_entry() {
    judge(
        "operator show<T>(x: T) -> str\n\
         impl const fn show(x: i64) -> str => \"i64\"\n\
         impl const fn show(x: bool) -> str => \"bool\"\n\
         operator pair<A, B>(a: A, b: B) -> i64\n\
         impl const fn pair(a: i64, b: i64) -> i64 => 1\n\
         impl const fn pair(a: str, b: str) -> i64 => 2\n\
         const fn alike<...Ts>(x: tuple<...Ts>) -> i64\n    \
         requires each T in types(Ts) { T == i64 } || each T in types(Ts) { T == str } => 1\n",
        &[
            (
                "const fn first<...Us{1:*}>(x: tuple<...Us>) -> str\n    \
                 requires each U in types(Us) { U in {i64} || show(U) -> str } => show(x[0])\n\
                 test t { assert first((true, 1)) == \"bool\" }",
                None,
            ),
            (
                "const fn by_key<...Us{1:*}>(x: tuple<...Us>) -> str\n    \
                 requires each k in arg_keys(Us) { Us[k] == i64 || show(Us[k]) -> str } => show(x[0])",
                None,
            ),
            (
                "const fn lacking<...Us{1:*}>(x: tuple<...Us>) -> str\n    \
                 requires each U in types(Us) { U in {str} || show(U) -> str } => show(x[0])",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn two<...Us{2:*}>(x: tuple<...Us>) -> i64\n    \
                 requires each U in types(Us) { U == i64 || U == str } => pair(x[0], x[1])",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn whole<...Us>(x: tuple<...Us>) -> i64\n    \
                 requires each U in types(Us) { U == i64 || U == str } => alike(x)",
                Some(UNMET),
            ),
        ],
    );
}

/// GEN-5, GEN-10, GEN-16: what the body states of each entry is followed through
/// the requirement of a second operator's candidate (#2980). What is stated of
/// one entry, or of none, proves nothing of the others.
#[test]
fn a_requirement_on_each_entry_is_followed_through_a_second_operator() {
    let listed = "const fn pick<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
         requires each T in types(Ts) {\n        \
         T in {str, str?, date, date?, time, time?, datetime, datetime?, duration, duration?}\n            \
         || convert(T) -> str\n    \
         } => convert<str>(v)\n\
         test t { assert pick((4, true)) == \"(4, true)\" && pick((\"a\", 1)) == \"(\\\"a\\\", 1)\" }";
    judge(
        "struct Plain { x: i64 }\n",
        &[
            (
                "const fn pick<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each T in types(Ts) { convert(T) -> str } => convert<str>(v)\n\
                 test t { assert pick((4, true)) == \"(4, true)\" }",
                None,
            ),
            (listed, None),
            (
                "const fn two<A, B>(v: tuple<A, B>) -> str\n    \
                 requires convert(A) -> str && convert(B) -> str => convert<str>(v)",
                None,
            ),
            (
                "const fn beside<T>(v: tuple<T, i64>) -> str requires convert(T) -> str => convert<str>(v)",
                None,
            ),
            (
                "const fn finite<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each T in types(Ts) { T in {i64, str} } => convert<str>(v)",
                None,
            ),
            (
                "const fn nothing<...Ts{2:*}>(v: tuple<...Ts>) -> str => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn one<A, B>(v: tuple<A, B>) -> str requires convert(A) -> str => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn first<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each k in arg_keys(Ts) { k != 0 || convert(Ts[k]) -> str } => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn any_one<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires any T in types(Ts) { convert(T) -> str } => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn lacking<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each T in types(Ts) { T in {i64, Plain} } => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn half<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each T in types(Ts) { T in {Plain} || convert(T) -> str } => convert<str>(v)",
                Some(NO_CANDIDATE),
            ),
        ],
    );
}

/// GEN-10: a tuple of one entry is written as the tuple of them all is. What is
/// stated of the whole pack says nothing of a tuple of each.
#[test]
fn a_tuple_of_one_entry_is_not_the_tuple_of_the_pack() {
    judge(
        "operator held<T>(x: T) -> i64\n\
         operator inner<T>(x: T) -> i64\n\
         impl const fn inner<...Ts{2:*}>(x: tuple<...Ts>) -> i64\n    \
         requires each T in types(Ts) { held(tuple<T>) -> i64 } => 1\n",
        &[(
            "const fn outer<...Us{2:*}>(x: tuple<...Us>) -> i64\n    \
             requires held(tuple<...Us>) -> i64 => inner(x)",
            Some(NO_CANDIDATE),
        )],
    );
}

/// GEN-7c, GEN-13b: the type of a value can be known as another type: a type
/// parameter, the type of another value, or the one its `const` writes (#2986).
#[test]
fn a_linked_type_of_a_value_proves_a_callee() {
    judge(
        "const fn only_str<M>() -> bool requires type(M) == str => true\n\
         const fn of<T, M>(x: T) -> bool requires type(M) == T => true\n\
         const fn listed<T, M>(x: T) -> bool requires type(M) in {T, f64} => true\n\
         const fn same<A, B>() -> bool requires type(A) == type(B) => true\n\
         const fn marked<T, const M: T>(x: T) -> bool requires type(M) == T => true\n",
        &[
            (
                "const fn open<T, N>(x: T) -> bool requires type(N) == T => of<T, N>(x)\n\
                 test t { assert open<i64, 1>(2) }",
                None,
            ),
            (
                "const fn turned<T, N>(x: T) -> bool requires T == type(N) => listed<T, N>(x)\n\
                 test t { assert turned<i64, 1>(2) }",
                None,
            ),
            (
                "const fn within<T, N>(x: T) -> bool requires type(N) in {T} => of<T, N>(x)",
                None,
            ),
            (
                "const fn declared<T, const N: T>(x: T) -> bool => of<T, N>(x)\n\
                 test t { assert declared<i64, 1>(2) }",
                None,
            ),
            (
                "const fn forwarded<T, const N: T>(x: T) -> bool => marked<T, N>(x)",
                None,
            ),
            (
                "const fn listed_type<T, N>(x: T) -> bool requires T in {str} && type(N) == T => only_str<N>()",
                None,
            ),
            (
                "const fn by_value<M, N>() -> bool requires type(M) == type(N) && type(N) == str => only_str<M>()",
                None,
            ),
            (
                "const fn chain<A, B, C>() -> bool requires type(A) == type(B) && type(B) == type(C) => same<A, C>()",
                None,
            ),
            (
                "const fn unlinked<T, N>(x: T) -> bool requires type(N) in {i64, str} => of<T, N>(x)",
                Some(UNMET),
            ),
            (
                "const fn another<T, U, N>(x: T, y: U) -> bool requires type(N) == U => of<T, N>(x)",
                Some(UNMET),
            ),
            (
                "const fn other_mark<T, U, const N: U>(x: T, y: U) -> bool => of<T, N>(x)",
                Some(UNMET),
            ),
            (
                "const fn wider<T, N>(x: T) -> bool requires T in {str, i64} && type(N) == T => only_str<N>()",
                Some(UNMET),
            ),
            (
                "const fn wider_value<M, N>() -> bool requires type(M) == type(N) && type(N) in {i64, str} => only_str<M>()",
                Some(UNMET),
            ),
            (
                "const fn unlike<T, N>(x: T) -> bool requires type(N) != T => of<T, N>(x)",
                Some(UNMET),
            ),
            (
                "const fn apart<A, B, C>() -> bool requires type(A) == type(B) && type(C) == i64 => same<A, C>()",
                Some(UNMET),
            ),
        ],
    );
}
