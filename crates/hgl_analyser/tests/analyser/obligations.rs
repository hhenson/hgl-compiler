//! GEN-7's instance obligations (hgl-compiler#1040, steps 2 and 3): what a
//! generic declaration leaves to its instances, recorded where it is
//! admitted, and read by each instance that needs it. Each test cites
//! its rule and the issue its program comes from.

use crate::common;

use common::{Checked, module};
use hgl_analyser::obligations::{Entry, Need};

/// No lines.
const NONE: [&str; 0] = [];

/// The declaration `name` of module `m` as a `(module, declaration)`.
fn declared(checked: &Checked, name: &str) -> (usize, usize) {
    let module = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("module m exists");
    let declaration = checked.program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    (module, declaration)
}

/// GEN-7, I3 (#681): "In the instance the call is of the type its
/// selected candidate gives". `Need(inner: values)` is judged in
/// `outer<i64>`, where `values` is a `list<i64, 3>`; the declaration
/// records the use at the construction and rejects nothing.
#[test]
fn a_use_of_a_selected_result_is_left_to_each_instance() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Need<T> requires T in {list<i64, 3>, i64} { inner: T }\n",
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Need(inner: values).inner[0]\n",
        "}\n",
        "test t { assert outer(5) == 5 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let outer = declared(&checked, "outer");
    let obligations = checked.program.obligations(outer);
    let deferred: Vec<_> = obligations
        .iter()
        .filter(|obligation| obligation.need == Need::Always)
        .map(|obligation| (obligation.entry, checked.program.slice(obligation.at)))
        .collect();
    assert_eq!(deferred, [(Entry::ResultUse, Some("Need(inner: values)"))]);
}

/// GEN-7, I3 and GEN-3 (#681): where the selected candidate's result does
/// not meet the `requires`, the instance rejects at the call that makes
/// it, outside every generic body.
#[test]
fn an_instance_whose_selected_result_fails_rejects_at_its_making_call() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Need<T> requires T in {list<i64, 3>, i64} { inner: T }\n",
        "const fn outer<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Need(inner: values).inner[0]\n",
        "}\n",
        "test t { assert outer(5) == 5 }\n",
        "test bad { assert outer(\"x\") == 1 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:19 constraint/requires.unmet GEN-3"]
    );
}

/// GEN-3, GEN-7, D1 and D3: a struct's `requires` that fails whatever
/// the selected results are, for a concrete argument beside one, is the
/// declaration's: it rejects where the declaration is written, with no
/// call. Only what a provisional argument decides is left to instances.
#[test]
fn an_instance_independent_requires_rejects_where_it_is_declared() {
    let checked = module(concat!(
        "operator items_of<T, C>(value: T) -> C\n",
        "impl const fn items_of<T>(value: T) -> list<i64, 2> => [1, 2]\n",
        "impl const fn items_of(value: i64) -> list<i64, 3> => [value, value + 1, value + 2]\n",
        "struct Pair<A, B> requires B in {i64} {\n",
        "    first: A\n",
        "    second: B\n",
        "}\n",
        "export const fn wrong<T>(value: T) -> i64 {\n",
        "    let values = items_of(value)\n",
        "    return Pair(first: values, second: \"x\").first[0]\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:12 constraint/requires.unmet GEN-3"]
    );
    let wrong = declared(&checked, "wrong");
    assert!(
        checked
            .program
            .obligations(wrong)
            .iter()
            .all(|obligation| obligation.need != Need::Always)
    );
}

/// GEN-3, GEN-7, EXPR-5 (#734): a membership trial reads an operator
/// call's result given to another call, or to an operator, as the
/// member's instance types it: `n1(items, 1)` is an `f64` for `V` =
/// `f64`, its literal read as the selected candidate's parameter.
#[test]
fn a_trial_types_a_selected_result_as_the_members_instance_does() {
    let checked = module(concat!(
        "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
        "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V\n",
        "    requires V in {i64, f64} => if zero == null { items[0] } else { zero + items[0] }\n",
        "const fn chained<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, n1(items, 1))\n",
        "const fn product<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, 1) * n1(items, 2)\n",
        "test t {\n",
        "    assert chained([1.5, 2.0]) == 4.0\n",
        "    assert product([3, 4]) == 20\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7, D2 (#806): a use no listed member admits rejects where it is
/// declared, with no call: the trial still judges it, with each member's
/// own result in place.
#[test]
fn a_use_no_member_admits_rejects_where_it_is_declared() {
    let checked = module(concat!(
        "operator n1<L, C>(items: C, zero: L? = null) -> L\n",
        "impl const fn n1<V>(items: list<V>, zero: V? = null) -> V\n",
        "    requires V in {i64, f64} => if zero == null { items[0] } else { zero + items[0] }\n",
        "export const fn bad<V>(items: list<V>) -> V requires V in {i64, f64} => n1(items, 1) + \"a\"\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:86 operator/operator.no_candidate OPS-1"]
    );
}

/// GEN-7: a declaration with nothing its instances decide records only
/// obligations an instance's inputs bring (a test's candidates, a type
/// parameter bound to none or to `signal`, const inputs): an ordinary
/// instance reads nothing again.
#[test]
fn a_plain_declaration_leaves_its_instances_nothing_to_read() {
    let checked = module(concat!(
        "const fn same<T>(value: T) -> T => value\n",
        "test t { assert same(1) == 1 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let obligations = checked.program.obligations(declared(&checked, "same"));
    let needs: Vec<_> = obligations
        .iter()
        .map(|obligation| obligation.need)
        .collect();
    assert_eq!(
        needs,
        [
            Need::TestScope,
            Need::NoResult,
            Need::Signal,
            Need::Constants
        ]
    );
}
