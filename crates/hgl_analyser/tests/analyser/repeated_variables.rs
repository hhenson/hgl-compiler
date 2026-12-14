//! GEN-12: "a repeated variable counts once". A candidate that repeats a
//! type variable is more specific than one that writes independent
//! variables in the same places, where no other rank step parts them
//! (owner ruling `q-cfbf4330`; GEN-12a and GEN-12b are the rule's
//! parts as hgl_spec#393 words them; #1367).

use crate::common;

use common::{Checked, module, selected};

const SHARED: &str = "impl const fn rel<T>(a: T, b: T) -> str => \"shared\"\n";
const INDEPENDENT: &str = "impl const fn rel<A, B>(a: A, b: B) -> str => \"independent\"\n";

/// The operator and its two candidates, in the order given.
fn rel(first: &str, second: &str, calls: &str) -> Checked {
    module(&format!(
        "operator rel<A, B>(a: A, b: B) -> str\n{first}{second}{calls}"
    ))
}

fn codes(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect()
}

/// GEN-12b, condition 2: "the candidate that repeats it is the more
/// specific, and is selected", in either declaration order, with no
/// GEN-6 declaration warning. Condition 1 and GEN-12, condition 4:
/// `"x"` does not fit the `T` that `1` bound, so `rel(1, "x")` has the
/// independent candidate alone.
#[test]
fn a_repeated_variable_outranks_independent_ones_in_either_order() {
    let calls = "const fn same() -> str => rel(1, 2)\n\
                 const fn mixed() -> str => rel(1, \"x\")\n";
    for (first, second) in [(SHARED, INDEPENDENT), (INDEPENDENT, SHARED)] {
        let checked = rel(first, second, calls);
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(selected(&checked, "same"), ["rel(T, T)"]);
        assert_eq!(selected(&checked, "mixed"), ["rel(A, B)"]);
    }
}

/// GEN-12, condition 4: the binding follows the declared parameter
/// order, whatever order the call writes the arguments in. Spec #393's
/// P7 shape: `contact(back: false, front: armed)` selects the candidate
/// that repeats `C`.
#[test]
fn named_arguments_bind_the_repeated_variable_in_declared_order() {
    let checked = module(concat!(
        "operator contact<F, B>(front: F, back: B) -> str\n",
        "impl const fn contact<C>(front: C, back: C) -> str => \"one channel\"\n",
        "impl const fn contact<F, B>(front: F, back: B) -> str => \"through\"\n",
        "const fn readout(armed: bool) -> str => contact(back: false, front: armed)\n",
        "const fn mixed(armed: bool) -> str => contact(back: 1, front: armed)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "readout"), ["contact(C, C)"]);
    assert_eq!(selected(&checked, "mixed"), ["contact(F, B)"]);
}

/// GEN-12a, condition 1: the parts of a parameter's type are components
/// too, so a variable repeated inside a structure, or between a
/// structure and a parameter, counts as one written twice at the top.
#[test]
fn a_variable_repeated_inside_a_structure_counts() {
    let checked = module(concat!(
        "operator pair<A, B>(p: tuple<A, B>) -> str\n",
        "impl const fn pair<A, B>(p: tuple<A, B>) -> str => \"independent\"\n",
        "impl const fn pair<T>(p: tuple<T, T>) -> str => \"shared\"\n",
        "operator member<A, B>(items: list<A>, item: B) -> str\n",
        "impl const fn member<A, B>(items: list<A>, item: B) -> str => \"independent\"\n",
        "impl const fn member<T>(items: list<T>, item: T) -> str => \"shared\"\n",
        "const fn same_pair() -> str => pair((1, 2))\n",
        "const fn mixed_pair() -> str => pair((1, \"x\"))\n",
        "const fn same_member() -> str => member([1, 2], 3)\n",
        "const fn mixed_member() -> str => member([1, 2], \"x\")\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "same_pair"), ["pair(tuple<T, T>)"]);
    assert_eq!(selected(&checked, "mixed_pair"), ["pair(tuple<A, B>)"]);
    assert_eq!(selected(&checked, "same_member"), ["member(list<T>, T)"]);
    assert_eq!(selected(&checked, "mixed_member"), ["member(list<A>, B)"]);
}

/// GEN-12b, condition 2 applies where "no other rank step parts them":
/// a concrete type still outranks a repeated variable (GEN-5), and so
/// does a concrete type in one place beside an independent variable in
/// the other, in either orientation (Spec #393 controls). Whether a
/// shared variable should instead tie with such a candidate is not
/// ruled, and is not checked here.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_concrete_place_still_outranks_a_repeated_variable() {
    let calls = "const fn same() -> str => rel(1, 2)\n";
    for concrete in [
        "impl const fn rel(a: i64, b: i64) -> str => \"concrete\"\n",
        "impl const fn rel<U>(a: i64, b: U) -> str => \"first\"\n",
        "impl const fn rel<U>(a: U, b: i64) -> str => \"second\"\n",
    ] {
        for (first, second) in [(SHARED, concrete), (concrete, SHARED)] {
            let checked = rel(first, second, calls);
            assert!(checked.findings.is_empty(), "{}", checked.report);
            assert_ne!(selected(&checked, "same"), ["rel(T, T)"]);
        }
    }
}

/// GEN-5, R5 ranks before R6: the candidate that takes the argument as
/// the type it is still wins over the one that repeats a variable and
/// widens the second argument to the first's type.
#[test]
fn an_earlier_rank_step_still_decides_before_sharing() {
    let checked = rel(
        SHARED,
        INDEPENDENT,
        "const fn widened(x: f64, n: i64) -> str => rel(x, n)\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "widened"), ["rel(A, B)"]);
}

/// GEN-12a, condition 3: where each candidate shares variables the other
/// does not, neither outranks, and a call both take is ambiguous.
#[test]
fn different_sharings_leave_neither_candidate_more_specific() {
    let checked = module(concat!(
        "operator tri<A, B, C>(a: A, b: B, c: C) -> str\n",
        "impl const fn tri<T, U>(a: T, b: T, c: U) -> str => \"front\"\n",
        "impl const fn tri<T, U>(a: U, b: T, c: T) -> str => \"back\"\n",
        "impl const fn tri<A, B, C>(a: A, b: B, c: C) -> str => \"none\"\n",
        "const fn all() -> str => tri(1, 2, 3)\n",
        "const fn front() -> str => tri(1, 2, \"x\")\n",
    ));
    assert!(
        codes(&checked).contains(&"operator/operator.ambiguous"),
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "front"), ["tri(T, T, U)"]);
}
