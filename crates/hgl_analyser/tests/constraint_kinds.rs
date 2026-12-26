//! GEN-13a, GEN-13b: the analyser settles kinds from declaration constraints.

#[path = "analyser/common/mod.rs"]
mod common;

use common::module;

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
