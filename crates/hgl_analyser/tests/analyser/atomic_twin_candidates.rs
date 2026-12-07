//! A `delta<atomic<W?>>` candidate beside a collection candidate: the
//! atomic's twin `W` is admitted where the delta is expected (TYPE-16),
//! so GEN-5 ranks the two as it ranks `T?` beside a collection.

use crate::common;

use common::{module, selected};

const PA: &str = concat!(
    "operator pa<T>(value: T) -> str\n",
    "impl const fn pa<T>(value: tuple<T>) -> str => \"tuple\"\n",
    "impl const fn pa<T>(value: list<T>) -> str => \"list\"\n",
    "impl const fn pa<T>(value: delta<atomic<T?>>) -> str => \"delta-atomic\"\n",
);

/// GEN-5: "a candidate that takes an argument as the type it is outranks
/// one for which the argument is widened". TYPE-16: "The atomic's twin is
/// a `delta<atomic<W>>`, which is W, where a `delta<atomic<W?>>` is
/// expected". A tuple or sequence written out in the call selects the
/// tuple or list candidate; a typed one and a delta select as before.
#[test]
fn a_collection_candidate_outranks_the_atomic_twin_for_a_bare_value() {
    let checked = module(&format!(
        "{PA}const fn calls(t: tuple<i64>, xs: list<i64>) -> str {{\n\
         \x20   let a = pa((3,))\n\
         \x20   let b = pa([1, 2])\n\
         \x20   let c = pa(t)\n\
         \x20   let d = pa(xs)\n\
         \x20   let e = pa(delta<atomic<list<i64>?>>(value: [1, 2]))\n\
         \x20   let f = pa(delta<atomic<list<i64>?>>())\n\
         \x20   return a\n\
         }}\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "pa(tuple<T>)",
            "pa(list<T>)",
            "pa(tuple<T>)",
            "pa(list<T>)",
            "pa(delta<atomic<T?>>)",
            "pa(delta<atomic<T?>>)",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5, TYPE-14: the same candidates with `T?` in place of the delta
/// rank the same way.
#[test]
fn the_nullable_widening_ranks_the_same_way() {
    let checked = module(&format!(
        "{}const fn calls() -> str {{\n\
         \x20   let a = pa((3,))\n\
         \x20   let b = pa([1, 2])\n\
         \x20   return a\n\
         }}\n",
        PA.replace("delta<atomic<T?>>", "T?")
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["pa(tuple<T>)", "pa(list<T>)"],
        "{}",
        checked.report
    );
}
