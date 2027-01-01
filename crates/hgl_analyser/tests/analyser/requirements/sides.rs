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

/// GEN-7c, condition 2, GEN-13b: a plain value beside a linked one has the type
/// that its `const` writes.
#[test]
fn a_plain_value_is_passed_on_beside_a_linked_one() {
    judge(
        "const fn both<T, N, K>(x: T) -> bool requires type(N) == T && type(K) == i64 => true\n",
        &[
            (
                "const fn marked<T, const N: T, const K: i64>(x: T) -> bool => both<T, N, K>(x)\n\
                 test t { assert marked<str, \"a\", 1>(\"b\") }",
                None,
            ),
            (
                "const fn stated<T, N, const K: i64>(x: T) -> bool requires type(N) == T => both<T, N, K>(x)",
                None,
            ),
            (
                "const fn other<T, const N: T, const K: str>(x: T) -> bool => both<T, N, K>(x)",
                Some(UNMET),
            ),
            (
                "const fn wider<T, const N: T, K>(x: T) -> bool requires type(K) in {i64, str} => both<T, N, K>(x)",
                Some(UNMET),
            ),
        ],
    );
}

/// GEN-7c, GEN-13b: values of one type are tried with one choice between them,
/// so five of seven types are seven trials, and not `7^5`.
#[test]
fn linked_values_share_each_trial() {
    judge(
        "const fn ends<A, B, C, D, E>() -> bool\n    \
         requires type(A) == type(E) && type(B) == type(D) && type(C) == type(E) => true\n",
        &[
            (
                "const fn chain<A, B, C, D, E>() -> bool\n    \
             requires type(A) == type(B) && type(B) == type(C) && type(C) == type(D) && type(D) == type(E)\n        \
             && type(E) in {i64, f64, str, bool, date, time, datetime}\n    \
             => ends<A, B, C, D, E>()",
                None,
            ),
            (
                "const fn listed<A, B, C, D, E>() -> bool\n    \
                 requires type(A) == type(B) && type(B) == type(C) && type(C) == type(D) && type(D) == type(E)\n        \
                 && type(A) in {i64, f64, str, bool, date, time, datetime}\n        \
                 && type(B) in {i64, f64, str, bool, date, time, datetime}\n        \
                 && type(C) in {i64, f64, str, bool, date, time, datetime}\n        \
                 && type(D) in {i64, f64, str, bool, date, time, datetime}\n        \
                 && type(E) in {i64, f64, str, bool, date, time, datetime}\n    \
                 => ends<A, B, C, D, E>()",
                None,
            ),
        ],
    );
}

/// GEN-7b and GEN-7c, condition 2: alternatives that say nothing of the use come
/// before the one that proves it, in a call, a use and an entry of a pack.
#[test]
fn alternatives_that_say_nothing_of_a_use_do_not_hide_it() {
    judge(
        "const fn need<T>(v: T) -> i64 requires T in {str, f64} => 1\n\
         operator show<T>(x: T) -> str\n\
         impl const fn show(x: i64) -> str => \"i64\"\n\
         operator left<T>(x: T) -> i64\n\
         operator right<T>(x: T) -> i64\n",
        &[
            (
                "const fn call<A, B, C, D, E, T>(a: A, b: B, c: C, d: D, e: E, v: T) -> i64\n    \
                 requires (A in {i64} || A == str) && (B in {i64} || B == str) && (C in {i64} || C == str)\n        \
                 && (D in {i64} || D == str) && (E in {i64} || E == str) && (T in {str} || T == f64)\n    \
                 => need(v)",
                None,
            ),
            (
                "const fn used<A, B, C, D, E, T>(a: A, b: B, c: C, d: D, e: E, v: T) -> str\n    \
                 requires (A in {i64} || A == str) && (B in {i64} || B == str) && (C in {i64} || C == str)\n        \
                 && (D in {i64} || D == str) && (E in {i64} || E == str) && (T in {i64} || show(T) -> str)\n    \
                 => show(v)",
                None,
            ),
            (
                "const fn entry<...Ts{2:*}>(v: tuple<...Ts>) -> str\n    \
                 requires each T in types(Ts) {\n        \
                 (left(T) -> i64 || right(T) -> i64) && (left(T) -> i64 || right(T) -> i64)\n            \
                 && (left(T) -> i64 || right(T) -> i64) && (left(T) -> i64 || right(T) -> i64)\n            \
                 && (left(T) -> i64 || right(T) -> i64) && (T in {str} || convert(T) -> str)\n    \
                 } => convert<str>(v)",
                None,
            ),
        ],
    );
}

