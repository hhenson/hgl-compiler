//! Integration tests for generics in the analyser.

use hgl_analyser::{Detail, GenericKind, Type, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_source::SourceMap;

use common::module;

mod common;

mod atomic_twin_candidates;
mod bracket_bases;
mod candidate_ties;
mod categories;
mod category_packs;
mod fixed_list_candidates;
mod function_specificity;
mod generic_arguments;
mod generic_results;
mod generic_switches;
mod generics;
mod instance_literals;
mod instances;
mod invalid_requests;
mod membership_conversions;
mod omitted_arguments;
mod pack_expansion;
mod pack_member_facts;
mod requirement_matches_body;
mod requires_is;
mod requires_tree;
mod shared_packs;
mod struct_categories;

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

/// The names of the structs of `m` whose first parameter is a value.
fn values_first(checked: &common::Checked) -> Vec<&str> {
    let m = checked.program.module("m").unwrap();
    m.declarations
        .iter()
        .zip(&m.details)
        .filter_map(|(declaration, detail)| match detail {
            Detail::Struct(structure) => {
                matches!(structure.generics.first()?.kind, GenericKind::Value(_))
                    .then_some(declaration.name.as_str())
            }
            _ => None,
        })
        .collect()
}

/// GEN-13a, GEN-13b: the type a constraint gives a value may be any
/// written type, on either side, and is no matter of what a body tries
/// for it (GEN-7c). One which admits `Type` leaves X unresolved.
#[test]
fn a_queried_type_of_any_form_settles_the_other_operand() {
    let checked = module(concat!(
        "struct Row { v: i64 }\n",
        "struct Box<T> { v: T }\n",
        "struct Listed<X, N> requires X == N && type(N) == list<i64> { v: i64 }\n",
        "struct Reversed<X, N> requires X == N && list<i64> == type(N) { v: i64 }\n",
        "struct Scalar<X, N> requires N == X && i64 == type(N) { v: i64 }\n",
        "struct First<X, N> requires type(N) == tuple<i64, str> && X == N { v: i64 }\n",
        "struct Mixed<X, N> requires X == N && type(N) in {dict<str, i64>, Row, i64?} { v: i64 }\n",
        "struct Applied<X, N> requires X == N && type(N) == Box<i64> { v: i64 }\n",
        "struct Within<X, N> requires X == N && i64 in {type(N)} { v: i64 }\n",
        "struct Either<X, N> requires X == N && (type(N) == i64 || type(N) == set<i64>) { v: i64 }\n",
        "struct Held<X, N> requires X == N && type(N) in {i64, Type} { v: i64 }\n",
        "struct Maybe<X, N> requires X == N && (type(N) == i64 || N == N) { v: i64 }\n",
        "struct Optional<X, N> requires X == N && Type? == type(N) { v: i64 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:13:14 type/generic.kind_unresolved GEN-13",
            "m.hgl:14:17 type/generic.kind_unresolved GEN-13",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        values_first(&checked),
        [
            "Listed", "Reversed", "Scalar", "First", "Mixed", "Applied", "Within", "Either"
        ]
    );
}

/// GEN-10, GEN-13a: a fixed slot keeps its declared type whatever number
/// of types the pack beside it takes. A slot of `Type` still admits one.
#[test]
fn a_fixed_slot_beside_a_pack_says_what_its_argument_is() {
    let checked = module(concat!(
        "struct Slot<const K: i64, ...Ts> { v: i64 }\n",
        "struct Last<...Ts, const K: i64> { v: i64 }\n",
        "struct Tag<const K: Type, ...Ts> { v: i64 }\n",
        "struct Of<const K: T, T> { v: i64 }\n",
        "struct None<X, N> requires X == N { s: Slot<N> }\n",
        "struct One<X, N> requires N == X { s: Slot<N, i64> }\n",
        "struct Two<X, N> requires X == N { s: Slot<N, i64, str> }\n",
        "struct After<X, N> requires X == N { s: Last<i64, str, N> }\n",
        "struct Later<X, N> requires X == N { s: Of<N, i64> }\n",
        "struct Open<X, N> requires X == N { s: Tag<N, i64, str> }\n",
        "struct Bad<U> requires U == i64 { s: Slot<U, i64, str> }\n",
        "struct Fine<U> requires i64 == U { s: Tag<U> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:12:43 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        values_first(&checked),
        [
            "Slot", "Tag", "Of", "None", "One", "Two", "After", "Later", "Fine"
        ]
    );
}

/// GEN-13a, TYPE-18: a numeric set rules out the type that a `Type`
/// default alone would admit, in either order and through a comparison.
#[test]
fn a_type_default_does_not_excuse_a_number_compared_with_types() {
    let checked = module(concat!(
        "const fn a<U>(x: Type = U) -> bool requires U in {1, 2} && U in {i64, f64} => true\n",
        "const fn b<U>(x: Type = U) -> bool requires U in {i64, f64} && U in {1, 2} => true\n",
        "const fn c<U, N>(x: Type = U) -> bool requires U == i64 && U == N && N == -1 => true\n",
        "struct D<U> requires i64 == U && 1 == U { v: Type = U }\n",
        "const fn e<U>(x: Type = U) -> bool requires U in {i64, f64} => true\n",
        "const fn f<U>(x: Type = U) -> bool requires U in {1, 2} => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:60 type/generic.kind_conflict GEN-13",
            "m.hgl:3:45 type/generic.kind_conflict GEN-13",
            "m.hgl:4:48 type/generic.kind_conflict GEN-13",
            // N is compared with -1 and with U, which i64 makes a type.
            "m.hgl:4:70 type/generic.kind_conflict GEN-13",
            "m.hgl:5:53 type/generic.kind_conflict GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3d, GEN-13a, TYPE-9, TYPE-16a: a form which stands for a type of
/// its operand says what the operand says, and `error` holds no type.
#[test]
fn a_form_of_a_concrete_type_tells_what_its_operand_does() {
    let checked = module(concat!(
        "struct Strip<X, N> requires X == N && type(N) == strip_null(i64?) { v: i64 }\n",
        "struct Pirts<X, N> requires X == N && strip_null(i64?) == type(N) { v: i64 }\n",
        "struct Atom<X, N> requires X == N && type(N) == atomic<i64> { v: i64 }\n",
        "struct Mota<X, N> requires X == N && atomic<i64> == type(N) { v: i64 }\n",
        "struct Change<X, N> requires X == N && type(N) == delta<i64> { v: i64 }\n",
        "struct Egnahc<X, N> requires X == N && delta<i64> == type(N) { v: i64 }\n",
        "struct Failed<X, N> requires X == N && type(N) == error { v: i64 }\n",
        "struct Deliaf<X, N> requires X == N && error == type(N) { v: i64 }\n",
        "struct Exempt<X, N> requires X == N && type(N) == strip_null(Type?) { v: i64 }\n",
        "struct Tpmexe<X, N> requires X == N && strip_null(Type?) == type(N) { v: i64 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:15 type/generic.kind_unresolved GEN-13",
            "m.hgl:11:15 type/generic.kind_unresolved GEN-13",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        values_first(&checked),
        [
            "Strip", "Pirts", "Atom", "Mota", "Change", "Egnahc", "Failed", "Deliaf"
        ]
    );
}

/// GEN-10, GEN-13a: a slot whose type is read only with the program's
/// types, a dictionary or a struct, rules out a type by its form.
#[test]
fn a_slot_of_any_written_type_says_what_its_argument_is() {
    let checked = module(concat!(
        "struct Row { v: i64 }\n",
        "struct Slot<const K: dict<str, i64>, ...Ts> { v: i64 }\n",
        "struct Rows<const K: Row?, ...Ts> { v: i64 }\n",
        "struct None<X, N> requires X == N { s: Slot<N> }\n",
        "struct One<X, N> requires N == X { s: Slot<N, i64> }\n",
        "struct Two<X, N> requires X == N { s: Slot<N, i64, str> }\n",
        "struct Named<X, N> requires X == N { s: Rows<N, i64, str> }\n",
        "struct Bad<U> requires U == i64 { s: Slot<U, i64, str> }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:43 type/generic.kind_conflict GEN-13"],
        "{}",
        checked.report
    );
    assert_eq!(
        values_first(&checked),
        ["Slot", "Rows", "None", "One", "Two", "Named"]
    );
}

/// GEN-13a: where this pass cannot tell whether a value admits a type,
/// what it is compared with stays open, through a chain too.
#[test]
fn an_operand_of_a_type_not_told_leaves_the_other_open() {
    let checked = module(concat!(
        "struct Row { v: i64 }\n",
        "const ROW: Row = Row(v: 1)\n",
        "struct Of<const K: T, T> { v: i64 }\n",
        "struct Asked<X, N, const M: i64> requires X == N && type(N) == type(M) { v: i64 }\n",
        "struct Unlike<X, N> requires X == N && type(N) != Type { v: i64 }\n",
        "struct Negated<X, N> requires X == N && !(type(N) == Type) { v: i64 }\n",
        "struct Given<X, N, T> requires X == N {\n    s: Of<N, T>\n    v: T\n}\n",
        "struct Typed<X, T, const N: T> requires X == N { v: T }\n",
        "struct Chain<X, Y, N> requires X == Y && Y == N && type(N) != Type { v: i64 }\n",
        "struct Whole<X> requires X == ROW { v: i64 }\n",
    ));
    assert_eq!(checked.summary(), [""; 0], "{}", checked.report);
    assert_eq!(values_first(&checked), ["Of", "Whole"]);
}

/// GEN-3c, GEN-10, GEN-13a: a value the slot's form settles is no longer
/// open, so a set of it and a type is mixed and leaves X unresolved. One
/// whose type is not told still leaves X open, through a chain too.
#[test]
fn a_settled_member_of_a_mixed_set_does_not_leave_the_subject_open() {
    let checked = module(concat!(
        "struct Slot<const K: dict<str, i64>, ...Ts> { v: i64 }\n",
        "struct Of<const K: T, T> { v: i64 }\n",
        "struct Pick<X, N> requires X in {i64, N} { s: Slot<N> }\n",
        "struct Swap<X, N> requires X in {N, i64} { s: Slot<N, i64, str> }\n",
        "struct Chain<W, X, N> requires W == X && X in {i64, N} { s: Slot<N> }\n",
        "struct Same<X, N> requires X == N { s: Slot<N> }\n",
        "struct Open<W, X, N, T> requires W == X && X in {i64, N} {\n",
        "    s: Of<N, T>\n",
        "    v: T\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:5:13 type/generic.kind_unresolved GEN-13",
            "m.hgl:6:14 type/generic.kind_unresolved GEN-13",
            "m.hgl:6:17 type/generic.kind_unresolved GEN-13",
        ],
        "{}",
        checked.report
    );
    assert_eq!(values_first(&checked), ["Slot", "Of", "Same"]);
}

/// GEN-13a, UNIT-10: a type compared with a constant's name is one fault,
/// reported at the constant. A use or a literal that makes a value of the
/// parameter is another, and is reported at the parameter.
#[test]
fn a_type_compared_with_a_constant_is_reported_at_the_constant() {
    let checked = module(concat!(
        "const C: i64 = 3\n",
        "const S: str = \"a\"\n",
        "const fn right<T>(v: T) -> i64 requires T == C => 1\n",
        "const fn left<T>(v: T) -> i64 requires C == T => 1\n",
        "const fn unequal<T>(v: T) -> i64 requires T != C => 1\n",
        "const fn member<T>(v: T) -> i64 requires T in {C} => 1\n",
        "const fn holds<T>(v: T) -> i64 requires C in {T} => 1\n",
        "const fn chain<T, U>(v: T) -> i64 requires T == U && U == C => 1\n",
        "const fn twice<T>(v: T) -> i64 requires T == C && T == S => 1\n",
        "const fn default<U>(x: Type = U) -> i64 requires U == i64 && U == C => 1\n",
        "struct Row<T> requires T == C { v: T }\n",
        "const fn literal<T>(v: T) -> i64 requires T == 3 => 1\n",
        "const fn after<T>(v: T) -> i64 requires T == C && T == 3 => 1\n",
        "const fn before<T>(v: T) -> i64 requires T == 3 && T == C => 1\n",
        "const fn beside<T>(v: T) -> i64 requires T in {C, 5} => 1\n",
        "const fn size<T, U>(v: T, x: list<i64, U>) -> i64 requires T == U && U == C => 1\n",
        "const fn value<N>() -> i64 requires N == C => 1\n",
        "const fn given() -> i64 => value<3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:46 type/type.not_a_type UNIT-10",
            "m.hgl:5:40 type/type.not_a_type UNIT-10",
            "m.hgl:6:48 type/type.not_a_type UNIT-10",
            "m.hgl:7:48 type/type.not_a_type UNIT-10",
            // `C` before `in` is not reported itself.
            "m.hgl:8:47 type/generic.kind_conflict GEN-13",
            "m.hgl:9:59 type/type.not_a_type UNIT-10",
            "m.hgl:10:46 type/type.not_a_type UNIT-10",
            "m.hgl:10:56 type/type.not_a_type UNIT-10",
            "m.hgl:11:67 type/type.not_a_type UNIT-10",
            "m.hgl:12:29 type/type.not_a_type UNIT-10",
            // A literal or a size makes a value of the parameter as well.
            "m.hgl:13:43 type/generic.kind_conflict GEN-13",
            "m.hgl:14:46 type/type.not_a_type UNIT-10",
            "m.hgl:14:51 type/generic.kind_conflict GEN-13",
            "m.hgl:15:42 type/generic.kind_conflict GEN-13",
            "m.hgl:15:57 type/type.not_a_type UNIT-10",
            "m.hgl:16:42 type/generic.kind_conflict GEN-13",
            "m.hgl:16:48 type/type.not_a_type UNIT-10",
            "m.hgl:17:65 type/generic.kind_conflict GEN-13",
            "m.hgl:17:75 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3c, GEN-13a, UNIT-10: what a parameter is compared with is evidence
/// of its own beside a constant's name, in either order, where a literal, a
/// size or a use made a value of it. Where only the constant did, by way of
/// another parameter, the one fault is at the constant.
#[test]
fn a_parameter_beside_a_constant_keeps_its_own_evidence() {
    let checked = module(concat!(
        "const C: i64 = 3\n",
        "const fn a<U, N>(x: Type = U) -> bool requires U == i64 && N == 3 && U == C && U == N => true\n",
        "const fn b<U, N>(x: Type = U) -> bool requires U == i64 && N == 3 && U == N && U == C => true\n",
        "const fn late<U, N>(x: Type = U) -> bool requires U == C && U == N && U == i64 && N == 3 => true\n",
        "const fn far<U, M, N>(x: Type = U) -> bool\n",
        "    requires U == i64 && U == C && U == M && M == C && M == N && N == 3 => true\n",
        "const fn only<U, N>(x: Type = U) -> bool requires U == i64 && N == C && U == C && U == N => true\n",
        "const fn also<U, N>(x: Type = U) -> bool requires U == i64 && N == C && U == N && U == C => true\n",
        "const fn value<X, N>() -> bool requires X == N && N == C => true\n",
        "const fn given() -> bool => value<3, 3>()\n",
        "const fn wrong() -> bool => value<i64, 3>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:48 type/generic.kind_conflict GEN-13",
            "m.hgl:3:75 type/type.not_a_type UNIT-10",
            "m.hgl:3:85 type/generic.kind_conflict GEN-13",
            "m.hgl:4:48 type/generic.kind_conflict GEN-13",
            "m.hgl:4:75 type/generic.kind_conflict GEN-13",
            "m.hgl:4:85 type/type.not_a_type UNIT-10",
            "m.hgl:5:56 type/type.not_a_type UNIT-10",
            "m.hgl:5:71 type/generic.kind_conflict GEN-13",
            "m.hgl:5:83 type/generic.kind_conflict GEN-13",
            // N == 3 reaches U by way of M, which is compared with C too.
            "m.hgl:7:14 type/generic.kind_conflict GEN-13",
            "m.hgl:7:31 type/type.not_a_type UNIT-10",
            "m.hgl:7:51 type/type.not_a_type UNIT-10",
            "m.hgl:7:56 type/generic.kind_conflict GEN-13",
            "m.hgl:7:66 type/generic.kind_conflict GEN-13",
            // Nothing but C makes a value of N or of U.
            "m.hgl:8:68 type/type.not_a_type UNIT-10",
            "m.hgl:8:78 type/type.not_a_type UNIT-10",
            "m.hgl:9:68 type/type.not_a_type UNIT-10",
            "m.hgl:9:88 type/type.not_a_type UNIT-10",
            "m.hgl:12:35 type/generic.argument_kind GEN-14",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13a, UNIT-10: a constant compared with a value is not reported. A
/// type which that value is compared with, in a set that cannot make a type
/// of the value, is then the fault itself, in either order.
#[test]
fn a_constant_that_is_not_reported_leaves_the_conflict_at_the_type() {
    let checked = module(concat!(
        "const C: i64 = 3\n",
        "const fn a<T, N>(v: T) -> bool requires N == C && N in {T, 3} => true\n",
        "const fn b<T, N>(v: T) -> bool requires N in {T, 3} && N == C => true\n",
        "const fn c<T, N>(v: T) -> bool requires C == N && N in {3, T} => true\n",
        "const fn far<T, M, N>(v: T) -> bool requires N in {T, 3} && N == M && M == C => true\n",
        "const fn both<T, N>(v: T) -> bool requires T == C && N == C && N in {T, 3} => true\n",
        "const fn swap<T, N>(v: T) -> bool requires N in {T, 3} && N == C && T == C => true\n",
        "const fn held<U, N>(x: Type = U) -> bool requires U == i64 && N == C && N in {U, 3} => true\n",
        "const fn back<U, N>(x: Type = U) -> bool requires N in {U, 3} && N == C && U == i64 => true\n",
        "const fn all<T, N>(v: T) -> bool requires N == C && N in {T, N} => true\n",
        "const fn sole<T, N>(v: T) -> bool requires N == C && N in {T} => true\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:57 type/generic.kind_conflict GEN-13",
            "m.hgl:4:47 type/generic.kind_conflict GEN-13",
            "m.hgl:5:60 type/generic.kind_conflict GEN-13",
            "m.hgl:6:52 type/generic.kind_conflict GEN-13",
            // T is compared with C itself as well, and is reported there.
            "m.hgl:7:49 type/type.not_a_type UNIT-10",
            "m.hgl:7:70 type/generic.kind_conflict GEN-13",
            "m.hgl:8:50 type/generic.kind_conflict GEN-13",
            "m.hgl:8:74 type/type.not_a_type UNIT-10",
            "m.hgl:9:51 type/generic.kind_conflict GEN-13",
            "m.hgl:10:76 type/generic.kind_conflict GEN-13",
            "m.hgl:11:59 type/generic.kind_conflict GEN-13",
            // `N in {T}` makes a type of N, and so C is reported.
            "m.hgl:12:49 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2, ERR-9: an application with too few or too many arguments supplies
/// no type each time it is read, into a sink that has the report too, and is
/// told once.
#[test]
fn a_rejected_application_supplies_no_type_each_time_it_is_read() {
    for written in ["Box", "Box<i64, i64>"] {
        let text = format!(
            "module m\nstruct Box<T> {{ item: T }}\nconst fn f(x: {written}) -> i64 => 0\n"
        );
        let mut diagnostics = Diagnostics::new();
        let parsed = common::with_core(&mut SourceMap::new(), &text, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        for read in 1..=2 {
            let program = analyse(&parsed, &mut diagnostics);
            let codes: Vec<&str> = (diagnostics.as_slice().iter())
                .map(|report| report.code.as_str())
                .collect();
            assert_eq!(codes, ["generic.argument_count"], "{written}, read {read}");
            let module = program.module("m").expect("the module exists");
            let Detail::Callable(signature) = &module.details[1] else {
                panic!("f is {:?}", module.details[1]);
            };
            let ty = &signature.parameters[0].ty;
            assert_eq!(*ty, Type::Unknown, "{written}, read {read}");
        }
    }
}

/// GEN-10d, GEN-14, ERR-9: an argument that is rejected leaves the kinds of
/// its list unjudged each time the list is read, into a sink that has the
/// report too. A list with no such argument is judged each time.
#[test]
fn a_list_with_a_rejected_argument_is_left_unjudged_each_time_it_is_read() {
    for (written, expected) in [
        ("Two<...Us, str, Box, 2>", "generic.argument_count"),
        (
            "Two<...Us, str, Box<i64, i64>, 2>",
            "generic.argument_count",
        ),
        // The pack of `Row` is judged inside the list of `Two`.
        ("Two<...Us, str, Row<Us>, 2>", "pack.unexpanded"),
        ("Two<...Us, str, Row<...Us>, 2>", "generic.argument_kind"),
    ] {
        let text = format!(
            "module m\nstruct Box<T> {{ item: T }}\nstruct Row<...Ts> {{ n: i64 }}\n\
             struct Two<const a: i64, ...Ts, const b: i64> {{ x: i64 }}\n\
             const fn f<...Us{{0:2}}>(t: {written}) -> i64 => 1\n"
        );
        let mut diagnostics = Diagnostics::new();
        let parsed = common::with_core(&mut SourceMap::new(), &text, &mut diagnostics);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        for read in 1..=2 {
            analyse(&parsed, &mut diagnostics);
            let codes: Vec<&str> = (diagnostics.as_slice().iter())
                .map(|report| report.code.as_str())
                .collect();
            assert_eq!(codes, [expected], "{written}, read {read}");
        }
    }
}
