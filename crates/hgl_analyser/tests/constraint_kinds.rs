//! GEN-13a, GEN-13b: the analyser settles kinds from declaration constraints.

#[path = "analyser/common/mod.rs"]
mod common;

use common::module;
use hgl_analyser::{Detail, GenericKind};

/// GEN-13a: comparing unknowns or a Type constant supplies no kind.
/// A field, another relation or a callable's arguments can settle it.
#[test]
fn a_struct_needs_more_than_an_unsettled_comparison() {
    let checked = module(concat!(
        "const K: Type = type(1)\n",
        "struct PairUnknown<X, Y> requires X == Y { v: i64 }\n",
        "struct ConstUnknown<X> requires X == K { v: i64 }\n",
        "struct Unequal<X, Y> requires Y != X { v: i64 }\n",
        "struct PairKnown<X, Y> requires X == Y { v: Y }\n",
        "struct Chain<X, Y> requires X == Y && Y in {i64} { v: i64 }\n",
        "const fn free<X, Y>() -> bool requires X == Y => true\n",
        "const fn supplied() -> bool => free<i64, i64>()\n",
        "struct SelfOnly<X> requires X == X { v: i64 }\n",
        "struct Members<X, Y> requires X in {Y} { v: i64 }\n",
        "struct Values<X, Y> requires X == Y && Y in {-1, -2} { v: i64 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:20 type/generic.kind_unresolved GEN-13",
            "m.hgl:3:23 type/generic.kind_unresolved GEN-13",
            "m.hgl:4:21 type/generic.kind_unresolved GEN-13",
            // UNIT-10 also reports K where the other operand has no kind.
            "m.hgl:4:38 type/type.not_a_type UNIT-10",
            "m.hgl:5:16 type/generic.kind_unresolved GEN-13",
            "m.hgl:5:19 type/generic.kind_unresolved GEN-13",
            "m.hgl:10:17 type/generic.kind_unresolved GEN-13",
            "m.hgl:11:16 type/generic.kind_unresolved GEN-13",
            "m.hgl:11:19 type/generic.kind_unresolved GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-13b, TYPE-18: a Type default can hold a type as a value.
/// A numeric default or a query of a numeric value cannot do that.
#[test]
fn a_type_default_is_distinct_from_an_ordinary_value_use() {
    let checked = module(concat!(
        "const fn held<U>(x: Type = U) -> i64 requires U == i64 => 1\n",
        "struct Held<U> requires U == i64 { v: Type = U }\n",
        "const fn number<U>(x: i64 = U) -> i64 requires type(U) in {i64} => x\n",
        "const fn bad_default<U>(x: i64 = U) -> i64 requires U in {i64, f64} => x\n",
        "const fn bad_query<U>() -> i64 requires type(U) in {i64, f64} && U in {i64, f64} => 1\n",
        "const fn reversed<U>() -> i64 requires U == i64 && type(U) == i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:53 type/generic.kind_conflict GEN-13",
            "m.hgl:6:66 type/generic.kind_conflict GEN-13",
            "m.hgl:7:57 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-14: signed literals and both TYPE-7 enum member
/// spellings make a value parameter even without a signature use.
#[test]
fn negative_numbers_and_enum_members_require_values() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const fn neg<N>() -> bool requires N in {-1, -2} => true\n",
        "const fn implied<M>() -> bool requires M in {.fast, .slow} => true\n",
        "const fn qualified<M>() -> bool requires M == Mode.fast => true\n",
        "const fn good() -> bool => neg<-1>() && implied<Mode.fast>() && qualified<Mode.fast>()\n",
        "const fn a() -> bool => neg<i64>()\n",
        "const fn b() -> bool => implied<i64>()\n",
        "const fn c() -> bool => qualified<i64>()\n",
        "const fn mixed<N>(x: N) -> bool requires N == -1 => true\n",
        "const fn mixed_mode<M>(x: M) -> bool requires M in {.slow} => true\n",
        "const fn fraction<F>() -> bool requires F == -1.5 => true\n",
        "const fn d() -> bool => fraction<i64>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:29 type/generic.argument_kind GEN-14",
            "m.hgl:8:33 type/generic.argument_kind GEN-14",
            "m.hgl:9:35 type/generic.argument_kind GEN-14",
            "m.hgl:10:42 type/generic.kind_conflict GEN-13",
            "m.hgl:11:47 type/generic.kind_conflict GEN-13",
            "m.hgl:13:34 type/generic.argument_kind GEN-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-13a/b, TYPE-10, TYPE-18: a comparison also tells the
/// kind of a parameter on its right. Check the resulting kinds directly.
#[test]
fn a_known_operand_settles_a_parameter_on_either_side() {
    let checked = module(concat!(
        "struct One<N> requires 1 in {N} { v: i64 }\n",
        "struct Integer<T> requires i64 in {T} { v: i64 }\n",
        "struct Meta<T> requires T in {Type} { v: i64 }\n",
        "struct Sized<X, N> requires X == N { xs: list<i64, N> }\n",
        "struct ByNumber<X, const N: i64> requires X == N { v: i64 }\n",
        "struct Queried<X, N> requires X == N && type(N) == i64 { v: i64 }\n",
        "struct Defaulted<X, N> requires X == N { v: i64 = N }\n",
        "const LIMIT: i64 = 2\n",
        "struct Limited<X> requires X == LIMIT { v: i64 }\n",
        "enum Mode { fast }\n",
        "struct Delay<D> requires D == -1s { v: i64 }\n",
        "struct Sum<D> requires D == 1 + 1 { v: i64 }\n",
        "struct Constructed<D> requires D == Mode(0) { v: i64 }\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    let m = checked.program.module("m").unwrap();
    for (declaration, detail) in m.declarations.iter().zip(&m.details) {
        if let Detail::Struct(structure) = detail {
            let name = declaration.name.as_str();
            let kind = &structure.generics[0].kind;
            if matches!(name, "Integer" | "Meta") {
                assert_eq!(kind, &GenericKind::Type, "{name}");
            } else {
                assert!(matches!(kind, GenericKind::Value(_)), "{name}: {kind:?}");
            }
        }
    }
}

/// TYPE-14, TYPE-18, GEN-13b: a value which can hold a type can compare
/// with one, including through a nullable default or a struct argument.
#[test]
fn a_descriptor_value_can_compare_with_a_type() {
    let checked = module(concat!(
        "const fn held<U>(x: Type = U) -> i64 requires type(U) == Type && U == i64 => 1\n",
        "const fn optional<U>(x: Type? = U) -> i64 requires U == i64 => 1\n",
        "struct Tag<const K: Type> { v: i64 }\n",
        "struct Holder<U> requires U == i64 { tag: Tag<U> }\n",
        "struct Unsettled<X, const K: Type> requires X == K { v: i64 }\n",
        "struct NumberSlot<const N: i64> { v: i64 }\n",
        "struct BadSlot<U> requires U == i64 { item: NumberSlot<U> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:18 type/generic.kind_unresolved GEN-13",
            "m.hgl:8:56 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3c, GEN-13a: a set that turns out to be mixed cannot settle
/// the parameter, regardless of the order in which the evidence arrives.
#[test]
fn set_members_settle_before_the_set_supplies_a_kind() {
    let checked = module(concat!(
        "struct Pick<X, Y> requires X in {i64, Y} && Y == -1 { v: i64 }\n",
        "struct Swap<X, Y> requires Y == -1 && X in {i64, Y} { v: i64 }\n",
        "struct Both<X, Y> requires X in {i64, Y} && Y == f64 { v: i64 }\n",
        "const fn chain<A, B, C>(xs: list<i64, C>) -> bool\n",
        "    requires A == B && B in {i64} && C == A => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:3:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:6:38 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
}
