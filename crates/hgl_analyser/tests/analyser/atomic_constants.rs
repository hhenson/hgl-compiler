//! An ordinary value given in composition where an `atomic` of its type is
//! expected (FN-3, TYPE-5, TYPE-9, GEN-5).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{module, selected};

const NONE: [&str; 0] = [];

const QUOTE: &str = concat!(
    "struct Quote {\n",
    "    bid: f64\n",
    "    ask: f64\n",
    "}\n",
    "const Q: Quote = Quote(bid: 1.0, ask: 2.0)\n",
    "fn quote(q: atomic<Quote>) -> atomic<Quote> => q\n",
);

/// FN-3: "An ordinary value of type T is accepted where composition expects
/// a connection of T". So of an `atomic<T>`: at an argument, a result, an
/// annotated binding and each branch of an `if`, of a constructor, a module
/// constant, a `const` parameter and a keyed literal.
#[test]
fn an_ordinary_struct_is_taken_where_its_atomic_is_expected() {
    let checked = module(&format!(
        "{QUOTE}\
fn constructed() -> atomic<Quote> => quote(Quote(bid: 1.0, ask: 2.0))
fn named() -> atomic<Quote> => quote(Q)
fn parameter(const c: Quote) -> atomic<Quote> => quote(c)
fn keyed() -> atomic<Quote> => quote({{bid: 1.0, ask: 2.0}})
fn integers() -> atomic<Quote> => quote({{bid: 1, ask: 2}})
fn made() -> atomic<Quote> => Quote(bid: 1.0, ask: 2.0)
fn annotated() -> atomic<Quote> {{
    let q: atomic<Quote> = Q
    return q
}}
fn branches(c: bool) -> atomic<Quote> => if c {{ Q }} else {{ Quote(bid: 2.0, ask: 3.0) }}
fn one_branch(c: bool, q: atomic<Quote>) -> atomic<Quote> => if c {{ q }} else {{ Q }}
fn nullable(q: atomic<Quote>?) -> atomic<Quote> {{
    when valid(q) {{ return q }}
}}
fn to_nullable() -> atomic<Quote> => nullable(Q)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-5, EXPR-9: the atomic's payload gives a written collection, a
/// tuple and a generic struct's constructor their types, also where they are
/// nested in a tuple, a list or a dictionary.
#[test]
fn an_atomic_place_gives_a_written_value_its_type() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "fn li(v: atomic<list<i64>>) -> atomic<list<i64>> => v\n",
        "fn se(v: atomic<set<i64>>) -> atomic<set<i64>> => v\n",
        "fn di(v: atomic<dict<str, i64>>) -> atomic<dict<str, i64>> => v\n",
        "fn tu(v: atomic<tuple<f64, str>>) -> atomic<tuple<f64, str>> => v\n",
        "fn bo(v: atomic<Box<f64>>) -> atomic<Box<f64>> => v\n",
        "fn listed() -> atomic<list<i64>> => li([1, 2])\n",
        "fn empty() -> atomic<list<i64>> => li([])\n",
        "fn built() -> atomic<list<i64>> => li([for x in [1, 2]: x * 2])\n",
        "fn members() -> atomic<set<i64>> => se({1, 2})\n",
        "fn entries() -> atomic<dict<str, i64>> => di({\"a\": 1})\n",
        "fn positions() -> atomic<tuple<f64, str>> => tu((1, \"x\"))\n",
        "fn boxed() -> atomic<Box<f64>> => bo(Box(value: 1))\n",
        "fn boxed_keys() -> atomic<Box<f64>> => bo({value: 1.0})\n",
        "fn nested(v: atomic<list<i64>>) -> list<atomic<list<i64>>, 2> => [[1], v]\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2, GEN-5: the constant says what a generic `atomic<T>` is, of a
/// function and of an operator's candidate, and a candidate for the atomic
/// takes it.
#[test]
fn a_constant_decides_the_type_an_atomic_parameter_holds() {
    let checked = module(&format!(
        "{QUOTE}\
fn held<T>(value: atomic<T>) -> atomic<T> => value
fn free() -> i64 {{
    let q = held(Q)
    return 1
}}
operator taken<T>(value: T) -> i64
impl fn taken(value: atomic<Quote>) -> i64 {{ when {{ return 1 }} }}
operator any_atomic<T>(value: T) -> i64
impl fn any_atomic<T>(value: atomic<T>) -> i64 {{ when {{ return 2 }} }}
fn candidate() -> i64 => taken(Q)
fn generic_candidate() -> i64 => any_atomic(Q)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5: a candidate that takes the constant as it is stays selected beside
/// one that has it wired into an atomic.
#[test]
fn the_structural_candidate_outranks_the_atomic_one_for_a_constant() {
    let checked = module(&format!(
        "{QUOTE}\
operator either<T>(value: T) -> i64
impl fn either(value: Quote) -> i64 {{ when valid(value.bid) {{ return 1 }} }}
impl fn either(value: atomic<Quote>) -> i64 {{ when {{ return 2 }} }}
fn chosen() -> i64 => either(Q)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "chosen"),
        ["either(Quote)"],
        "{}",
        checked.report
    );
}

/// GEN-5, TYPE-3: of a child struct's constant, a parent taken as it is
/// stays selected beside the child's atomic, and of two atomics the child's
/// outranks the parent's.
#[test]
fn a_childs_constant_ranks_wiring_before_widening() {
    let checked = module(
        "abstract struct Base { id: i64 }\n\
         struct Leaf : Base { l: i64 }\n\
         const L: Leaf = Leaf(id: 1, l: 2)\n\
         operator beside<T>(v: T) -> i64\n\
         impl fn beside(v: Base) -> i64 { when valid(v.id) { return 1 } }\n\
         impl fn beside(v: atomic<Leaf>) -> i64 { when { return 2 } }\n\
         operator within<T>(v: T) -> i64\n\
         impl fn within(v: atomic<Base>) -> i64 { when { return 1 } }\n\
         impl fn within(v: atomic<Leaf>) -> i64 { when { return 2 } }\n\
         fn structural() -> i64 => beside(L)\n\
         fn atomics() -> i64 => within(L)\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, candidate) in [
        ("structural", "beside(Base)"),
        ("atomics", "within(atomic<Leaf>)"),
    ] {
        assert_eq!(selected(&checked, name), [candidate], "{}", checked.report);
    }
}

/// EXPR-5, TYPE-5: a connection of the structural struct is no atomic of it,
/// a constructor given a connection makes no constant, and a value of
/// another type is none of the atomic's.
#[test]
fn a_connection_and_a_value_of_another_type_stay_refused() {
    let checked = module(&format!(
        "{QUOTE}\
fn structural(q: Quote) -> atomic<Quote> => quote(q)
fn constructed(x: f64) -> atomic<Quote> => quote(Quote(bid: x, ask: 2.0))
fn scalar() -> atomic<Quote> => quote(1.0)
"
    ));
    let found = checked.summary();
    assert_eq!(found.len(), 3, "{}", checked.report);
    for (line, finding) in (8..).zip(&found) {
        assert!(
            finding.starts_with(&format!("m.hgl:{line}:"))
                && finding.ends_with("type/type.mismatch EXPR-5"),
            "{}",
            checked.report
        );
    }
}

/// GEN-2b, FN-3: a constant and a connection decide an `atomic<T>` in
/// either order, whichever of them is the parent.
#[test]
fn a_constant_and_a_connection_widen_an_atomic_parameter_in_either_order() {
    let checked = module(
        "abstract struct Shape { id: i64 }
struct Round : Shape { r: f64 }
const R: Round = Round(id: 1, r: 1.0)
const S: Shape = Round(id: 2, r: 2.0)
fn both<T>(a: atomic<T>, b: atomic<T>) -> i64 => 1
operator tag<T>(a: atomic<T>, b: atomic<T>) -> i64
impl fn tag<T>(a: atomic<T>, b: atomic<T>) -> i64 { when { return 1 } }

fn annotated(s: atomic<Shape>) -> i64 {
    let r: atomic<Round> = R
    return both(r, s) + both(s, r)
}
fn child_constant(s: atomic<Shape>) -> i64 => both(R, s) + both(s, R)
fn parent_constant(r: atomic<Round>) -> i64 => both(r, S) + both(S, r)
fn constants() -> i64 => both(R, S) + both(S, R)
fn child_candidate(s: atomic<Shape>) -> i64 => tag(R, s) + tag(s, R)
fn parent_candidate(r: atomic<Round>) -> i64 => tag(r, S) + tag(S, r)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-3, FN-6, GEN-5c, ERR-12: wire a value call's result and read
/// a nullable constant before supplying a temporal candidate.
#[test]
fn a_value_call_can_supply_an_atomic_constant() {
    let checked = module(&format!(
        "{QUOTE}\
operator make<T>(x: T) -> Quote
impl const fn make(x: i64) -> Quote => Q
fn made() -> atomic<Quote> => make(1)
operator maybe_make<T>(x: T) -> Quote?
impl const fn maybe_make(x: i64) -> Quote? => Q
fn read_result() -> atomic<Quote> => maybe_make(1)
operator take<T>(x: T) -> i64
impl fn take(x: atomic<Quote>) -> i64 {{ when {{ return 1 }} }}
fn read_it(const x: Quote?) -> i64 => take(x)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(selected(&checked, "made"), ["make(i64)"]);
    assert_eq!(selected(&checked, "read_result"), ["maybe_make(i64)"]);
    assert_eq!(selected(&checked, "read_it"), ["take(atomic<Quote>)"]);
}

/// FN-3, GEN-5c: neither a temporal nor a lifted call gives a constant.
#[test]
fn a_structural_connection_cannot_supply_an_atomic_result() {
    for role in [
        "impl fn make(x: i64) -> Quote { when { return Q } }",
        "impl const fn make(x: i64) -> Quote => Q",
    ] {
        let checked = module(&format!(
            "{QUOTE}\
operator make<T>(x: T) -> Quote
{role}
fn made(x: i64) -> atomic<Quote> => make(x)
"
        ));
        assert!(checked.rejected, "{}", checked.report);
    }
}

/// GEN-5g, EXPR-9, FN-3: the payload supplies the bracket reading.
#[test]
fn brackets_at_atomic_candidates_prefer_a_list() {
    let checked = module(
        "operator pick<T>(x: T) -> i64
impl fn pick(x: atomic<set<i64>>) -> i64 { when { return 2 } }
impl fn pick(x: atomic<list<i64>>) -> i64 { when { return 1 } }
fn brackets() -> i64 => pick([1, 2])
",
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert!(
        checked
            .summary()
            .iter()
            .any(|line| line.contains("operator.sequence_reading")),
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "brackets"), ["pick(atomic<list<i64>>)"]);
}
