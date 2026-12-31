//! The plan of core's structural `==` (OPS-2).

use crate::equality::{Equality, structural};

use super::{LIMITS, declaration, program, signature, typed};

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