/// Judges `declaration`: accepted, or refused with `code` for the limit and not
/// for what its `requires` leaves out.
fn judge_at_the_limit(declaration: &str, code: Option<&str>) {
    let checked = module(declaration);
    let found: Vec<_> = (checked.judging())
        .map(|finding| finding.code.as_str())
        .collect();
    let wanted: Vec<_> = code.into_iter().collect();
    assert_eq!(found, wanted, "{}", checked.report);
    assert_eq!(
        checked.report.contains("combinations of stated"),
        code.is_some(),
        "{}",
        checked.report
    );
}

/// A use of `used` after `count` alternatives that say nothing of it: with the
/// one that proves it there are `2^(count + 1)` combinations.
fn after_alternatives(used: &str, count: usize) -> String {
    let names: Vec<_> = (0..count).map(|index| format!("A{index}")).collect();
    let apart: Vec<_> = (names.iter())
        .map(|name| format!("({name} in {{i64}} || {name} == str)"))
        .collect();
    let (names, apart) = (names.join(", "), apart.join(" && "));
    format!(
        "{used}\nconst fn many<{names}, T>(v: T) -> i64\n    \
         requires {apart} && (T in {{str}} || T == f64) => used(v)\n"
    )
}

/// GEN-7c: a call whose proof takes as many combinations as are tried, 4096, and
/// one that takes more.
#[test]
fn a_call_past_the_limit_of_sides_names_it() {
    let used = "const fn used<T>(v: T) -> i64 requires T in {str, f64} => 1";
    judge_at_the_limit(&after_alternatives(used, 11), None);
    judge_at_the_limit(&after_alternatives(used, 12), Some(UNMET));
}

/// GEN-7b: the same of a use of an operator.
#[test]
fn an_operator_past_the_limit_of_sides_names_it() {
    let used = "operator used<T>(v: T) -> i64\nimpl const fn used(v: str) -> i64 => 1\n\
         impl const fn used(v: f64) -> i64 => 2";
    judge_at_the_limit(&after_alternatives(used, 11), None);
    judge_at_the_limit(&after_alternatives(used, 12), Some(NO_CANDIDATE));
}

/// GEN-7b, GEN-10: the same of an entry of a pack, which a second operator's
/// candidate asks for.
#[test]
fn an_entry_past_the_limit_of_sides_names_it() {
    let entry = |count: usize| {
        let apart = "(left(T) -> i64 || right(T) -> i64) && ".repeat(count);
        format!(
            "operator left<T>(x: T) -> i64\n\
             operator right<T>(x: T) -> i64\n\
             operator shown<T>(x: T) -> i64\n\
             impl const fn shown(x: str) -> i64 => 1\n\
             operator all_shown<T>(x: T) -> i64\n\
             impl const fn all_shown<...Ts{{2:*}}>(x: tuple<...Ts>) -> i64\n    \
             requires each T in types(Ts) {{ shown(T) -> i64 }} => 1\n\
             const fn many<...Ts{{2:*}}>(x: tuple<...Ts>) -> i64\n    \
             requires each T in types(Ts) {{ {apart}(T in {{str}} || shown(T) -> i64) }} => all_shown(x)\n"
        )
    };
    judge_at_the_limit(&entry(11), None);
    judge_at_the_limit(&entry(12), Some(NO_CANDIDATE));
}

