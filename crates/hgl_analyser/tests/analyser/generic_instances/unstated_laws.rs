//! The law of a body's own function parameter, in the body's instances
//! (GEN-18b, GEN-7b).

use super::{body, called, instance_called_by, module};

/// GEN-18b: a law the body does not state of its own function parameter
/// neither holds nor fails there, so a candidate that asks it, or its
/// absence, is not admitted, in the body and in each instance whatever
/// function it is given (#2365, #2274). A stated law admits it, and so
/// does a condition that another term settles.
#[test]
fn an_instance_selects_by_the_laws_its_body_states() {
    let checked = module(concat!(
        "operator red<T>(f: const fn(T, T) -> T, a: T) -> str\n",
        "impl const fn red<T>(f: const fn(T, T) -> T, a: T) -> str => \"any\"\n",
        "impl const fn red(f: const fn(i64, i64) -> i64, a: i64) -> str requires associative(f) => \"law\"\n",
        "operator tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64\n",
        "impl const fn tie<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => 1\n",
        "impl const fn tie<B>(f: const fn(i64, i64) -> i64, a: i64, b: B) -> i64 requires !associative(f) => 2\n",
        "impl const fn tie<A>(f: const fn(i64, i64) -> i64, a: A, b: i64) -> i64 => 3\n",
        "operator turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: U) -> i64 => 1\n",
        "impl const fn turn<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 requires associative(f) || !commutative(f) || U == i64 => 2\n",
        "operator each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64\n",
        "impl const fn each_of<...Ts>(f: const fn(i64, i64) -> i64, xs: ...Ts) -> i64 => 1\n",
        "impl const fn each_of<...Us>(f: const fn(i64, i64) -> i64, xs: ...Us) -> i64 requires associative(f) && each U in types(Us) { U == i64 } => 2\n",
        "const fn sub(a: i64, b: i64) -> i64 => a - b\n",
        "const fn turned<U>(f: const fn(i64, i64) -> i64, a: list<U>) -> i64 => turn(f, a)\n",
        "const fn quantified<T>(f: const fn(i64, i64) -> i64, a: T) -> i64 => each_of(f, a, 2)\n",
        "const fn from_turned() -> i64 => turned(add_, [1])\n",
        "const fn from_other() -> i64 => turned(add_, [\"a\"])\n",
        "const fn from_quantified() -> i64 => quantified(add_, 1)\n",
        "const fn generic<T>(f: const fn(T, T) -> T, a: T) -> str => red(f, a)\n",
        "const fn stated<T>(f: const fn(T, T) -> T, a: T) -> str requires associative(f) => red(f, a)\n",
        "const fn plain(f: const fn(i64, i64) -> i64, a: i64) -> str => red(f, a)\n",
        "const fn tied<A, B>(f: const fn(i64, i64) -> i64, a: A, b: B) -> i64 => tie(f, a, b)\n",
        "const fn from_generic() -> str => generic(add_, 1)\n",
        "const fn from_stated() -> str => stated(add_, 1)\n",
        "const fn from_tied() -> i64 => tied(sub, 1, 1)\n",
    ));
    let rejected: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|finding| !finding.contains("candidates_tie"))
        .collect();
    assert_eq!(rejected, [""; 0], "{}", checked.report);
    for (caller, selected) in [
        ("from_generic", "red(const fn(T, T) -> T, T) <i64>"),
        ("from_stated", "red(const fn(i64, i64) -> i64, i64)"),
        ("from_tied", "tie(const fn(i64, i64) -> i64, A, i64) <i64>"),
        (
            "from_turned",
            "turn(const fn(i64, i64) -> i64, list<U>) <i64>",
        ),
        (
            "from_other",
            "turn(const fn(i64, i64) -> i64, U) <list<str>>",
        ),
        (
            "from_quantified",
            "each_of(const fn(i64, i64) -> i64, Ts) <_>",
        ),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(called(&checked, &instance), [selected], "{caller}");
    }
    assert_eq!(
        called(&checked, body(&checked, "plain")),
        ["red(const fn(T, T) -> T, T) <i64>"]
    );
}
