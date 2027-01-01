//! The plan of core's structural `==` (OPS-2).

use hgl_analyser::{Scalar, Type};

use hgl_lower::equality::{Equality, finds_by, ordered, structural};

use super::{LIMITS, body, declaration, program, returned_instance, signature, typed};

/// OPS-2, OPS-12, OPS-14, TYPE-14: each part is compared by the `==` that its type selects, and
/// a `compare_` of the program's by its outcome.
#[test]
fn each_part_is_compared_by_its_own_type() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Grade {
    label: str
    rank: i64
}
struct Money {
    cents: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => lhs.cents <=> rhs.cents
const fn same(
    a: tuple<Grade, Money, list<f64>, set<i64>?, dict<str, i64>>,
    b: tuple<Grade, Money, list<f64>, set<i64>?, dict<str, i64>>,
) -> bool => a == b
",
    )]);
    let instances = typed(&program, LIMITS);
    let compared = &signature(&program, "m", "same").parameters[0];
    let plan = structural(&program, &instances, &compared.ty, (None, compared.at));
    let Ok(Equality::Parts(parts)) = plan else {
        panic!("{plan:?}");
    };
    let module = program.module_index("m").unwrap();
    let place = |name| (module, declaration(&program.modules[module], name));
    let [grade, money, rest @ ..] = parts.as_slice() else {
        panic!("{parts:?}");
    };
    for (part, name, outcome) in [(grade, "eq_", false), (money, "compare_", true)] {
        let Equality::Declared(function) = part else {
            panic!("{part:?}");
        };
        assert_eq!(function.declaration, place(name));
        assert_eq!((function.instance, function.outcome), (None, outcome));
    }
    assert_eq!(
        rest,
        [
            Equality::List(Box::new(Equality::Plain)),
            Equality::Nullable(Box::new(Equality::Set)),
            Equality::Dict(Box::new(Equality::Plain)),
        ]
    );
}

/// OPS-14, COLL-11. A dictionary compares each value by its own equality,
/// including membership for a set held in a field.
#[test]
fn dictionary_values_keep_their_field_equalities() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Group { members: set<i64> }
struct Book { entries: dict<str, Group> }
const fn same(a: Book, b: Book) -> bool => a == b
",
    )]);
    let instances = typed(&program, LIMITS);
    let compared = &signature(&program, "m", "same").parameters[0];
    let plan = structural(&program, &instances, &compared.ty, (None, compared.at)).unwrap();
    let group = Equality::Parts(vec![Equality::Set]);
    assert_eq!(plan, Equality::Parts(vec![Equality::Dict(Box::new(group))]));
}

/// COLL-11. The members and keys that a plan finds are asked for where it reads them: in
/// a field, and not behind a `compare_` of the program's.
#[test]
fn a_plan_tells_the_keys_that_it_finds() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Group { members: set<i64> }
struct Ranked {
    members: set<i64>
    rank: i64
}
impl const fn compare_(lhs: Ranked, rhs: Ranked) -> CmpResult => lhs.rank <=> rhs.rank
struct Book { entries: dict<str, Group> }
struct Table { entries: dict<str, Ranked> }
const fn book(a: Book, b: Book) -> bool => a == b
const fn table(a: Table, b: Table) -> bool => a == b
",
    )]);
    let instances = typed(&program, LIMITS);
    // TYPE-1: an `f64` is no member of a set, so the sets hold an `i64`.
    let whole = |ty: &Type| *ty == Type::Scalar(Scalar::I64);
    for (name, found) in [("book", true), ("table", false)] {
        let compared = &signature(&program, "m", name).parameters[0];
        let plan = structural(&program, &instances, &compared.ty, (None, compared.at)).unwrap();
        assert_eq!(
            finds_by(&program, &compared.ty, &plan, &whole),
            found,
            "{name}"
        );
    }
}

/// OPS-12, OPS-14, COLL-11. Core's default `==` of a collection is planned from what
/// answers its `<=>`, without the body of that. A `compare_` of the program's is left to
/// the call.
#[test]
fn collections_with_an_order_are_planned_by_their_answers() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Money { cents: i64 }
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => lhs.cents <=> rhs.cents
const fn pair(a: tuple<i64, str>, b: tuple<i64, str>) -> bool => a == b
const fn book(a: dict<str, i64>, b: dict<str, i64>) -> bool => a == b
const fn noted(a: dict<str, i64?>, b: dict<str, i64?>) -> bool => a == b
const fn groups(a: dict<str, set<str>>, b: dict<str, set<str>>) -> bool => a == b
const fn rows(a: list<tuple<f64, set<i64>>>, b: list<tuple<f64, set<i64>>>) -> bool => a == b
const fn paid(a: list<Money>, b: list<Money>) -> bool => a == b
",
    )]);
    let instances = typed(&program, LIMITS);
    let plan = |name: &str| {
        let compared = &signature(&program, "m", name).parameters[0];
        let instance = returned_instance(&program, &instances, body(&program, "m", name));
        let [order] = instance.key().answers.as_slice() else {
            panic!("{name} has one requirement");
        };
        let site = (None, compared.at);
        ordered(&program, &instances, (&compared.ty, order), site)
    };
    let dict = |value| Some(Equality::Dict(Box::new(value)));
    let pair = Equality::Parts(vec![Equality::Plain, Equality::Plain]);
    assert_eq!(plan("pair"), Some(pair));
    assert_eq!(plan("book"), dict(Equality::Plain));
    assert_eq!(
        plan("noted"),
        dict(Equality::Nullable(Box::new(Equality::Plain)))
    );
    assert_eq!(plan("groups"), dict(Equality::Set));
    let row = Equality::Parts(vec![Equality::Plain, Equality::Set]);
    assert_eq!(plan("rows"), Some(Equality::List(Box::new(row))));
    assert_eq!(plan("paid"), None);
}