/// GEN-10a, GEN-17: two passes over a pack that is passed on each meet every
/// entry of it. What the body states of one entry with itself says nothing of
/// two of them.
#[test]
fn two_passes_over_a_pack_do_not_take_the_same_entry() {
    let candidate = |name: &str, requires: &str| {
        format!(
            "operator {name}<T>(x: T) -> i64\n\
             impl const fn {name}<...Ts{{2:*}}>(x: tuple<...Ts>) -> i64 requires {requires} => 1\n"
        )
    };
    let shared = [
        "const FIRST: i64 = 0\n\
         operator pair<A, B>(a: A, b: B) -> i64\n\
         impl const fn pair(a: i64, b: i64) -> i64 => 1\n\
         impl const fn pair(a: str, b: str) -> i64 => 2\n"
            .to_string(),
        candidate("alone", "each A in types(Ts) { pair(A, A) -> i64 }"),
        candidate(
            "unused",
            "each A in types(Ts) { each B in types(Ts) { pair(A, A) -> i64 } }",
        ),
        candidate(
            "crossed",
            "each A in types(Ts) { each B in types(Ts) { pair(A, B) -> i64 } }",
        ),
        candidate(
            "by_key",
            "each k in arg_keys(Ts) { each m in arg_keys(Ts) { pair(Ts[k], Ts[m]) -> i64 } }",
        ),
        candidate("with_first", "each A in types(Ts) { pair(A, Ts[FIRST]) -> i64 }"),
        "operator zipped<T, U>(x: T, y: U) -> i64\n\
         impl const fn zipped<...Ts{2:*}, ...Vs{2:*}>(x: tuple<...Ts>, y: tuple<...Vs>) -> i64\n    \
         requires each A in types(Ts) { each B in types(Vs) { pair(A, B) -> i64 } } => 1\n"
            .to_string(),
    ]
    .concat();
    let outer = |call: &str| {
        format!(
            "const fn outer<...Us{{2:*}}>(x: tuple<...Us>) -> i64\n    \
             requires each U in types(Us) {{ pair(U, U) -> i64 }} => {call}"
        )
    };
    judge(
        &shared,
        &[
            (&outer("alone(x)"), None),
            (&outer("unused(x)"), None),
            (&outer("crossed(x)"), Some(NO_CANDIDATE)),
            (&outer("by_key(x)"), Some(NO_CANDIDATE)),
            (&outer("with_first(x)"), Some(NO_CANDIDATE)),
            (&outer("zipped(x, x)"), Some(NO_CANDIDATE)),
        ],
    );
}

/// GEN-10a, GEN-17: the key of a pass over a pack that is passed on stands for
/// the key of each entry. A type that holds it is another type for each, so what
/// the body states of `Tag<0>` says nothing of the others. Written entries have
/// keys of their own.
#[test]
fn a_type_that_holds_the_key_of_a_pass_is_one_for_each_entry() {
    judge(
        "struct Tag<const n: i64> { v: i64 }\n\
         operator pair<A, B>(a: A, b: B) -> i64\n\
         operator tagged<X, T>(x: X, y: T) -> i64\n\
         impl const fn tagged<X, ...Ts{2:*}>(x: X, y: tuple<...Ts>) -> i64\n    \
         requires each k in arg_keys(Ts) { pair(X, Tag<k>) -> i64 } => 1\n",
        &[
            (
                "const fn bounded<X, ...Us{2:*}>(x: X, y: tuple<...Us>) -> i64\n    \
                 requires pair(X, Tag<0>) -> i64 && each U in types(Us) { U in {i64, str} } => tagged(x, y)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn open<X, ...Us{2:*}>(x: X, y: tuple<...Us>) -> i64\n    \
                 requires pair(X, Tag<0>) -> i64 => tagged(x, y)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn written<X>(x: X, y: tuple<i64, str>) -> i64\n    \
                 requires pair(X, Tag<0>) -> i64 && pair(X, Tag<1>) -> i64 => tagged(x, y)",
                None,
            ),
            (
                "const fn short<X>(x: X, y: tuple<i64, str>) -> i64\n    \
                 requires pair(X, Tag<0>) -> i64 => tagged(x, y)",
                Some(NO_CANDIDATE),
            ),
        ],
    );
}

/// GEN-10a, GEN-17: the same where no type of the requirement names a parameter
/// of the body: a candidate for `Tag<0>` alone does not take the other entries.
#[test]
fn a_candidate_for_the_first_key_is_not_one_for_each_entry() {
    let shared = "struct Tag<const n: i64> { v: i64 }\n\
         operator pair<A, B>(a: A, b: B) -> i64\n\
         impl const fn pair(a: i64, b: Tag<0>) -> i64 => 1\n\
         operator tagged<X, T>(x: X, y: T) -> i64\n\
         impl const fn tagged<X, ...Ts{2:*}>(x: X, y: tuple<...Ts>) -> i64\n    \
         requires each k in arg_keys(Ts) { pair(X, Tag<k>) -> i64 } => 1\n";
    let written = "const fn written(y: tuple<i64, str>) -> i64 => tagged(1, y)";
    judge(
        shared,
        &[
            (
                "const fn bounded<...Us{2:*}>(y: tuple<...Us>) -> i64\n    \
                 requires each U in types(Us) { U in {i64, str} } => tagged(1, y)",
                Some(NO_CANDIDATE),
            ),
            (
                "const fn open<...Us{2:*}>(y: tuple<...Us>) -> i64 => tagged(1, y)",
                Some(NO_CANDIDATE),
            ),
            (written, Some(NO_CANDIDATE)),
        ],
    );
    judge(
        &format!("{shared}impl const fn pair(a: i64, b: Tag<1>) -> i64 => 2\n"),
        &[(written, None)],
    );
}
