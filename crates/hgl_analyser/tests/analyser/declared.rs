//! The types a program declares: a struct's parents and fields, the
//! structs that hold themselves, and an enum's numbering. Each test
//! cites its rule.
//!
//! A finding is written `file:line:column category/code rule`; a code
//! local to this compiler has `local:` before it.

use crate::common;

use common::{Checked, body, check, module};
use hgl_analyser::call_inputs::applied_field_default;
use hgl_analyser::hir::{Expr, ExprKind, Stmt, Value};
use hgl_analyser::{Detail, NamedKind, Scalar, Type};

/// No findings.
const NONE: [&str; 0] = [];

/// The message of each finding, in order.
fn messages(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect()
}

/// The members of the enum `name` of module `m` as `member=number`, with
/// `?` for a number that is not known.
fn numbering(checked: &Checked, name: &str) -> Vec<String> {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    let Detail::Enum(read) = &module.details[index] else {
        panic!("{name} is an enum");
    };
    read.members
        .iter()
        .map(|member| match member.value {
            Some(value) => format!("{}={value}", member.name),
            None => format!("{}=?", member.name),
        })
        .collect()
}

// ---- Parents ----

/// TYPE-3: "Only abstract structs may be parents; abstract values are
/// not constructible. Concrete structs are final."
#[test]
fn a_parent_is_an_abstract_struct() {
    let checked = module(concat!(
        "abstract struct Base { id: i64 }\n",
        "struct Quote { bid: f64 }\n",
        "enum Side { buy, sell }\n",
        "native type Handle\n",
        "struct Good : Base { bid: f64 }\n",
        "abstract struct Middle : Base { }\n",
        "struct Leaf : Middle { ask: f64 }\n",
        // The chapter's deliberate rejection: "a concrete struct used as
        // a parent".
        "struct FromConcrete : Quote { }\n",
        "struct FromEnum : Side { }\n",
        "struct FromNative : Handle { }\n",
        "struct FromParameter<T> : T { value: T }\n",
        "struct Two : Base, Quote { }\n",
        // UNIT-10: nothing binds it, and it is not known.
        "struct FromPrelude : Missing { }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:23 type/struct.parent TYPE-3",
            "m.hgl:10:19 type/struct.parent TYPE-3",
            "m.hgl:11:21 type/struct.parent TYPE-3",
            "m.hgl:12:27 type/struct.parent TYPE-3",
            "m.hgl:13:20 type/struct.parent TYPE-3",
            "m.hgl:14:22 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Quote` is a concrete struct and cannot be a parent: only an abstract struct may be",
            "`Side` is an enum and cannot be a parent: only an abstract struct may be",
            "`Handle` is a native type and cannot be a parent: only an abstract struct may be",
            "`T` cannot be a parent: only an abstract struct may be",
            "`Quote` is a concrete struct and cannot be a parent: only an abstract struct may be",
            "nothing binds `Missing` here",
        ]
    );
    assert_eq!(checked.prelude_names("m"), ["Missing"]);
}

/// TYPE-3: "Only abstract structs may be parents, each listed once."
#[test]
fn a_parent_is_listed_once() {
    let checked = module(concat!(
        "abstract struct Base { id: i64 }\n",
        "abstract struct Generic<T> { value: T }\n",
        "struct Twice : Base, Base { }\n",
        // With other arguments it is the same parent still.
        "struct Both : Generic<i64>, Generic<str> { }\n",
        "struct Fine : Base, Generic<i64> { }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:22 type/struct.duplicate_parent TYPE-3",
            "m.hgl:5:29 type/struct.duplicate_parent TYPE-3",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Base` is listed twice among the parents",
            "`Generic` is listed twice among the parents",
        ]
    );
}

/// TYPE-6: "Cycles through inheritance ... are rejected."
#[test]
fn no_struct_inherits_from_itself() {
    let checked = module(concat!(
        "abstract struct A : B { }\n",
        "abstract struct B : A { }\n",
        "abstract struct Own : Own { }\n",
        "abstract struct X : Y { }\n",
        "abstract struct Y : Z { }\n",
        "abstract struct Z : X { }\n",
        // A struct under a cycle is still read.
        "struct Leaf : A { value: i64 }\n",
    ));
    // Once for each group, at the first of its structs.
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:21 type/struct.inheritance_cycle TYPE-6",
            "m.hgl:4:23 type/struct.inheritance_cycle TYPE-6",
            "m.hgl:5:21 type/struct.inheritance_cycle TYPE-6",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`A` and `B` inherit from one another",
            "`Own` is its own parent",
            "`X` and `Y` and `Z` inherit from one another",
        ]
    );
}

// ---- Fields ----

/// TYPE-4: "A typed field introduction fixes its type and optionality.
/// A field is optional when its type is nullable ... An untyped
/// inherited override changes only the construction default of a field
/// a parent has. Required fields may have defaults; optional fields may
/// have non-null defaults."
#[test]
fn a_struct_and_its_parent_agree_on_a_field() {
    let checked = module(concat!(
        "abstract struct Base {\n    id: i64\n    name: str? = null\n    size: i64 = 1\n}\n",
        // Overrides of a parent's defaults, and a field of its own.
        "struct Good : Base {\n    id = 7\n    name = \"x\"\n    extra: f64\n}\n",
        // The same field again is the same field.
        "struct Again : Base { id: i64 }\n",
        "struct Retyped : Base { id: str }\n",
        "struct MadeOptional : Base { id: i64? = null }\n",
        "struct MadeRequired : Base { name: str }\n",
        // An override needs a field to override.
        "struct NoParent { id = 7 }\n",
        "struct NoSuchField : Base { missing = 7 }\n",
        // One name, one member.
        "struct Twice {\n    bid: f64\n    bid: f64\n}\n",
        "struct TwiceOver : Base {\n    id = 1\n    id = 2\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:25 type/field.conflict TYPE-4",
            "m.hgl:14:30 type/field.conflict TYPE-4",
            "m.hgl:15:30 type/field.conflict TYPE-4",
            "m.hgl:16:19 type/field.not_inherited TYPE-4",
            "m.hgl:17:29 type/field.not_inherited TYPE-4",
            "m.hgl:20:5 type/field.duplicate TYPE-4",
            "m.hgl:24:5 type/field.duplicate TYPE-4",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`id` is `str` here and `i64` in `Base`",
            "`id` is `i64?` here and `i64` in `Base`",
            "`name` is `str` here and `str?` in `Base`",
            "`id = ...` overrides the default of a parent's field, and `NoParent` has no field \
             `id` from a parent",
            "`missing = ...` overrides the default of a parent's field, and `NoSuchField` has no \
             field `missing` from a parent",
            "`Twice` has two members named `bid`",
            "`TwiceOver` has two members named `id`",
        ]
    );
}

/// TYPE-4: "A typed field introduction fixes its type", and UNIT-8:
/// "Defaults remain required-constant/cold expressions checked against
/// the expected type." A field's default is a value of the field's
/// type, and `name = value` one of the type the struct has that field
/// with. Each is kept, typed, for the stages after, and each field a
/// struct has says which default a construction that leaves it out
/// takes (TYPE-5: "its own or one a struct below gives it").
#[test]
fn a_fields_default_is_a_value_of_its_type() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "abstract struct Base<T> {\n    id: i64 = 1\n    held: T\n    rate: f64 = 2\n}\n",
        // An integer literal is an `f64` there; `.member` takes the
        // field's type; an override is read against the parent's field,
        // the parent's arguments in place.
        "struct Order : Base<str> {\n    id = 7\n    held = \"none\"\n    side: Side = .buy\n",
        "    note: str? = null\n    size: f64? = 3\n}\n",
        // Of another type than the field's.
        "struct Wrong : Base<str> {\n    id = \"x\"\n    held = 5\n    flag: bool = 1\n}\n",
        // A generic parameter's type is a construction's to say.
        "struct Open<T> { value: T = 1 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:10 type/type.mismatch EXPR-5",
            "m.hgl:17:12 type/type.mismatch EXPR-5",
            "m.hgl:18:18 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this is `str`, and the field `id` is `i64`",
            "this is `i64`, and the field `held` is `str`",
            "this is `i64`, and the field `flag` is `bool`",
        ]
    );
    let module = checked.program.module("m").expect("module m exists");
    let position = |name: &str| {
        module
            .declarations
            .iter()
            .position(|declaration| declaration.name == name)
            .expect("the struct is declared")
    };
    // `Order` writes five fields, each with a default.
    let order = position("Order");
    let types: Vec<String> = module.defaults[order]
        .iter()
        .map(|default| {
            default
                .as_ref()
                .map_or("none".to_string(), |value| value.value.ty.to_string())
        })
        .collect();
    assert_eq!(types, ["i64", "str", "Side", "str?", "f64"]);
    assert!(
        matches!(
            module.defaults[order][4]
                .as_ref()
                .map(|value| &value.value.kind),
            Some(ExprKind::Widen(_))
        ),
        "the `3` of `size: f64? = 3` is widened"
    );
    // `Base` writes three, the second with none.
    let base = position("Base");
    let written: Vec<bool> = module.defaults[base].iter().map(Option::is_some).collect();
    assert_eq!(written, [true, false, true]);
    // What a construction of `Order` takes for each field it has, the
    // parent's first: `Order`'s own for `id` and `held`, and `Base`'s
    // for `rate`.
    let Some(Detail::Struct(read)) = module.details.get(order) else {
        panic!("`Order` is a struct");
    };
    let here = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("module m exists");
    // Each as the field's name, the struct that writes the default and
    // the default's position among that struct's fields.
    let taken: Vec<(&str, usize, usize)> = read
        .members
        .iter()
        .map(|member| {
            let default = member.default.expect("each field has a default");
            assert_eq!(default.module, here);
            (member.name.as_str(), default.declaration, default.field)
        })
        .collect();
    assert_eq!(
        taken,
        [
            ("id", order, 0),
            ("held", order, 1),
            ("rate", base, 2),
            ("side", order, 2),
            ("note", order, 3),
            ("size", order, 4),
        ]
    );
}

/// TYPE-4, TYPE-9, UNIT-8: an `atomic<V>` of a composite stops
/// expansion at the complete ordinary `V`, so its default is a value
/// of that payload, as an `atomic<...>` parameter's default is
/// (#958). The program is the issue's.
#[test]
fn an_atomic_composite_fields_default_is_its_payload() {
    let checked = module(concat!(
        "struct Pair { first: i64\n",
        "        second: i64 }\n",
        "struct Quote { value: atomic<Pair> = \"wrong\" }\n",
        // The payload is what the field takes, and an omitted one keeps
        // accepting `null`.
        "struct Good { value: atomic<Pair> = Pair(first: 1, second: 2) }\n",
        "struct Maybe { value: atomic<Pair>? = null }\n",
        // An empty literal takes its kind from the payload.
        "struct Items { value: atomic<list<i64>> = [] }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:38 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked),
        ["this is `str`, and the field `value` is `Pair`"],
        "{}",
        checked.report
    );
    let module = checked.program.module("m").expect("module m exists");
    let items = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "Items")
        .expect("the struct is declared");
    assert_eq!(
        module.defaults[items][0]
            .as_ref()
            .expect("`Items` writes a default")
            .value
            .ty
            .to_string(),
        "list<i64>",
        "the empty list takes its element type from the payload"
    );
}

/// UNIT-8, TYPE-11, TIME-7: a field's default of a window is the value
/// its constant publishes, as a parameter's is: an arrival, or the
/// delta of one for a window of nullable values.
#[test]
fn a_window_fields_default_is_its_arrival() {
    let checked = module(concat!(
        "struct Arrival { w: rolling_window<i64, 5> = 1 }\n",
        "struct WrongType { w: rolling_window<i64, 5> = \"wrong\" }\n",
        "struct NullArrival { w: rolling_window<i64?, 5> = delta<i64?>() }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:48 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked),
        ["this is `str`, and the field `w` is `i64`"],
        "{}",
        checked.report
    );
}

/// TYPE-4: "A field a struct has from two parents ... has one type and
/// optionality ... a conflict is an error." A parent's
/// generic arguments stand in its fields' types (TYPE-3: "invariant by
/// origin and complete canonical arguments").
#[test]
fn parents_agree_on_a_field() {
    let checked = module(concat!(
        "abstract struct Left { id: i64 }\n",
        "abstract struct Right { id: str }\n",
        "abstract struct Same { id: i64 }\n",
        "abstract struct Optional { id: i64? = null }\n",
        "struct Both : Left, Right { }\n",
        "struct Mixed : Left, Optional { }\n",
        "struct Agree : Left, Same { }\n",
        // One field by two paths is one field.
        "abstract struct Root { id: i64 }\n",
        "abstract struct PathOne : Root { }\n",
        "abstract struct PathTwo : Root { }\n",
        "struct Diamond : PathOne, PathTwo { }\n",
        // Unless the paths give it two types.
        "abstract struct Generic<T> { id: T }\n",
        "abstract struct AsInt : Generic<i64> { }\n",
        "abstract struct AsStr : Generic<str> { }\n",
        "struct Split : AsInt, AsStr { }\n",
        "struct Joined : AsInt, Left { }\n",
        // The argument stands for the parameter.
        "struct Carried<T> : Generic<T> { id: T }\n",
        "struct Fixed : Generic<i64> { id: i64 }\n",
        "struct Wrong : Generic<i64> { id: str }\n",
        "struct Deep : Generic<list<i64, 3>> { id: list<i64, 1 + 2> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:21 type/field.conflict TYPE-4",
            "m.hgl:7:22 type/field.conflict TYPE-4",
            "m.hgl:16:23 type/field.conflict TYPE-4",
            "m.hgl:20:31 type/field.conflict TYPE-4",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Both` has `id` from two parents: `i64` and `str`",
            "`Mixed` has `id` from two parents: `i64` and `i64?`",
            "`Split` has `id` from two parents: `i64` and `str`",
            "`id` is `str` here and `i64` in `Generic`",
        ]
    );
}

/// TYPE-4: "A field is optional when its type is nullable, `T?`, or an
/// `atomic<...>` of a nullable type, `atomic<T?>`, and only an optional
/// field's default may be null."
#[test]
fn only_an_optional_fields_default_is_null() {
    let checked = module(concat!(
        "abstract struct Base {\n    id: i64\n    name: str?\n    last: atomic<str?>\n}\n",
        "struct Good {\n    name: str? = null\n    last: atomic<str?> = null\n    other: str? = \"x\"\n}\n",
        // The chapter's deliberate rejection: "`size: i64 = null`, a
        // null default on a field that is not optional".
        "struct Sized { size: i64 = null }\n",
        "struct Whole { last: atomic<str> = null }\n",
        // Nullable inside the type is not the field's type.
        "struct Inside { items: list<i64?> = null }\n",
        // `(null)` is `null` (EXPR-1).
        "struct Grouped { size: i64 = (null) }\n",
        // `name = null` gives a parent's field its default.
        "struct Kept : Base {\n    name = null\n    last = null\n}\n",
        "struct Emptied : Base { id = null }\n",
        // A parent's argument stands for its parameter.
        "abstract struct Generic<T> { value: T }\n",
        "struct Nullable : Generic<i64?> { value = null }\n",
        "struct Required : Generic<i64> { value = null }\n",
        "struct Open<T> { value: T = null }\n",
        // UNIT-10: nothing binds it, and it is not known.
        "struct Later { value: Missing = null }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:28 type/field.null_default TYPE-4",
            "m.hgl:13:36 type/field.null_default TYPE-4",
            "m.hgl:14:37 type/field.null_default TYPE-4",
            "m.hgl:15:30 type/field.null_default TYPE-4",
            "m.hgl:20:30 type/field.null_default TYPE-4",
            "m.hgl:23:42 type/field.null_default TYPE-4",
            "m.hgl:24:29 type/field.null_default TYPE-4",
            "m.hgl:25:23 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        messages(&checked)[0],
        "`size` is `i64`, which is not optional, and its default is null: an optional field's \
         type is nullable, `T?`, or an `atomic<T?>`"
    );
    assert_eq!(checked.prelude_names("m"), ["Missing"]);
}

/// TYPE-4 compares a field's type as TYPE-11 gives it: "Omitted minimum
/// equals maximum", so a window with its minimum written as its maximum
/// is the parent's window with none written.
#[test]
fn a_field_is_compared_by_what_its_type_means() {
    let checked = module(concat!(
        "abstract struct Base {\n    window: rolling_window<i64, 5>\n    sized: list<f64, 6>\n}\n",
        "struct Same : Base {\n    window: rolling_window<i64, 5, 5>\n    sized: list<f64, 2 * 3>\n}\n",
        "struct Other : Base { window: rolling_window<i64, 5, 2> }\n",
        // A size this pass cannot evaluate is no difference: `N + 1`
        // with 2 for `N` is left for the pass that evaluates constants.
        "abstract struct Grown<const N: i64> { items: list<i64, N + 1> }\n",
        "struct Three : Grown<2> { items: list<i64, 3> }\n",
        // And so is a minimum that a parent's argument makes its
        // maximum.
        "abstract struct Bounded<const N: i64> { window: rolling_window<i64, 5, N> }\n",
        "struct Equal : Bounded<5> { window: rolling_window<i64, 5> }\n",
        "struct Unequal : Bounded<2> { window: rolling_window<i64, 5> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:23 type/field.conflict TYPE-4",
            "m.hgl:15:31 type/field.conflict TYPE-4",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`window` is `rolling_window<i64, 5, 2>` here and `rolling_window<i64, 5>` in \
             `Base`",
            "`window` is `rolling_window<i64, 5>` here and `rolling_window<i64, 5, 2>` in \
             `Bounded`",
        ]
    );
}

/// A chain of parents is as long as the source makes it. The fields of
/// each struct are worked out from its parents' without one call inside
/// another for each link, so the chain's length does not grow the call
/// stack: this one is read on a thread with a small stack. One megabyte
/// is small for the purpose: twenty thousand calls inside one another
/// would need many times that. A quarter of that left no room, in an
/// unoptimised build on Windows, for the frames every analysis has.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_long_chain_of_parents_is_read_on_a_small_stack() {
    const LINKS: usize = 20_000;
    let mut text = String::new();
    // Each parent is declared after the struct that names it.
    for link in 0..LINKS {
        text.push_str(&format!("abstract struct A{link} : A{} {{ }}\n", link + 1));
    }
    text.push_str(&format!("abstract struct A{LINKS} {{ id: i64 }}\n"));
    // The field is there at the near end of the chain.
    text.push_str("struct Near : A0 { id: str }\n");
    // The syntax tree is not shared between threads, so the thread
    // gives back only what is compared.
    let found = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let checked = module(&text);
            (checked.summary(), checked.findings[0].message.clone())
        })
        .expect("the thread starts")
        .join()
        .expect("the analysis does not overflow its stack");
    assert_eq!(
        found.0,
        [format!("m.hgl:{}:20 type/field.conflict TYPE-4", LINKS + 3)]
    );
    assert_eq!(
        found.1,
        format!("`id` is `str` here and `i64` in `A{LINKS}`")
    );
}

/// A chain of generic parents that each give the next `tuple<T, T>`
/// doubles the inherited field's type at every link: forty links would
/// make a type of 2^40 parts. A type that would weigh too much with its
/// arguments in place is not known, and nothing is built for it.
#[test]
fn a_type_that_grows_at_every_parent_is_not_built() {
    let mut text = String::from("abstract struct A0<T> { value: T }\n");
    for link in 1..=40 {
        text.push_str(&format!(
            "abstract struct A{link}<T> : A{}<tuple<T, T>> {{ }}\n",
            link - 1
        ));
    }
    // Near the top the field's type is still small, and still checked.
    text.push_str("struct Near : A1<i64> { value: tuple<i64, str> }\n");
    text.push_str("struct Far : A40<i64> { value: str }\n");
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        ["m.hgl:43:25 type/field.conflict TYPE-4"]
    );
    assert_eq!(
        checked.findings[0].message,
        "`value` is `tuple<i64, str>` here and `tuple<i64, i64>` in `A0`"
    );
}

/// GEN-2: "A type pack is a sequence, not a singular source type." A
/// parent's pack takes the arguments its neighbours leave (GEN-10), and a
/// field whose type names the pack is compared with them in place (TYPE-4).
#[test]
fn a_parents_pack_is_not_one_argument() {
    let checked = module(concat!(
        "struct Row<...Us> { width: i64 }\n",
        "abstract struct Base<T, ...Ts> {\n    first: T\n    rest: Row<...Ts>\n}\n",
        "struct Child : Base<i64, str, f64> {\n    first: i64\n    rest: Row<str, f64>\n}\n",
        "struct Wrong : Base<i64, str> { first: str }\n",
        "struct Other : Base<i64, str> { rest: Row<f64> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:33 type/field.conflict TYPE-4",
            "m.hgl:12:33 type/field.conflict TYPE-4",
        ]
    );
}

/// TYPE-4: "A field a struct has from a generic parent has the type that
/// parent's arguments give it", one after the parent's pack and one that
/// names the pack among them (GEN-10).
#[test]
fn an_inherited_field_takes_its_type_beside_a_parents_pack() {
    let checked = module(concat!(
        "abstract struct Base<...Ts, U> {\n    items: tuple<...Ts>\n    last: U\n}\n",
        "struct Child : Base<i64, str, f64> { }\n",
        "struct Open<V> : Base<i64, str, V> { }\n",
        "const fn made() -> Child => Child(items: (1, \"a\"), last: 1.0)\n",
        "const fn open() -> Open<f64> => Open<f64>(items: (1, \"a\"), last: 1.0)\n",
        "const fn last(c: Child) -> f64 => c.last\n",
        "const fn second(c: Child) -> str => c.items[1]\n",
        "const fn wrong_items() -> Child => Child(items: 5, last: 1.0)\n",
        "const fn wrong_last() -> Child => Child(items: (1, \"a\"), last: \"b\")\n",
        "const fn wrong_read(c: Child) -> f64 => c.items\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:49 type/type.mismatch EXPR-5",
            "m.hgl:13:64 type/type.mismatch EXPR-5",
            "m.hgl:14:41 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "this is `i64`, and the field `items` is `tuple<i64, str>`"
    );
}

/// A constant this pass holds no value for is not compared: `1.0` and
/// `1.00` are one float. And where a struct passes a type pack on to its
/// parent, which parameter each argument is given is not worked out, so
/// the parent's fields that name a parameter are not compared.
#[test]
fn what_is_not_worked_out_is_no_conflict() {
    let checked = module(concat!(
        "struct Box<const N: f64> { value: i64 }\n",
        "abstract struct Floats { item: Box<1.0> }\n",
        "struct Same : Floats { item: Box<1.00> }\n",
        "abstract struct Pair<A, B> {\n    first: A\n    second: B\n}\n",
        "struct Forwarded<...Ts{0}> : Pair<...Ts, i64, str> {\n    first: i64\n    second: str\n}\n",
        "struct Plain : Pair<i64, str> { first: str }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:33 type/field.conflict TYPE-4"]
    );
}

/// GEN-10, GEN-30: a type pack passed on wholly inside the parent's pack is
/// part of what that pack takes, so the parent's fields have their types.
/// One that can reach a parameter beside the pack leaves them not known.
#[test]
fn an_inherited_field_takes_its_type_from_a_pack_passed_on() {
    let checked = module(concat!(
        "abstract struct Base<...Ts, U> {\n    items: tuple<...Ts>\n    last: U\n}\n",
        "struct Child<...Us> : Base<bool, ...Us, f64> { }\n",
        "struct Split<...Us> : Base<...Us> { items: i64 }\n",
        "struct Same<...Us> : Base<...Us, f64> { items: tuple<...Us> }\n",
        "struct Wrong<...Us> : Base<...Us, f64> { items: i64 }\n",
        "const fn made() -> Child<str> => Child<str>(items: (true, \"a\"), last: 1.0)\n",
        "const fn wrong_items() -> Child<str> => Child<str>(items: 5, last: 1.0)\n",
        "const fn wrong_last(c: Child<str>) -> str => c.last\n",
        "abstract struct Lists<...Ts> { lists: tuple<...list<Ts>> }\n",
        "struct Passed<...Us> : Lists<...Us> { }\n",
        "const fn wrong_list(p: Passed<i64, str>) -> i64 => p.lists\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:42 type/field.conflict TYPE-4",
            "m.hgl:11:59 type/type.mismatch EXPR-5",
            "m.hgl:12:46 type/type.mismatch EXPR-5",
            "m.hgl:15:52 type/type.mismatch EXPR-5",
        ]
    );
    let messages: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect();
    assert_eq!(
        messages[1],
        "this is `i64`, and the field `items` is `tuple<bool, str>`"
    );
    assert_eq!(
        messages[3],
        "this is `tuple<list<i64>, list<str>>`, and the function's result is `i64`"
    );
}

/// TYPE-4, GEN-10, GEN-17 and GEN-30: inherited positions refer to the
/// expanded sequence, including patterns and positions from either end.
#[test]
fn inherited_indexed_fields_follow_the_expanded_pack() {
    let definitions = concat!(
        "const SECOND: i64 = 1\n",
        "const PENULTIMATE: i64 = -2\n",
        "abstract struct First<...Ts> { value: Ts[SECOND] }\n",
        "abstract struct Last<...Ts> { value: Ts[PENULTIMATE] }\n",
        "struct Child<...Us> : First<...Us, str> {}\n",
        "struct Pattern<...Us> : Last<i64, ...list<Us>, str> {}\n",
    );
    let accepted = module(&format!(
        "{definitions}\
         const fn long() -> Child<i64, bool> => Child<i64, bool>(value: true)\n\
         const fn short() -> Child<i64> => Child<i64>(value: \"tail\")\n\
         const fn pattern(p: Pattern<i64, bool>) -> list<bool> => p.value\n\
         const fn empty(p: Pattern) -> i64 => p.value\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

    let rejected = module(&format!(
        "{definitions}const fn wrong() -> Child<i64, bool> => Child<i64, bool>(value: \"tail\")\n"
    ));
    assert_eq!(
        rejected
            .judging()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["type/type.mismatch"],
        "{}",
        rejected.report
    );
}

/// TYPE-4 and GEN-17: the shared member slot must agree with both
/// parents after the child's forwarded pack has been expanded.
#[test]
fn inherited_indexed_fields_must_agree_at_the_application() {
    let definitions = concat!(
        "const SECOND: i64 = 1\n",
        "abstract struct Base<...Ts> { value: Ts[SECOND] }\n",
        "abstract struct Other { value: bool }\n",
        "struct Child<...Us> : Base<...Us, str>, Other {}\n",
    );
    let accepted = module(&format!(
        "{definitions}const fn make() -> Child<i64, bool> => Child<i64, bool>(value: true)\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    for (use_site, code) in [
        (
            "const fn broken() -> Child<i64, i64> => Child<i64, i64>(value: true)\n",
            "type/field.conflict",
        ),
        (
            "const fn broken(c: Child<i64, i64>) -> bool => c.value\n",
            "type/field.conflict",
        ),
        (
            "const fn broken() -> Child => Child(value: true)\n",
            "type/pack.name",
        ),
    ] {
        let rejected = module(&format!("{definitions}{use_site}"));
        assert!(
            rejected.judging().any(|finding| finding.code == code),
            "{}",
            rejected.report
        );
    }
}

/// GEN-17a, GEN-17b, GEN-10: an application whose pack has no entry for an
/// indexed field rejects, written directly, constructed, nested, inherited or
/// after a pack is passed on. A length still open waits (#3924).
#[test]
fn an_application_supplies_the_member_of_each_indexed_field() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
const LAST: i64 = -2
struct Pick<...Ts> { value: Ts[SECOND] }
struct Back<...Ts> { value: list<Ts[LAST]> }
struct At<const k: i64, ...Ts> { value: Ts[k] }
struct Wrap<...Us> { inner: Pick<...Us> }
struct Longer<...Us> { inner: Pick<i64, ...Us> }
abstract struct Base<...Ts> { value: Ts[SECOND] }
struct Child<...Us> : Base<...Us> {}
const fn direct(p: Pick<i64>) {} #! type/pack.name GEN-17
const fn back(p: Back<i64>) {} #! type/pack.name GEN-17
const fn keyed(p: At<1, i64>) {} #! type/pack.name GEN-17
const fn nested(p: list<tuple<i64, Pick<i64>>>) {} #! type/pack.name GEN-17
const fn forwarded(p: Wrap<i64>) {} #! type/pack.name GEN-17
const fn inherited(p: Child<i64>) {} #! type/pack.name GEN-17
struct Holder { inner: Pick<i64> } #! type/pack.name GEN-17
const fn two(p: Pick<i64, str>, b: Back<i64, str>, a: At<1, i64, str>) -> str => p.value
const fn two_forwarded(w: Wrap<i64, str>, l: Longer<str>, c: Child<i64, str>) -> str => w.inner.value
const fn open<...Us>(p: Pick<...Us>, w: Wrap<i64, ...Us>) {}
const fn make() -> Pick<i64, str> => Pick<i64, str>(value: "a")
"#,
    )]);
}

/// GEN-7, GEN-17a, GEN-17b: a function that passes its pack on to a struct
/// is checked at the call that gives the pack its length (#3924).
#[test]
fn a_call_supplies_the_member_of_a_forwarded_indexed_field() {
    let definitions = concat!(
        "const SECOND: i64 = 1\n",
        "struct Pick<...Ts> { value: Ts[SECOND] }\n",
        "const fn hold<...Us>(items: ...Us) { let held: Pick<...Us>? = null }\n",
    );
    for (call, expected) in [("hold(1)", &["type/pack.name"][..]), ("hold(1, true)", &[])] {
        let checked = module(&format!("{definitions}const fn call() {{ {call} }}\n"));
        let codes: Vec<_> = (checked.judging())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, expected, "{call}\n{}", checked.report);
    }
}

/// GEN-17a, TYPE-6, GEN-7j, ERR-9: a missing member is told once where the
/// struct holds itself or is constructed, and not for an arm that the pack's
/// keys leave out (#3924).
#[test]
fn a_missing_indexed_member_is_told_once_where_it_is_selected() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Pick<...Ts> { value: Ts[SECOND] }
struct Ring<...Ts> { value: Ts[SECOND]
    next: atomic<Ring<...Ts>?> = null }
abstract struct Left<...Ts> { value: Ts[SECOND] }
abstract struct Right { value: bool }
struct Both<...Us> : Left<...Us>, Right {}
const fn guarded<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) {
        let held: Pick<...Us>? = null
        return 1
    }
    return 0
}
const fn ring(r: Ring<i64>) {} #! type/pack.name GEN-17
const fn ring_two(r: Ring<i64, str>) {}
const fn both(b: Both<i64>) {} #! type/pack.name GEN-17
const fn short() -> i64 => guarded(1)
const fn long() -> i64 => guarded(1, "a")
"#,
    )]);
    let checked = module(concat!(
        "const SECOND: i64 = 1\n",
        "struct Pick<...Ts> { value: Ts[SECOND] }\n",
        "const fn made() { let p = Pick<i64>(value: 1) }\n",
    ));
    let missing = checked
        .findings
        .iter()
        .filter(|f| f.code == "type/pack.name");
    assert_eq!(missing.count(), 1, "{}", checked.report);
}

/// CTRL-16, GEN-7j, GEN-17: an arm of `if key in arg_keys(Us)` that the call's
/// pack does not select applies no struct there, in either arm, nested, in a
/// loop's pass and through another function. The selected one does (#3924).
#[test]
fn an_arm_that_the_pack_does_not_select_applies_no_struct() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
const THIRD: i64 = 2
struct Pick<...Ts> { value: Ts[SECOND] }
struct Third<...Ts> { value: Ts[THIRD] }
const fn hold<...Us>(items: ...Us) -> i64 {
    let held: Pick<...Us>? = null
    return 1
}
const fn through<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { return hold(...items) }
    return 0
}
const fn otherwise<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { return 0 } else {
        let held: Pick<...Us>? = null
        return 1
    }
}
const fn nested<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) {
        if THIRD in arg_keys(Us) { let held: Third<...Us>? = null }
        let held: Pick<...Us>? = null
    }
    return 0
}
const fn too_far<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { let held: Third<...Us>? = null }
    return 0
}
const fn passes<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if k == SECOND { let held: Pick<...Us>? = null } else { let n = 1 }
    }
    return 0
}
const fn passes_first<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if k != SECOND { let held: Pick<...Us>? = null }
    }
    return 0
}
const fn a() -> i64 => through(1)
const fn b() -> i64 => through(1, "a")
const fn c() -> i64 => otherwise(1) #! type/pack.name GEN-17
const fn d() -> i64 => otherwise(1, "a")
const fn e() -> i64 => nested(1)
const fn f() -> i64 => nested(1, "a")
const fn g() -> i64 => nested(1, "a", true)
const fn h() -> i64 => too_far(1)
const fn i() -> i64 => too_far(1, "a") #! type/pack.name GEN-17
const fn j() -> i64 => passes(1)
const fn k() -> i64 => passes(1, "a")
const fn l() -> i64 => passes_first(1) #! type/pack.name GEN-17
const fn m() -> i64 => passes_first(1, "a")
const fn o() -> i64 => passes() + passes_first()
"#,
    )]);
}

/// CTRL-16, GEN-7a, GEN-7j: a struct applied with written types waits for the
/// instance where a key of the pack decides its arm or its loop's passes. One
/// that the declaration composes rejects there (#3924).
#[test]
fn a_written_application_waits_for_the_arm_that_holds_it() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Point { x: i64 }
const POINT: Point = Point(x: 1)
struct Pick<...Ts> { value: Ts[SECOND] }
const fn guarded<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { let held: Pick<i64>? = null }
    return 0
}
const fn otherwise<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { return 1 } else { let held: Pick<i64>? = null }
    return 0
}
const fn uncalled<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) { let held: Pick<i64>? = null }
    return 0
}
const fn every<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) { let held: Pick<i64>? = null }
    return 0
}
const fn open<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) { let held: Pick<...Us>? = null }
    return 0
}
const fn count<const N: i64, ...Us>(items: ...Us) -> i64 {
    for i in 0..<N { let held: Pick<i64>? = null }
    for i in 0..<N { let held: Pick<...Us>? = null }
    for i in 0..<0 { let held: Pick<i64>? = null }
    return 0
}
const fn always<...Us>(items: ...Us) -> i64 {
    let held: Pick<i64>? = null #! type/pack.name GEN-17
    return 0
}
const fn fields() -> i64 {
    for name in POINT {
        if name == "y" { let held: Pick<i64>? = null }
    }
    return 0
}
const fn field() -> i64 {
    for name in POINT {
        if name == "x" { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    }
    return 0
}
const fn a() -> i64 => guarded(1)
const fn b() -> i64 => guarded(1, "a") #! type/pack.name GEN-17
const fn c() -> i64 => otherwise(1) #! type/pack.name GEN-17
const fn d() -> i64 => otherwise(1, "a")
const fn e() -> i64 => every() + open()
const fn f() -> i64 => every(1) #! type/pack.name GEN-17
const fn g() -> i64 => open(1) #! type/pack.name GEN-17
const fn h() -> i64 => open(1, "a")
const fn i() -> i64 => count<0>(1)
"#,
    )]);
}

/// CTRL-16, GEN-8c: in a graph the number of a constant range selects the arm
/// of each pass, and a struct in an arm that no number selects is not applied
/// (#3924).
#[test]
fn a_graphs_range_applies_only_the_arms_its_numbers_select() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Pick<...Ts> { value: Ts[SECOND] }
fn past(x: i64) -> i64 {
    for i in 0..<2 {
        if i == 5 { let held: Pick<i64>? = null }
    }
    return x
}
fn within(x: i64) -> i64 {
    for i in 0..<2 {
        if i == 1 { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    }
    return x
}
fn sized<const N: i64>(x: i64) -> i64 {
    for i in 0..<N {
        if i == 1 { let held: Pick<i64>? = null }
    }
    return x
}
fn short(x: i64) -> i64 => sized<1>(x)
fn long(x: i64) -> i64 => sized<2>(x) #! type/pack.name GEN-17
"#,
    )]);
}

/// CTRL-16, GEN-7j: a branch that a test of a type selects applies only what
/// the arms and the loops inside it compose, in the pass that selects it
/// (#3924).
#[test]
fn a_selected_type_branch_applies_only_the_arms_inside_it() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const ZERO: i64 = 0
const SECOND: i64 = 1
struct Pick<...Ts> { value: Ts[SECOND] }
struct At<const k: i64, ...Ts> { value: Ts[k] }
const fn outer<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        if SECOND in arg_keys(Us) { let held: Pick<...Us>? = null } else { let n = 1 }
        for k in arg_keys(Us) { let held: Pick<...Us, i64>? = null }
    }
    return 0
}
const fn wrong<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        if SECOND in arg_keys(Us) { let n = 1 } else { let held: Pick<...Us>? = null }
    }
    return 0
}
const fn paired<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if Us[k] is i64 {
            if k != ZERO { let held: At<k, bool, ...Us>? = null }
            if k == ZERO { let held: At<1, ...Us>? = null }
        }
    }
    return 0
}
const fn next<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if Us[k] is i64 {
            if k != SECOND { let held: At<k + 1, ...Us>? = null }
        }
    }
    return 0
}
const fn a() -> i64 => outer(1, true)
const fn b() -> i64 => outer(1, true, "a")
const fn c() -> i64 => outer("a", true)
const fn d() -> i64 => outer(1)
const fn e() -> i64 => wrong(1, true) #! type/pack.name GEN-17
const fn f() -> i64 => wrong(1, true, "a")
const fn g() -> i64 => paired("a", 1)
const fn h() -> i64 => paired(1, 2)
const fn i() -> i64 => paired(1) #! type/pack.name GEN-17
const fn j() -> i64 => next(1, 2)
const fn l() -> i64 => next(1) #! type/pack.name GEN-17
const fn m1() -> i64 => next("a", 1)
const fn o() -> i64 => next(1, "a")
const fn looped<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if Us[k] is i64 {
            for j in arg_keys(Us) {
                if j != k { let held: At<k + 1, ...Us>? = null }
            }
        }
    }
    return 0
}
const fn p() -> i64 => looped(1)
const fn q() -> i64 => looped("a", 1) #! type/pack.name GEN-17
const fn r() -> i64 => looped(1, "a")
"#,
    )]);
}

/// CTRL-16, GEN-4a: a comparison that the program adds is its own code, so both
/// arms apply their structs, as the body reader checks both (#3924).
#[test]
fn a_comparison_of_the_programs_own_leaves_out_no_struct() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Pick<...Ts> { value: Ts[SECOND] }
impl const fn lt_(lhs: i64, rhs: i64) -> bool => true
fn guard(x: i64) -> i64 {
    for i in 0..<1 {
        if i < 1 { let a = 1 } else { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    }
    return x
}
fn core(x: i64) -> i64 {
    for i in 0..<1 {
        if i == 0 { let a = 1 } else { let held: Pick<i64>? = null }
    }
    return x
}
fn around(x: i64) -> i64 {
    for i in 0..<1 {
        if i < 0 {
            if i == 0 { let held: Pick<i64>? = null } #! type/pack.name GEN-17
        }
    }
    return x
}
fn given(const n: i64, x: i64) -> i64 {
    for i in 0..<n {
        if i == 5 { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    }
    return x
}
fn gives(x: i64) -> i64 => given(1, x)
"#,
    )]);
}

/// CTRL-15, GEN-7a, GEN-7j: a list whose size names a parameter has its passes
/// in each instance, and size 0 has none (#3924).
#[test]
fn a_list_of_a_parameters_size_applies_a_struct_where_it_has_a_pass() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Pick<...Ts> { value: Ts[SECOND] }
const fn sized<const N: i64>(xs: list<i64, N>) -> i64 {
    for x in xs { let held: Pick<i64>? = null }
    return 0
}
const fn more<const N: i64>(xs: list<i64, N>) -> i64 {
    for x in xs { let held: Pick<i64>? = null }
    return 0
}
const fn uncalled<const N: i64>(xs: list<i64, N>) -> i64 {
    for x in xs { let held: Pick<i64>? = null }
    return 0
}
const fn open(xs: list<i64>) -> i64 {
    for x in xs { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    return 0
}
const fn two(xs: list<i64, 2>) -> i64 {
    for x in xs { let held: Pick<i64>? = null } #! type/pack.name GEN-17
    return 0
}
const fn zero(xs: list<i64, 0>) -> i64 {
    for x in xs { let held: Pick<i64>? = null }
    return 0
}
const fn none(xs: list<i64, 0>) -> i64 => sized<0>(xs)
const fn some(xs: list<i64, 2>) -> i64 => more<2>(xs) #! type/pack.name GEN-17
"#,
    )]);
}

/// GEN-7, GEN-10 and GEN-17: a generic result fit depending on an indexed
/// field is checked at each making call with the expanded struct arguments.
#[test]
fn a_forwarded_indexed_field_is_checked_again_at_the_call() {
    let definitions = concat!(
        "struct Pick<const k: i64, ...Ts> { value: Ts[k] }\n",
        "const fn read_forwarded_pick<...Us>(p: Pick<1, ...Us, str>) -> str => p.value\n",
    );
    let accepted = module(&format!(
        "{definitions}export const fn okay() -> str => read_forwarded_pick<i64>(Pick<1, i64, str>(value: \"tail\"))\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

    let rejected = module(&format!(
        "{definitions}export const fn wrong() -> str => read_forwarded_pick<i64, bool>(Pick<1, i64, bool, str>(value: true))\n"
    ));
    assert!(rejected.rejected, "{}", rejected.report);
}

/// TYPE-4: a field is compared with each parent's field of its name. One
/// whose type is not known hides no conflict with another.
#[test]
fn a_field_is_compared_with_every_parents() {
    let checked = module(concat!(
        "abstract struct Open { value: Missing }\n",
        "abstract struct Known { value: i64 }\n",
        "struct Child : Open, Known { value: str }\n",
        "struct Fine : Open, Known { value: i64 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // UNIT-10: nothing binds `Missing`.
            "m.hgl:2:31 name/name.unknown UNIT-10",
            "m.hgl:4:30 type/field.conflict TYPE-4",
        ]
    );
    assert_eq!(
        checked.findings[1].message,
        "`value` is `str` here and `i64` in `Known`"
    );
}

/// ERR-9: "Do not demand cascaded diagnostics after an earlier error
/// prevents checking." A part of a field's type that is not known is no
/// difference from a parent's; what is known beside it still is.
#[test]
fn an_unknown_part_of_a_type_is_no_conflict() {
    let checked = module(concat!(
        "const fn helper() -> i64 => 1\n",
        "abstract struct Base {\n    items: list<helper>\n    pair: tuple<helper, i64>\n}\n",
        "struct Child : Base {\n    items: list<i64>\n    pair: tuple<str, i64>\n}\n",
        "struct Other : Base { pair: tuple<str, str> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:17 type/type.not_a_type UNIT-10",
            "m.hgl:5:17 type/type.not_a_type UNIT-10",
            "m.hgl:11:23 type/field.conflict TYPE-4",
        ]
    );
    assert_eq!(
        checked.findings[2].message,
        "`pair` is `tuple<str, str>` here and `tuple<_, i64>` in `Base`"
    );
}

// ---- Structs that hold themselves ----

/// TYPE-6: "So that the recursion can end, a recursive field is
/// optional (TYPE-4), `Node?` or `atomic<Node?>` ... Cycles through
/// inheritance are rejected, and so are cycles through collection
/// elements outside an `atomic<...>`. Cross-module references to
/// non-recursive public structs remain admitted."
#[test]
fn a_struct_holds_itself_through_an_optional_atomic_field() {
    let checked = module(concat!(
        "struct Node {\n    value: i64\n    next: atomic<Node?> = null\n}\n",
        "struct Ping { pong: atomic<Pong?> = null }\n",
        "struct Pong { ping: atomic<Ping?> = null }\n",
        "struct Boxed<T> { value: T }\n",
        "struct Wrapped { inner: atomic<tuple<Boxed<Wrapped>, i64>?> = null }\n",
        // Structs that hold others and not themselves.
        "struct Uses {\n    node: Node\n    nodes: list<Node>\n    boxed: Boxed<Node>\n}\n",
        // Directly, through a collection, through another struct.
        "struct Direct { inner: Direct }\n",
        "struct Tree { children: list<Tree> }\n",
        "struct Keyed { children: dict<str, Keyed>? = null }\n",
        "struct InBox { inner: Boxed<InBox> }\n",
        // A collection inside the `atomic<...>` is part of one
        // snapshot.
        "struct Forest { trees: atomic<list<Forest>?> = null }\n",
        "struct Index { entries: atomic<dict<str, Boxed<Index>>?> = null }\n",
        "struct Recent { last: atomic<set<Recent>?> = null }\n",
        // An atomic field that is not optional: what it holds is not
        // nullable.
        "struct Required { next: atomic<Required> }\n",
        "struct Filled { next: atomic<Filled> = make() }\n",
        // One edge of a pair that is not atomic.
        "struct Left { right: Right }\n",
        "struct Right { left: atomic<Left?> = null }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:17 type/field.recursive TYPE-6",
            "m.hgl:16:15 type/field.recursive TYPE-6",
            "m.hgl:17:16 type/field.recursive TYPE-6",
            "m.hgl:18:16 type/field.recursive TYPE-6",
            "m.hgl:22:19 type/field.recursive TYPE-6",
            "m.hgl:23:17 type/field.recursive TYPE-6",
            "m.hgl:23:40 name/name.unknown UNIT-10",
            "m.hgl:24:15 type/field.recursive TYPE-6",
        ]
    );
    let recursive = "a recursive field is optional, its type nullable or an `atomic<...>` of a nullable type, or holds its struct only as elements of a collection that may be empty";
    let collection = "through the elements of a collection outside an `atomic<...>`";
    assert_eq!(
        messages(&checked),
        [
            format!("`inner` makes `Direct` hold itself: {recursive}"),
            format!("`children` makes `Tree` hold itself {collection}"),
            format!("`children` makes `Keyed` hold itself {collection}"),
            format!("`inner` makes `InBox` hold itself: {recursive}"),
            format!("`next` makes `Required` hold itself: {recursive}"),
            format!("`next` makes `Filled` hold itself: {recursive}"),
            // UNIT-10: the default is a call of a name nothing binds.
            "nothing binds `make` here".to_string(),
            format!("`right` makes `Left` hold itself: {recursive}"),
        ]
    );
}

/// TYPE-4: a field that reaches a struct by two paths is one field,
/// however many paths there are. Each of these structs inherits from
/// the two before it, so the first one's field reaches the last by 2^60
/// paths; the fields of each are worked out once.
#[test]
fn a_ladder_of_diamonds_is_read_in_step() {
    let mut text = String::from("abstract struct Root { id: i64 }\n");
    text.push_str("abstract struct A0 : Root { }\nabstract struct B0 : Root { }\n");
    for level in 1..=60 {
        let before = level - 1;
        text.push_str(&format!(
            "abstract struct A{level} : A{before}, B{before} {{ }}\n\
             abstract struct B{level} : A{before}, B{before} {{ }}\n"
        ));
    }
    // The field is there at the end of the ladder: this is its type.
    text.push_str("struct Good : A60, B60 { id: i64 }\n");
    text.push_str("struct Bad : A60, B60 { id: str }\n");
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        ["m.hgl:126:25 type/field.conflict TYPE-4"]
    );
    assert_eq!(
        checked.findings[0].message,
        "`id` is `str` here and `i64` in `Root`"
    );
}

/// TYPE-6: a struct holds what the fields it has from a parent hold,
/// with the arguments it gives the parent in place of the parent's
/// parameters. The fault is then in those arguments, and is reported
/// where the struct names the parent.
#[test]
fn a_struct_holds_itself_through_what_it_gives_a_parent() {
    let checked = module(concat!(
        "abstract struct Base<T> { next: T }\n",
        "abstract struct Link<T> { next: atomic<T?> = null }\n",
        "abstract struct Items<T> { all: list<T> }\n",
        "struct Child : Base<Child> { }\n",
        "struct Good : Link<Good> { }\n",
        "struct Bag : Items<Bag> { }\n",
        "struct Other : Base<i64> { }\n",
        "struct Apart : Base<Good> { }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:16 type/field.recursive TYPE-6",
            "m.hgl:7:14 type/field.recursive TYPE-6",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`Child` holds itself through `next`, a field of `Base`: a recursive field is optional, its type nullable or an `atomic<...>` of a nullable type, or holds its struct only as elements of a collection that may be empty",
            "`Bag` holds itself through `all`, a field of `Items` through the elements of a \
             collection outside an `atomic<...>`",
        ]
    );
}

/// TYPE-6: a generic struct holds what its fields hold once its
/// arguments stand for its parameters, so a collection among those
/// fields is a collection on the path. Inside an `atomic<...>` field it
/// is part of one snapshot and admitted; outside one it is a cycle
/// through collection elements.
#[test]
fn a_generic_structs_fields_are_followed_with_its_arguments() {
    let checked = module(concat!(
        "struct Boxed<T> { value: T }\n",
        "struct Listed<T> { values: list<T> }\n",
        "struct Outer<T> { inner: Boxed<T> }\n",
        "struct Plain { next: atomic<Boxed<Plain>?> = null }\n",
        "struct Chain { next: atomic<Listed<Chain>?> = null }\n",
        "struct Deep { next: atomic<Outer<Listed<Deep>>?> = null }\n",
        // No `atomic<...>` round the path: a list two structs down.
        "struct Loose { items: Outer<Listed<Loose>> }\n",
        "struct Direct { inner: Boxed<Direct> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:16 type/field.recursive TYPE-6",
            "m.hgl:9:17 type/field.recursive TYPE-6",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`items` makes `Loose` hold itself through the elements of a collection outside an \
             `atomic<...>`",
            "`inner` makes `Direct` hold itself: a recursive field is optional, its type nullable or an `atomic<...>` of a nullable type, or holds its struct only as elements of a collection that may be empty",
        ]
    );
}

/// TYPE-6: "Such a field gives a struct of its cycle each generic
/// parameter whole, `Node<T>`, and no type built from one,
/// `Node<list<T>>`."
#[test]
fn a_recursive_field_passes_each_parameter_on_whole() {
    let checked = module(concat!(
        "struct Node<T> {\n    next: atomic<Node<T>?> = null\n    value: T\n}\n",
        "struct Fixed<T> {\n    next: atomic<Fixed<i64>?> = null\n    value: T\n}\n",
        "struct Swap<A, B> {\n    other: atomic<Swap<B, A>?> = null\n    first: A\n    second: B\n}\n",
        // A new type at every step.
        "struct Grow<T> {\n    next: atomic<Grow<list<T>>?> = null\n    value: T\n}\n",
        // Through another struct of the cycle.
        "struct Ping<T> {\n    pong: atomic<Pong<tuple<T, T>>?> = null\n    value: T\n}\n",
        "struct Pong<U> {\n    ping: atomic<Ping<U>?> = null\n    value: U\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:5 type/field.recursive TYPE-6",
            "m.hgl:20:5 type/field.recursive TYPE-6",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`next` makes `Grow` hold itself: `Grow<list<T>>` is given a type built from a \
             generic parameter, a new type at every step",
            "`pong` makes `Ping` hold itself: `Pong<tuple<T, T>>` is given a type built from a \
             generic parameter, a new type at every step",
        ]
    );
}

/// TYPE-6: "Such a field gives a struct of its cycle each generic
/// parameter whole ... and no type built from one." A constant
/// parameter is one too: `Link<N>` passes `N` on whole and is the
/// control; `Link<N + 1>` is built from it and names a new type at
/// every step, so type formation rejects it (#959). The probes are the
/// issue's, kept as fixtures.
#[test]
fn a_recursive_field_rejects_a_computed_constant_argument() {
    let built = check(&[(
        "audit.recursive_built_const.hgl",
        include_str!("fixtures/audit.recursive_built_const.hgl"),
    )]);
    assert_eq!(
        built.summary(),
        ["audit.recursive_built_const.hgl:2:29 type/field.recursive TYPE-6"]
    );
    assert_eq!(
        messages(&built),
        [
            "`tail` makes `Link` hold itself: `Link<N + 1>` is given a type built from a \
             generic parameter, a new type at every step",
        ]
    );

    let control = check(&[(
        "audit.recursive_plain_control.hgl",
        include_str!("fixtures/audit.recursive_plain_control.hgl"),
    )]);
    assert_eq!(control.summary(), NONE);

    // The same through a parent: a struct whose parent declares the
    // field passing its parameter on whole is rejected where the
    // arguments it gives the parent are built from one of its own.
    let inherited = module(concat!(
        "abstract struct Base<const M: i64> { next: Base<M>? = null }\n",
        "struct Built<const N: i64> : Base<N + 1> { }\n",
        "struct Plain : Base<2 + 3> { }\n",
        "struct Whole<const N: i64> : Base<N> { }\n",
    ));
    assert_eq!(
        inherited.summary(),
        ["m.hgl:2:38 type/field.recursive TYPE-6"]
    );
    assert_eq!(
        messages(&inherited),
        [
            "`next` makes `Built` hold itself: `Base<N + 1>` is given a type built from a \
             generic parameter, a new type at every step",
        ]
    );
}

/// TYPE-6: "A field whose type is an abstract struct holds every struct
/// that inherits from it."
#[test]
fn a_field_of_an_abstract_type_holds_each_descendant() {
    let checked = module(concat!(
        "abstract struct Shape { }\n",
        "struct Circle : Shape { radius: f64 }\n",
        // Holds a struct that cannot hold it back.
        "struct Ring : Shape { inner: Circle }\n",
        // A `Shape` may be a `Group`.
        "struct Group : Shape { first: Shape }\n",
        "struct Bunch : Shape { members: atomic<list<Shape>?> = null }\n",
        // Through a struct outside the family.
        "struct Frame { shape: Shape }\n",
        "struct Framed : Shape { frame: Frame }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:24 type/field.recursive TYPE-6",
            "m.hgl:7:16 type/field.recursive TYPE-6",
            "m.hgl:8:25 type/field.recursive TYPE-6",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "`first` makes `Group` hold itself: a recursive field is optional, its type nullable or \
         an `atomic<...>` of a nullable type, or holds its struct only as elements of a \
         collection that may be empty"
    );
}

/// TYPE-6: a struct that inherits from `Base<i64>` is a `Base<i64>` and
/// no `Base<str>`, so a field of type `Base<str>` does not hold it. One
/// that gives its parent a parameter of its own may be any application
/// that parameter can stand for.
#[test]
fn a_descendant_is_held_by_the_application_it_inherits_from() {
    let checked = module(concat!(
        "abstract struct Base<T> { value: T }\n",
        "struct Other : Base<i64> { other: Base<str> }\n",
        "struct Same : Base<i64> { same: Base<i64> }\n",
        "struct Open<U> : Base<U> { open: Base<str> }\n",
        "abstract struct Sized<const N: i64> { width: i64 }\n",
        "struct Three : Sized<3> { four: Sized<4> }\n",
        "struct Again : Sized<3> { three: Sized<1 + 2> }\n",
        // Through a parent between: what `Mid` is given is what it
        // gives `Base`.
        "abstract struct Mid<U> : Base<U> { }\n",
        "struct Far : Mid<i64> { far: Base<str> }\n",
        "struct Near : Mid<i64> { near: Base<i64> }\n",
        // A parameter inside a type is matched there.
        "struct Listed<U> : Base<list<U>> { other: Base<str> }\n",
        "struct Inner<U> : Base<list<U>> { inner: Base<list<str>> }\n",
        // A parameter written twice stands for one thing.
        "abstract struct Pair<A, B> { both: tuple<A, B> }\n",
        "struct Twin<U> : Pair<U, U> { other: Pair<i64, str> }\n",
        "struct Both<U> : Pair<U, U> { same: Pair<i64, i64> }\n",
        // What a parent between is given is worked out from it.
        "abstract struct Rows<U> : Base<list<U>> { }\n",
        "struct Apart : Rows<i64> { apart: Base<list<str>> }\n",
        "struct Close : Rows<i64> { close: Base<list<i64>> }\n",
        // TYPE-11: "Omitted minimum equals maximum."
        "struct Windowed : Base<rolling_window<i64, 5, 2>> { next: Base<rolling_window<i64, 5>> }\n",
        "struct Whole : Base<rolling_window<i64, 5>> { whole: Base<rolling_window<i64, 5, 5>> }\n",
        // LEX-20: a float is the number it denotes, however written.
        "struct Mark<const N: f64> { width: i64 }\n",
        "struct Marker : Base<Mark<1.0>> { marked: Base<Mark<1.00>> }\n",
        "struct Unmarked : Base<Mark<1.0>> { other: Base<Mark<2.0>> }\n",
        // LEX-2: and a string is its contents.
        "struct Named<const S: str> { width: i64 }\n",
        "struct Spelt : Base<Named<\"A\">> { spelt: Base<Named<\"\\u{41}\">> }\n",
        "struct Unspelt : Base<Named<\"A\">> { other: Base<Named<\"B\">> }\n",
        // GEN-10: a pack passed on stands for the arguments between
        // those before it and those after, as many as it admits.
        "struct Row<...Ts> { width: i64 }\n",
        "struct Packed<...Us> : Base<Row<...Us, i64>> { packed: Base<Row<str, f64, i64>> }\n",
        "struct Ended<...Us> : Base<Row<...Us, i64>> { other: Base<Row<str, f64>> }\n",
        "struct Counted<...Us{2}> : Base<Row<...Us>> { other: Base<Row<str>> }\n",
        "abstract struct Wide<...Ts> { width: i64 }\n",
        "struct Two<...Us{2}> : Wide<...Us> { two: Wide<i64, str> }\n",
        "struct Triple<...Us{2}> : Wide<...Us> { other: Wide<i64, str, f64> }\n",
        // EXPR-1: parentheses select grouping, and a literal is the
        // same inside them.
        "struct Flag<const B: bool> { width: i64 }\n",
        "struct Grouped : Base<Flag<true>> { grouped: Base<Flag<(true)>> }\n",
        "struct Ungrouped : Base<Flag<true>> { other: Base<Flag<(false)>> }\n",
        "struct Signed : Base<Mark<-1.0>> { signed: Base<Mark<-(1.00)>> }\n",
        "struct Unsigned : Base<Mark<-1.0>> { other: Base<Mark<1.0>> }\n",
        // What a parameter given twice stands for is compared in the
        // same way: by what the types come to (TYPE-11), a parameter
        // of the struct that has the field being anything.
        "struct Twice<U> : Pair<U, U> { twice: Pair<rolling_window<i64, 5>, rolling_window<i64, 5, 5>> }\n",
        "struct Apiece<U> : Pair<U, U> { other: Pair<rolling_window<i64, 5>, rolling_window<i64, 5, 2>> }\n",
        "abstract struct Duo<A, B> { both: tuple<A, B> }\n",
        "struct Loose<U, V> : Duo<U, U> { loose: Duo<list<V>, list<i64>> }\n",
        "struct Shut<U, V> : Duo<U, U> { other: Duo<list<V>, set<i64>> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:27 type/field.recursive TYPE-6",
            "m.hgl:5:28 type/field.recursive TYPE-6",
            "m.hgl:8:27 type/field.recursive TYPE-6",
            "m.hgl:11:26 type/field.recursive TYPE-6",
            "m.hgl:13:35 type/field.recursive TYPE-6",
            "m.hgl:16:31 type/field.recursive TYPE-6",
            "m.hgl:19:28 type/field.recursive TYPE-6",
            "m.hgl:21:47 type/field.recursive TYPE-6",
            "m.hgl:23:35 type/field.recursive TYPE-6",
            "m.hgl:26:35 type/field.recursive TYPE-6",
            "m.hgl:29:48 type/field.recursive TYPE-6",
            "m.hgl:33:38 type/field.recursive TYPE-6",
            "m.hgl:36:37 type/field.recursive TYPE-6",
            "m.hgl:38:36 type/field.recursive TYPE-6",
            "m.hgl:40:32 type/field.recursive TYPE-6",
            "m.hgl:43:34 type/field.recursive TYPE-6",
        ]
    );
}

/// The library of the tests below: an abstract struct that structs of
/// other modules inherit from, and structs that hold one.
const INSTRUMENTS: &str = concat!(
    "module lib\n",
    "export abstract struct Instrument { id: str }\n",
    "export struct Trade { what: Instrument }\n",
    "export abstract struct Linked : Instrument { on: atomic<Instrument?> = null }\n",
    "export struct Side { name: str }\n",
    "export struct Box<T> { v: T }\n",
    "export struct Mixed<T> {\n    v: T\n    i: Instrument? = null\n}\n",
);

/// What is reported of a module `app` with the declarations `app`, which
/// uses [`INSTRUMENTS`] as `lib`. The declarations start at line 3.
fn beside_instruments(app: &str) -> Checked {
    let app = format!("module app\nuse lib as lib\n{app}");
    check(&[("lib.hgl", INSTRUMENTS), ("app.hgl", app.as_str())])
}

/// TYPE-6: "Wherever the type of a recursive field names a struct of
/// another module, by which the field holds its own, it names it inside
/// an `atomic<...>`." And: "A cycle through such a field counts for the
/// fields of its own module alone: it makes no field of `lib` recursive."
#[test]
fn a_recursive_field_names_another_modules_struct_inside_an_atomic() {
    for app in [
        concat!(
            "struct Option : lib::Instrument { on: atomic<lib::Instrument?> = null }\n",
            "struct Basket : lib::Instrument { legs: dict<str, atomic<lib::Instrument>> = {:} }\n",
        ),
        "struct N : lib::Instrument { legs: list<atomic<lib::Instrument>> }\n",
        "struct N : lib::Instrument { legs: atomic<list<lib::Instrument>> }\n",
        // Through a struct of the field's own module.
        concat!(
            "struct Leg {\n    qty: f64\n    of: atomic<lib::Instrument?> = null\n}\n",
            "struct Basket : lib::Instrument { legs: dict<str, atomic<Leg>> }\n",
            "struct Led : lib::Instrument { lead: Leg? }\n",
        ),
        // A field from a parent of the other module.
        "struct N : lib::Linked { size: i64 }\n",
        // `lib::Trade` holds an `Instrument` with nothing to end it, and
        // is no part of a cycle of its own.
        "struct Package : lib::Instrument { trade: atomic<lib::Trade?> = null }\n",
        // The key has no part in the cycle.
        "struct Folder { by_side: dict<lib::Side, atomic<Folder>> = {:} }\n",
        // "A generic struct that holds it only by an argument that the
        // type gives it is no such struct".
        "struct N : lib::Instrument { f: lib::Box<N>? = null }\n",
        "struct N : lib::Instrument { f: lib::Box<atomic<N>>? = null }\n",
        "struct N : lib::Instrument { f: lib::Box<atomic<lib::Instrument>>? = null }\n",
        "struct N : lib::Instrument { f: atomic<lib::Mixed<N>?> = null }\n",
    ] {
        let checked = beside_instruments(app);
        assert_eq!(checked.summary(), NONE, "{app}{}", checked.report);
    }
}

/// TYPE-6: a field that names the other module's struct outside an
/// `atomic<...>` at any place is rejected, and so is one with nothing to
/// end the recursion.
#[test]
fn a_recursive_field_across_modules_is_rejected() {
    let outside = |name: &str| {
        format!(
            "`f` makes `N` hold itself through `{name}` of module `lib`: a recursive field names \
             a struct of another module inside an `atomic<...>`"
        )
    };
    let endless = "`f` makes `N` hold itself: a recursive field is optional, its type nullable \
                   or an `atomic<...>` of a nullable type, or holds its struct only as elements \
                   of a collection that may be empty"
        .to_string();
    let elements = "`f` makes `N` hold itself through the elements of a collection outside an \
                    `atomic<...>`"
        .to_string();
    for (field, message) in [
        ("f: lib::Instrument? = null", outside("Instrument")),
        ("f: dict<str, lib::Instrument>", outside("Instrument")),
        (
            "f: tuple<lib::Instrument, atomic<lib::Instrument>>? = null",
            outside("Instrument"),
        ),
        (
            "f: lib::Box<lib::Instrument>? = null",
            outside("Instrument"),
        ),
        ("f: lib::Mixed<N>? = null", outside("Mixed")),
        ("f: atomic<lib::Instrument>", endless),
        ("f: list<atomic<lib::Instrument>, 2>", elements),
    ] {
        let checked = beside_instruments(&format!("struct N : lib::Instrument {{ {field} }}\n"));
        assert_eq!(
            checked.summary(),
            ["app.hgl:3:30 type/field.recursive TYPE-6"],
            "{field}\n{}",
            checked.report
        );
        assert_eq!(messages(&checked), [message], "{field}");
    }
    let trade = beside_instruments("struct N : lib::Instrument { f: lib::Trade? }\n");
    assert!(
        trade
            .summary()
            .contains(&"app.hgl:3:30 type/field.recursive TYPE-6".to_string()),
        "{}",
        trade.report
    );
}

/// TYPE-6: "Where fields of two modules are such fields of one cycle, it
/// counts for neither." With one of the two inside an `atomic<...>`, the
/// cycle counts for that one's module alone, where the field is as the
/// rule has it.
#[test]
fn a_cycle_through_fields_of_two_modules() {
    let recursive = |left: &str, right: &str| {
        let one =
            format!("module one\nuse base as base\nstruct A : base::Left {{ f: {left} = null }}\n");
        let two = format!(
            "module two\nuse base as base\nstruct B : base::Right {{ f: {right} = null }}\n"
        );
        let checked = check(&[
            (
                "base.hgl",
                "module base\nexport abstract struct Left { }\nexport abstract struct Right { }\n",
            ),
            ("one.hgl", one.as_str()),
            ("two.hgl", two.as_str()),
        ]);
        let mut found = checked.summary();
        found.sort();
        found
    };
    let (left, right) = ("base::Left?", "base::Right?");
    let (whole_left, whole_right) = ("atomic<base::Left?>", "atomic<base::Right?>");
    assert_eq!(recursive(whole_right, whole_left), NONE);
    assert_eq!(recursive(whole_right, left), NONE);
    assert_eq!(recursive(right, whole_left), NONE);
    assert_eq!(
        recursive(right, left),
        [
            "one.hgl:3:25 type/field.recursive TYPE-6",
            "two.hgl:3:26 type/field.recursive TYPE-6",
        ]
    );
}

/// TYPE-6: outside an `atomic<...>`, the collection that ends the
/// recursion "is an unsized list or a dictionary whose elements are each
/// an `atomic<...>`: `dict<str, atomic<Folder>>`".
#[test]
fn a_recursive_field_may_be_a_collection_of_atomic_elements() {
    let accepted = module(concat!(
        "struct Folder { folders: dict<str, atomic<Folder>> = {:} }\n",
        "struct Row { rows: list<atomic<Row>> = [] }\n",
        "struct Bare { rows: list<atomic<Bare>> }\n",
        "struct Maybe { parts: dict<str, atomic<Maybe>>? = null }\n",
        "struct Ping { pongs: dict<str, atomic<Pong>> }\n",
        "struct Pong { pings: list<atomic<Ping>> }\n",
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

    let rejected = module(concat!(
        "struct Pair { f: list<atomic<Pair>, 2> }\n",
        "struct Zero { f: list<atomic<Zero>, 0> }\n",
        "struct Null { f: list<atomic<Null>?> }\n",
        "struct Nest { f: dict<str, dict<str, atomic<Nest>>> }\n",
        "struct Both { f: dict<str, tuple<Both, atomic<Both>>> }\n",
        "struct Keys { f: dict<Keys, i64> }\n",
        // A default holds no struct of the cycle.
        "struct Full { f: list<atomic<Full>> = [make()] }\n",
    ));
    let recursive: Vec<String> = rejected
        .summary()
        .into_iter()
        .filter(|finding| finding.contains("field.recursive"))
        .collect();
    assert_eq!(
        recursive,
        (2..=8)
            .map(|line| format!("m.hgl:{line}:15 type/field.recursive TYPE-6"))
            .collect::<Vec<_>>(),
        "{}",
        rejected.report
    );
}

/// GEN-10: a pack a struct passes on to a parent between is placed
/// there too, where only some of that parent's arguments are known.
#[test]
fn a_pack_is_placed_among_arguments_partly_known() {
    let checked = module(concat!(
        "abstract struct Base<T> { value: T }\n",
        "abstract struct Middle<A, B, C, D> : Base<list<C>> { rest: tuple<A, B, D> }\n",
        // The two types of `Us` are `A` and `B`, so `C` is `str`.
        "struct Child<...Us{2}> : Middle<...Us, str, i64> { next: Base<list<str>> }\n",
        "struct Other<...Us{2}> : Middle<...Us, i64, str> { next: Base<list<str>> }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:52 type/field.recursive TYPE-6"]
    );
}

/// TYPE-6: a struct that reaches an abstract struct by two lines of
/// parents is a descendant of it by either, each with the arguments
/// that line gives.
#[test]
fn a_descendant_is_found_by_each_line_of_parents() {
    let checked = module(concat!(
        "abstract struct Base<...Ts> { width: i64 }\n",
        "abstract struct Left<X> : Base<list<X>> { }\n",
        "abstract struct Right<Y> : Base<list<Y>> { }\n",
        "abstract struct Middle<X, Y> : Left<X>, Right<Y> { }\n",
        "struct ByLeft : Middle<i64, str> { next: Base<list<i64>> }\n",
        "struct ByRight : Middle<str, i64> { next: Base<list<i64>> }\n",
        "struct ByNeither : Middle<str, str> { next: Base<list<i64>> }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:36 type/field.recursive TYPE-6",
            "m.hgl:7:37 type/field.recursive TYPE-6",
        ]
    );
}

/// TYPE-6: "So that the recursion can end, a recursive field is
/// optional (TYPE-4), `Node?` or `atomic<Node?>`." It needs no default.
#[test]
fn a_recursive_field_may_be_nullable() {
    let checked = module(concat!(
        "struct Link { next: Link? }\n",
        "struct Paired { other: tuple<Paired, i64>? }\n",
        "struct Left { right: Right? }\n",
        "struct Right { left: atomic<Left?> = null }\n",
        // A collection outside an `atomic<...>` is on the path still.
        "struct Listed { items: list<Listed>? }\n",
        // Nullable inside the field's type is not the field's type.
        "struct Inner { items: tuple<Inner?, i64> }\n",
        // An `atomic<...>` of a nullable type is optional, and so is
        // one that is itself followed by `?` (TYPE-14).
        "struct Snapshot { next: atomic<Snapshot?> }\n",
        "struct Chain { next: atomic<Chain>? }\n",
        "struct Forest { trees: atomic<list<Forest>>? = null }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:17 type/field.recursive TYPE-6",
            "m.hgl:7:16 type/field.recursive TYPE-6",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`items` makes `Listed` hold itself through the elements of a collection outside an \
             `atomic<...>`",
            "`items` makes `Inner` hold itself: a recursive field is optional, its type nullable or an `atomic<...>` of a nullable type, or holds its struct only as elements of a collection that may be empty",
        ]
    );
}

/// TYPE-6: "Descendants cannot remove a null default it has." A struct holds
/// itself through a parent's field as through its own.
#[test]
fn a_descendant_keeps_a_recursive_fields_null() {
    let checked = module(concat!(
        "abstract struct Linked { next: atomic<Linked?> = null }\n",
        "struct Item : Linked { value: i64 }\n",
        "struct Kept : Linked { next = null }\n",
        "struct Removed : Linked { next = make() }\n",
        // Through a parent and not atomic.
        "abstract struct Held { inner: Holder }\n",
        "struct Holder : Held { value: i64 }\n",
        // A nullable recursive field has no null default to keep, and
        // its default is still one that ends the recursion.
        "abstract struct Chain { next: Chain? }\n",
        "struct Ended : Chain { next = make() }\n",
        // A generic parent's field is recursive in the struct that
        // gives it itself, and in no other.
        "abstract struct Base<T> { next: atomic<T?> = null }\n",
        "struct Node : Base<Node> { }\n",
        "struct Value : Base<i64> { next = 0 }\n",
        "struct Loop : Base<Loop> { next = make() }\n",
        // The default in force is the last override on the way down.
        "abstract struct Middle<T> : Base<T> { next = make() }\n",
        "struct Below : Middle<Below> { }\n",
        // Declaring the field again with a null default restores it,
        // and with another removes it.
        "struct Restored : Middle<Restored> { next: atomic<Restored?> = null }\n",
        "struct Redeclared : Linked { next: atomic<Linked?> = make() }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:27 type/field.recursive TYPE-6",
            "m.hgl:5:34 name/name.unknown UNIT-10",
            "m.hgl:6:24 type/field.recursive TYPE-6",
            "m.hgl:9:24 type/field.recursive TYPE-6",
            "m.hgl:9:31 name/name.unknown UNIT-10",
            "m.hgl:13:28 type/field.recursive TYPE-6",
            "m.hgl:13:35 name/name.unknown UNIT-10",
            "m.hgl:14:46 name/name.unknown UNIT-10",
            "m.hgl:15:16 type/field.recursive TYPE-6",
            "m.hgl:17:30 type/field.recursive TYPE-6",
            "m.hgl:17:54 name/name.unknown UNIT-10",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            // UNIT-10: each default here is a call of `make`, a name
            // nothing binds, which is reported where it is written.
            "`next` is a recursive field, and its default stays null",
            "nothing binds `make` here",
            "`inner` makes `Holder` hold itself: a recursive field is optional, its type nullable or an `atomic<...>` of a nullable type, or holds its struct only as elements of a collection that may be empty",
            "`next` is a recursive field, and its default is `null` or the empty collection `[]`",
            "nothing binds `make` here",
            "`next` is a recursive field, and its default stays null",
            "nothing binds `make` here",
            "nothing binds `make` here",
            "`Below` holds itself through `next`, a field of `Base`: a struct between has \
             removed its null default",
            "`next` is a recursive field, and its default stays null",
            "nothing binds `make` here",
        ]
    );
}

// ---- Enums ----

/// TYPE-7: "Unnumbered numbering starts at zero and increments the
/// previous member; explicit numbers reset the next value." LEX-7: "Enum
/// numbering admits the full signed minimum." LEX-9: a member name is
/// any word of identifier form.
#[test]
fn an_enums_members_are_numbered() {
    let checked = module(concat!(
        "const fn seed() -> i64 => 7\n",
        "enum Plain { a, b, c }\n",
        "enum Reset { a = 5, b, c = 1, d }\n",
        "enum Least { low = -9223372036854775808, next }\n",
        "enum Most { below = 9223372036854775806, top }\n",
        "enum Folded { a = 2 * 3, b = -(1 + 1), c }\n",
        // What this pass does not evaluate leaves a number not known,
        // until one is written.
        "enum Open { a = seed(), b, c = 3, d }\n",
        "enum Words { error, list, time }\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(numbering(&checked, "Plain"), ["a=0", "b=1", "c=2"]);
    assert_eq!(numbering(&checked, "Reset"), ["a=5", "b=6", "c=1", "d=2"]);
    assert_eq!(
        numbering(&checked, "Least"),
        ["low=-9223372036854775808", "next=-9223372036854775807"]
    );
    assert_eq!(
        numbering(&checked, "Most"),
        ["below=9223372036854775806", "top=9223372036854775807"]
    );
    assert_eq!(numbering(&checked, "Folded"), ["a=6", "b=-2", "c=-1"]);
    assert_eq!(numbering(&checked, "Open"), ["a=?", "b=?", "c=3", "d=4"]);
    assert_eq!(
        numbering(&checked, "Words"),
        ["error=0", "list=1", "time=2"]
    );
}

/// TYPE-7: "Values fit signed `i64`; duplicates and overflow reject."
#[test]
fn an_enums_numbers_are_integers_no_two_alike() {
    let checked = module(concat!(
        "enum Explicit { a, b = 0 }\n",
        "enum Implicit { a = 1, b = 0, c }\n",
        "enum Over { top = 9223372036854775807, more, after }\n",
        "enum Names { a, b, a }\n",
        "enum Kinds { a = 1.5, b = \"x\", c = 5m, d = true, e }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:20 type/enum.duplicate_value TYPE-7",
            "m.hgl:3:31 type/enum.duplicate_value TYPE-7",
            "m.hgl:4:40 type/enum.overflow TYPE-7",
            "m.hgl:5:20 type/enum.duplicate_member TYPE-7",
            "m.hgl:6:18 type/enum.value TYPE-7",
            "m.hgl:6:27 type/enum.value TYPE-7",
            "m.hgl:6:36 type/enum.value TYPE-7",
            "m.hgl:6:44 type/enum.value TYPE-7",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "`b` has the number 0, which `a` has",
            "`c` has the number 1, which `a` has",
            "`more` would be numbered one more than the largest i64",
            "this enum has two members named `a`",
            "an enum member's number is an integer, and this is a float",
            "an enum member's number is an integer, and this is a string",
            "an enum member's number is an integer, and this is a duration",
            "an enum member's number is an integer, and this is a bool",
        ]
    );
    // A number that is rejected is not known, and neither is what
    // follows it.
    assert_eq!(
        numbering(&checked, "Over"),
        ["top=9223372036854775807", "more=?", "after=?"]
    );
    assert_eq!(
        numbering(&checked, "Kinds"),
        ["a=?", "b=?", "c=?", "d=?", "e=?"]
    );
}

/// TYPE-7, ERR-9: report a failed evaluation once at the written
/// number. Only a new explicit number can restart numbering.
#[test]
fn an_enum_number_whose_evaluation_fails_rejects() {
    let of = |number: &str| {
        module(&format!(
            "const BIG: i64 = 9223372036854775807\n\
             const Z: i64 = 0\n\
             enum E {{ a = {number}, b, c }}\n"
        ))
    };
    for number in [
        "(9223372036854775807 + 1)",
        "9223372036854775807 + 1",
        "BIG + 1",
        "1 // 0",
        "1 // Z",
        // NUM-1, NUM-12: the explicit default still fails at zero.
        "6 //{zero: .fail} 0",
        "6 //{zero: ZeroPolicy.fail} 0",
        "6 %{zero: .fail} Z",
        // ERR-9: the outer policy cannot recover a failed operand.
        "(1 // 0) //{zero: .error} 2",
        "6 //{zero: ZeroPolicy.error} (1 // Z)",
        "-9223372036854775807 - 2",
    ] {
        let checked = of(number);
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:14 type/constant.failure TYPE-7"],
            "{number}: {}",
            checked.report
        );
        assert_eq!(numbering(&checked, "E"), ["a=?", "b=?", "c=?"]);
    }
    for (number, numbers) in [
        ("(2 + 1)", ["a=3", "b=4", "c=5"]),
        ("6 //{zero: .fail} 2", ["a=3", "b=4", "c=5"]),
        ("6 //{zero: ZeroPolicy.fail} 2", ["a=3", "b=4", "c=5"]),
        ("6 //{zero: (.fail)} 2", ["a=3", "b=4", "c=5"]),
        ("(7 %{zero: .fail} 3) + 1", ["a=2", "b=3", "c=4"]),
        ("Z", ["a=0", "b=1", "c=2"]),
        (
            "-9223372036854775808",
            [
                "a=-9223372036854775808",
                "b=-9223372036854775807",
                "c=-9223372036854775806",
            ],
        ),
    ] {
        let checked = of(number);
        assert_eq!(checked.summary(), NONE, "{number}: {}", checked.report);
        assert_eq!(numbering(&checked, "E"), numbers, "{number}");
    }
    assert_eq!(
        of("BIG").summary(),
        ["m.hgl:4:19 type/enum.overflow TYPE-7"]
    );
    // UNIT-13: a failed constant is reported only where declared.
    let checked = module("const DIV: i64 = 1 // 0\nenum E { a = DIV, b, c }\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:18 type/constant.failure UNIT-13"],
        "{}",
        checked.report
    );
}

/// NUM-12, OPS-1: these policies require a floating result. Report
/// the symbol once, with no follow-on error for implicit numbering.
#[test]
fn an_enum_integer_division_rejects_floating_zero_policies() {
    for number in [
        "6 //{zero: .nan} 2",
        "6 //{zero: .ieee} 0",
        "6 %{zero: ZeroPolicy.nan} 2",
        "6 //{zero: ZeroPolicy.ieee} 2",
    ] {
        let checked = module(&format!("enum E {{ a = {number}, b }}\n"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:2:16 operator/operator.no_candidate OPS-1"],
            "{number}: {}",
            checked.report
        );
        assert_eq!(numbering(&checked, "E"), ["a=?", "b=?"]);
    }
}

/// TYPE-7, ERR-9: a bare member, null and an ill-typed operation
/// cannot give an integer to an enum member. EXPR-6 requires a bool
/// operand for `!`, even where an integer is expected.
#[test]
fn an_invalid_enum_number_rejects_at_the_expression() {
    for number in [
        "null",
        "null + 1",
        ".x",
        "{1, 2}",
        "1 + \"x\"",
        "!1",
        "(!1) + 2",
        // NUM-12: a tagged result is not an integer, even at zero.
        "6 //{zero: .error} 0",
    ] {
        let checked = module(&format!("enum E {{ a = {number}, b, c = 3, d }}\n"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:2:14 type/enum.value TYPE-7"],
            "{number}: {}",
            checked.report
        );
        assert_eq!(numbering(&checked, "E"), ["a=?", "b=?", "c=3", "d=4"]);
    }
}

// ---- Integer literals ----

/// LEX-7: neither endpoint of a cardinality can use the magnitude of
/// the signed minimum.
#[test]
fn pack_cardinalities_use_the_i64_literal_range() {
    let checked = module(concat!(
        "fn exact(xs: ...i64{9223372036854775808}) -> i64 => 1\n",
        "fn bounded(xs: ...i64{0:9223372036854775808}) -> i64 => 1\n",
        "fn generic<...Ts{9223372036854775808:*}>() -> i64 => 1\n",
        "fn within(xs: ...i64{9223372036854775807}) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:21 parse/number.integer_range LEX-7",
            "m.hgl:3:25 parse/number.integer_range LEX-7",
            "m.hgl:4:18 parse/number.integer_range LEX-7",
        ],
        "{}",
        checked.report
    );
}

/// LEX-7: each of many least integers in one list is under its own minus,
/// and those that are not reject in source order.
#[test]
fn many_least_integers_are_each_judged_by_their_own_minus() {
    let least = "-9223372036854775808, ".repeat(1000);
    let checked = module(&format!(
        "const fn least() -> list<i64> => [{least}\n9223372036854775808, {least}\n\
         -(9223372036854775808)]\n"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:1 parse/number.integer_range LEX-7",
            "m.hgl:4:3 parse/number.integer_range LEX-7",
        ],
        "{}",
        checked.report
    );
}

/// LEX-7: "Minus is an operator, not part of a numeric literal. Required
/// literal range checks use the i64/f64 domains." 2^63 is in the domain
/// only as the operand of a minus.
#[test]
fn two_to_the_sixty_third_is_an_integer_only_under_a_minus() {
    let checked = module(concat!(
        "const fn least() -> i64 => -9223372036854775808\n",
        "const fn most() -> i64 => 9223372036854775807\n",
        "const fn bare() -> i64 => 9223372036854775808\n",
        "const fn grouped() -> i64 => -(9223372036854775808)\n",
        "const fn subtracted() -> i64 => 0 - 9223372036854775808\n",
        "const fn defaulted(value: i64 = 9223372036854775808) -> i64 => value\n",
        "enum Range { low = -9223372036854775808, high = 9223372036854775808 }\n",
        "fn sized(items: list<f64, 9223372036854775808>) {}\n",
        "test literals { assert -9223372036854775808 != 9223372036854775808 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:27 parse/number.integer_range LEX-7",
            "m.hgl:5:32 parse/number.integer_range LEX-7",
            "m.hgl:6:37 parse/number.integer_range LEX-7",
            "m.hgl:7:33 parse/number.integer_range LEX-7",
            "m.hgl:8:49 parse/number.integer_range LEX-7",
            "m.hgl:9:27 parse/number.integer_range LEX-7",
            "m.hgl:10:48 parse/number.integer_range LEX-7",
        ]
    );
    assert_eq!(
        checked.findings[0].message,
        "integer literal `9223372036854775808` is outside the i64 domain"
    );
    assert_eq!(
        numbering(&checked, "Range"),
        ["low=-9223372036854775808", "high=?"]
    );
}

/// TYPE-6: "inside an `atomic<...>`, it holds the struct only as elements
/// of a collection that may be empty, an unsized list, a list of size
/// zero, a set, or a dictionary ... A list of any other size and a tuple
/// do not end it. A recursive field's default, its own or a
/// descendant's, is such a value: `null`, or the empty collection `[]`.
/// Descendants cannot remove a null default it has, not for an empty
/// collection either."
#[test]
fn a_recursive_field_may_end_in_an_empty_collection() {
    let checked = module(concat!(
        "struct Tree { children: atomic<list<Tree>> = [] }\n",
        // The type lets the recursion end; the default is not needed.
        "struct Bare { children: atomic<list<Bare>> }\n",
        "struct Index { entries: atomic<dict<str, Index>> = {:} }\n",
        "struct Zero { none: atomic<list<Zero, 0>> }\n",
        // A list of another size, and a tuple, always hold elements.
        "struct Pair { both: atomic<list<Pair, 2>> }\n",
        "struct Twin { pair: atomic<tuple<Twin, Twin>> }\n",
        // Every way to the struct is through such a collection.
        "struct Mixed { both: atomic<tuple<Mixed, list<Mixed>>> }\n",
        // A default holds no struct of the cycle.
        "struct Full { children: atomic<list<Full>> = [make()] }\n",
        // Outside an `atomic<...>` the cycle still rejects.
        "struct Loose { children: list<Loose> = [] }\n",
        // A descendant gives the field an empty default, and no other.
        "abstract struct Open { children: atomic<list<Open>> }\n",
        "struct Filled : Open { children = [] }\n",
        "struct Wrong : Open { children = make() }\n",
        // A null default stays null, for an empty collection too.
        "abstract struct Parent { children: atomic<list<Parent>?> = null }\n",
        "struct Emptied : Parent { children = [] }\n",
        // A field recursive only in a struct below has its default
        // judged there, and reported where it is written.
        "abstract struct Stem { leaves: atomic<list<Leaf>> = [make()] }\n",
        "struct Leaf : Stem { }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:15 type/field.recursive TYPE-6",
            "m.hgl:7:15 type/field.recursive TYPE-6",
            "m.hgl:8:16 type/field.recursive TYPE-6",
            "m.hgl:9:15 type/field.recursive TYPE-6",
            "m.hgl:9:47 name/name.unknown UNIT-10",
            "m.hgl:10:16 type/field.recursive TYPE-6",
            "m.hgl:13:23 type/field.recursive TYPE-6",
            "m.hgl:13:34 name/name.unknown UNIT-10",
            "m.hgl:15:27 type/field.recursive TYPE-6",
            "m.hgl:16:24 type/field.recursive TYPE-6",
            "m.hgl:16:54 name/name.unknown UNIT-10",
        ]
    );
    let ends = "a recursive field is optional, its type nullable or an `atomic<...>` of a \
                nullable type, or holds its struct only as elements of a collection that \
                may be empty";
    assert_eq!(
        messages(&checked),
        [
            format!("`both` makes `Pair` hold itself: {ends}"),
            format!("`pair` makes `Twin` hold itself: {ends}"),
            format!("`both` makes `Mixed` hold itself: {ends}"),
            // UNIT-10: each default here is a call of `make`, a name
            // nothing binds, which is reported where it is written.
            "`children` is a recursive field, and its default is `null` or the empty \
             collection `[]`"
                .to_string(),
            "nothing binds `make` here".to_string(),
            "`children` makes `Loose` hold itself through the elements of a collection \
             outside an `atomic<...>`"
                .to_string(),
            "`children` is a recursive field, and its default is `null` or the empty \
             collection `[]`"
                .to_string(),
            "nothing binds `make` here".to_string(),
            "`children` is a recursive field, and its default stays null".to_string(),
            "`leaves` is a recursive field, and its default is `null` or the empty \
             collection `[]`"
                .to_string(),
            "nothing binds `make` here".to_string(),
        ]
    );
}

/// TYPE-6: the empty set or dictionary ends a recursive field's default,
/// whether its empty literal uses a bracket or explicit EXPR-9 braces.
#[test]
fn empty_braced_default_ends_recursive_collection_fields() {
    let checked = common::module(concat!(
        "struct Group { members: atomic<set<Group>> = ({,}) }\n",
        "struct Index { children: atomic<dict<str, Index>> = {:} }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let wrong = common::module(concat!(
        "struct Index { entries: atomic<dict<str, Index>> = {,} }\n",
        "abstract struct Group { members: atomic<set<Group>> = {,} }\n",
        "struct Child : Group { members = {:} }\n",
    ));
    let codes: Vec<_> = wrong
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    // A wrong-kind empty default ends no recursion (TYPE-6), and since
    // an `atomic<...>` field's default is read as its whole payload
    // (TYPE-9, #958) it is also no value of the field's type (TYPE-4,
    // EXPR-5, EXPR-9).
    assert_eq!(
        codes,
        [
            "type/field.recursive",
            "type/sequence.context_type",
            "type/field.recursive",
            "type/sequence.context_type",
            "type/type.mismatch",
        ]
    );
    // EXPR-9: the diagnostic names the empty literal for the field's
    // collection type, including for an inherited field.
    assert_eq!(
        wrong
            .findings
            .iter()
            .filter(|finding| finding.code == "type/field.recursive")
            .map(|finding| finding.message.as_str())
            .collect::<Vec<_>>(),
        [
            "`entries` is a recursive field, and its default is `null` or the empty collection `{:}`",
            "`members` is a recursive field, and its default is `null` or the empty collection `{,}`",
        ]
    );
}

// ---- Inherited defaults (UNIT-9) ----

/// The struct that writes the default the member `name` of `structure`
/// takes, and the literal written there.
fn member_default(checked: &Checked, structure: &str, name: &str) -> (String, String) {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == structure)
        .expect("the struct is declared");
    let Some(Detail::Struct(read)) = module.details.get(index) else {
        panic!("`{structure}` is a struct");
    };
    let member = read
        .members
        .iter()
        .find(|member| member.name == name)
        .expect("the member exists");
    let default = member.default.expect("the member has a default");
    let writer = module.declarations[default.declaration].name.clone();
    let expr = hgl_analyser::call_inputs::field_default(&checked.program, default)
        .expect("the default is checked");
    (writer, literal(&expr.value))
}

/// The value the default the member `name` of the generic struct
/// `structure` takes is specialized to, when the struct is constructed
/// with no arguments of its own.
fn applied_default(checked: &Checked, structure: &str, name: &str) -> String {
    let here = checked
        .program
        .modules
        .iter()
        .position(|module| module.path == "m")
        .expect("module m exists");
    let module = &checked.program.modules[here];
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == structure)
        .expect("the struct is declared");
    let Some(Detail::Struct(read)) = module.details.get(index) else {
        panic!("`{structure}` is a struct");
    };
    let member = read
        .members
        .iter()
        .find(|member| member.name == name)
        .expect("the member exists");
    let default = member.default.expect("the member has a default");
    let ty = Type::Named {
        widths: None,
        name: structure.to_string(),
        module: here,
        declaration: index,
        arguments: Vec::new(),
        kind: NamedKind::Struct,
    };
    let applied = applied_field_default(&checked.program, default, &ty, &Type::Scalar(Scalar::I64))
        .expect("the default applies");
    literal(&applied)
}

/// The literal `expr` writes, through the widening a literal may have.
fn literal(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Widen(inner) => literal(inner),
        ExprKind::Literal(Value::Int(value)) => value.to_string(),
        ExprKind::Literal(Value::Float(value)) => value.to_string(),
        other => panic!("not a literal: {other:?}"),
    }
}

/// The field names the field loop in `function` visits, in order.
fn loop_order(checked: &Checked, function: &str) -> Vec<String> {
    fn passes(statements: &[Stmt]) -> Vec<String> {
        let mut names = Vec::new();
        for statement in statements {
            let Stmt::Expr(Expr {
                kind: ExprKind::Block { statements, .. },
                ..
            }) = statement
            else {
                continue;
            };
            match statements.first() {
                Some(Stmt::Declare {
                    value:
                        Some(Expr {
                            kind: ExprKind::Literal(Value::Str(name)),
                            ..
                        }),
                    ..
                }) => names.push(name.clone()),
                _ => names.extend(passes(statements)),
            }
        }
        names
    }
    passes(&body(checked, function).statements)
}

/// UNIT-9: inherited defaults are not compared. "The validation on
/// signature is that the name and type is the same, the default can be
/// set differently each time ... the default selected is that from B
/// since it is the last in the list" (owner ruling q-cedb9211). A child
/// override is accepted.
#[test]
fn inherited_defaults_are_not_compared() {
    let checked = module(concat!(
        "abstract struct Fast { speed: i64 = 2 }\n",
        "abstract struct Slow { speed: i64 = 1 }\n",
        "struct Cruise : Fast, Slow {}\n",
        "struct Esiurc : Slow, Fast {}\n",
        // The explicit child override is accepted.
        "struct Overridden : Fast, Slow { speed = 2 }\n",
        "struct Redeclared : Fast, Slow { speed: i64 }\n",
        // How a literal is written does not matter: one default.
        "abstract struct Low { x: f64 = 1 }\n",
        "abstract struct High { x: f64 = 1.0 }\n",
        "struct Both : Low, High { y: i64 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // The last parent read gives the default.
    assert_eq!(
        member_default(&checked, "Cruise", "speed"),
        ("Slow".to_string(), "1".to_string())
    );
    assert_eq!(
        member_default(&checked, "Esiurc", "speed"),
        ("Fast".to_string(), "2".to_string())
    );
    // The child's own body is read after its parents: its `speed = 2`
    // is the last default.
    assert_eq!(
        member_default(&checked, "Overridden", "speed"),
        ("Overridden".to_string(), "2".to_string())
    );
    // A typed declaration that writes no default removes none, so
    // `Slow`'s default still stands.
    assert_eq!(
        member_default(&checked, "Redeclared", "speed"),
        ("Slow".to_string(), "1".to_string())
    );
    assert_eq!(
        member_default(&checked, "Both", "x"),
        ("High".to_string(), "1".to_string())
    );
}

/// TYPE-4: a field whose type or optionality differs across the parents
/// keeps `field.conflict`. UNIT-9 does not compare the defaults of a
/// field whose declarations do not agree.
#[test]
fn a_type_conflict_keeps_field_conflict() {
    let checked = module(concat!(
        "abstract struct Fast { speed: i64 = 2 }\n",
        "abstract struct Odd { speed: f64 = 1 }\n",
        "struct Mixed : Fast, Odd {}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:4:22 type/field.conflict TYPE-4"]);
}

/// UNIT-9, TYPE-4: "One field reached by two paths is one field", and
/// one default: if two parents inherit the same default, they differ in
/// nothing.
#[test]
fn a_field_reached_by_two_paths_is_one_default() {
    let checked = module(concat!(
        "abstract struct Base { speed: i64 = 2 }\n",
        "abstract struct Left : Base {}\n",
        "abstract struct Right : Base {}\n",
        "struct Diamond : Left, Right {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-9: "The defaults require no validation only the resolution
/// rule" (q-cedb9211), so these differently written literals are
/// accepted whatever order the parents are read in.
#[test]
fn scalar_defaults_are_not_compared() {
    let checked = module(concat!(
        "abstract struct A { x: f64 = -1\n y: i64 = 1_000\n z: str = \"A\" }\n",
        "abstract struct B { x: f64 = -1.0\n y: i64 = 1000\n z: str = \"\\u{41}\" }\n",
        "struct Same : A, B {}\n",
        "abstract struct Minus { n: i64 = -1\n z: f64 = -0.0 }\n",
        "abstract struct Positive { n: i64 = 1\n z: f64 = 0.0 }\n",
        "struct Different : Minus, Positive {}\n",
        "abstract struct Other { n: i64 = -2 }\n",
        "struct Negative : Minus, Other {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-9: the least i64 and its float spelling are not compared, and
/// the parent read last gives the default.
#[test]
fn the_least_i64_and_its_float_spelling_are_accepted() {
    let checked = module(concat!(
        "abstract struct A { x: f64 = -9223372036854775808 }\n",
        "abstract struct B { x: f64 = -9223372036854775808.0 }\n",
        "struct Same : A, B {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-9, TYPE-4: defaults are not compared, and a typed field or a
/// default-only override need not resolve a choice. The program is
/// accepted.
#[test]
fn competing_literal_defaults_are_accepted() {
    let checked = module(concat!(
        "abstract struct A { v: f64 = 1\n s: str = \"a\"\n b: bool = true }\n",
        "abstract struct B { v: f64 = 1.5\n s: str = \"b\"\n b: bool = false }\n",
        "abstract struct M : A, B {}\n",
        "struct Leaf : M {}\n",
        "struct Partial : B, A { v: f64\n s = \"c\" }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// UNIT-9, GEN-2: unrelated type parameters and a parent without a
/// default do not hide the defaults written on the way down. The last
/// parent that writes one gives it.
#[test]
fn inherited_literals_use_direct_parent_members() {
    let checked = module(concat!(
        "abstract struct Base { x: i64 = 1 }\n",
        "abstract struct Left : Base { x = 5 }\n",
        "abstract struct Right : Base {}\n",
        "struct Diamond : Left, Right {}\n",
        "abstract struct Packed<...Ts> { x: i64 }\n",
        "abstract struct One<T> { a: T\n x: i64 = 1 }\n",
        "abstract struct Two<U> { b: U\n x: i64 = 2 }\n",
        "struct Three : Packed<i64, str>, One<i64>, Two<str> {}\n",
        "struct Repeated : Right, One<i64>, Two<str> {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // `Right` is read last and gives `Base`'s default, not `Left`'s
    // override; `Two` is read last of `Three` and `Repeated`.
    assert_eq!(
        member_default(&checked, "Diamond", "x"),
        ("Base".to_string(), "1".to_string())
    );
    let two = ("Two".to_string(), "2".to_string());
    assert_eq!(member_default(&checked, "Three", "x"), two);
    assert_eq!(member_default(&checked, "Repeated", "x"), two);
}

/// TYPE-5, UNIT-9: a declaration that writes no default gives none and
/// removes none, whatever the parent order.
#[test]
fn a_declaration_without_a_default_removes_none() {
    let checked = module(concat!(
        "abstract struct A { x: i64 = 1 }\n",
        "abstract struct B { x: i64 }\n",
        "abstract struct Two { x: i64 = 2 }\n",
        "struct M : A, B {}\n",
        "struct N : B, A {}\n",
        "struct M2 : A { x: i64 }\n",
        "struct ATwoB : A, Two, B {}\n",
        "struct Re : A, Two { x: i64 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let one = ("A".to_string(), "1".to_string());
    assert_eq!(member_default(&checked, "M", "x"), one);
    assert_eq!(member_default(&checked, "N", "x"), one);
    assert_eq!(member_default(&checked, "M2", "x"), one);
    let two = ("Two".to_string(), "2".to_string());
    assert_eq!(member_default(&checked, "ATwoB", "x"), two);
    assert_eq!(member_default(&checked, "Re", "x"), two);
}

/// TYPE-5, UNIT-9: a path with no default removes none, so a default
/// written on another path stands in both parent orders.
#[test]
fn a_default_survives_a_defaultless_path_in_both_orders() {
    let checked = module(concat!(
        "abstract struct Root { x: i64 }\n",
        "abstract struct L : Root { x = 7 }\n",
        "abstract struct R : Root {}\n",
        "struct C : L, R {}\n",
        "struct C2 : R, L {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let seven = ("L".to_string(), "7".to_string());
    assert_eq!(member_default(&checked, "C", "x"), seven);
    assert_eq!(member_default(&checked, "C2", "x"), seven);
}

/// UNIT-9, TYPE-4: a parent is read whole, so it gives the default it
/// constructs with, however it came by it; the last parent read gives
/// the field's default.
#[test]
fn a_field_reached_by_two_paths_takes_the_last_parents_default() {
    let checked = module(concat!(
        "abstract struct Root { d: i64 = 0 }\n",
        "abstract struct Left : Root { d = 1 }\n",
        "abstract struct Right : Root {}\n",
        "abstract struct Right3 : Root { d = 3 }\n",
        "abstract struct Left2 : Root { d: i64 = 1 }\n",
        "abstract struct Mid : Left {}\n",
        "struct LeftRight : Left, Right {}\n",
        "struct RightLeft : Right, Left {}\n",
        "struct LeftRight3 : Left, Right3 {}\n",
        "struct Right3Left : Right3, Left {}\n",
        "struct Left2Right : Left2, Right {}\n",
        "struct RightLeft2 : Right, Left2 {}\n",
        "struct MidRight : Mid, Right {}\n",
        "struct RightMid : Right, Mid {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let cases = [
        ("LeftRight", "Root", "0"),
        ("RightLeft", "Left", "1"),
        ("LeftRight3", "Right3", "3"),
        ("Right3Left", "Left", "1"),
        ("Left2Right", "Root", "0"),
        ("RightLeft2", "Left2", "1"),
        ("MidRight", "Root", "0"),
        ("RightMid", "Left", "1"),
    ];
    for (structure, writer, value) in cases {
        assert_eq!(
            member_default(&checked, structure, "d"),
            (writer.to_string(), value.to_string()),
            "{structure}"
        );
    }
}

/// UNIT-9, GEN-2: the default a parent gives is specialized with the
/// arguments the struct gives that parent; the last parent read gives
/// it.
#[test]
fn a_generic_parents_default_takes_the_last_parents_arguments() {
    let checked = module(concat!(
        "abstract struct Base<const N: i64> { n: i64 = N }\n",
        "abstract struct L : Base<1> {}\n",
        "abstract struct R : Base<2> {}\n",
        "struct LR : L, R {}\n",
        "struct RL : R, L {}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(applied_default(&checked, "LR", "n"), "2");
    assert_eq!(applied_default(&checked, "RL", "n"), "1");
}

/// CTRL-12/15, UNIT-9: resolving a field's default does not move its
/// slot or provenance. A field reached by two paths keeps the first
/// path's place, before the struct's own fields, and the parents'
/// fields come first in a value loop.
#[test]
fn a_shared_fields_place_is_the_first_paths() {
    let checked = module(concat!(
        "abstract struct Root { x: i64 = 1 }\n",
        "abstract struct L : Root { y: i64 = 2 }\n",
        "abstract struct R : Root {}\n",
        "struct C : L, R {}\n",
        "const fn order(c: C) {\n",
        "    for name in c { let seen = name }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(loop_order(&checked, "order"), ["x", "y"]);
    let module = checked.program.module("m").expect("module m exists");
    let position = |name: &str| {
        module
            .declarations
            .iter()
            .position(|declaration| declaration.name == name)
            .expect("the struct is declared")
    };
    let Some(Detail::Struct(root)) = module.details.get(position("Root")) else {
        panic!("`Root` is a struct");
    };
    let Some(Detail::Struct(read)) = module.details.get(position("C")) else {
        panic!("`C` is a struct");
    };
    // `x` keeps the place and the declaration it is first reached by.
    assert_eq!(
        read.members
            .iter()
            .map(|member| member.name.as_str())
            .collect::<Vec<_>>(),
        ["x", "y"]
    );
    assert_eq!(read.members[0].at, root.fields[0].at);
}

/// TYPE-7, NUM-12: a named policy supplies the number before implicit
/// successors, duplicates and overflow are checked.
#[test]
fn named_policies_supply_enum_numbers() {
    let checked = module(
        r#"const P: ZeroPolicy = .fail
enum E { a = 6 //{zero: P} 2, b, c }
enum Duplicate { a = 6 //{zero: P} 2, b = 3 }
enum Over { top = 9223372036854775807 //{zero: P} 1, next }
"#,
    );
    assert_eq!(numbering(&checked, "E"), ["a=3", "b=4", "c=5"]);
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .collect::<Vec<_>>(),
        ["type/enum.duplicate_value", "type/enum.overflow"],
        "{}",
        checked.report
    );
}

/// TYPE-7, ERR-9, OPS-1, NUM-12: number expressions left to operator
/// selection still need to give integers and evaluate successfully.
#[test]
fn deferred_enum_numbers_are_checked_after_selection() {
    let checked = module(
        r#"const P_NAN: ZeroPolicy = .nan
const P_FAIL: ZeroPolicy = .fail
const fn bad_str() -> str => "not an integer"
enum E1 { a = 1 < "x", b }
enum E2 { a = [1] + [2], b }
enum E3 { a = 1 + .x, b }
enum E4 { a = 6 //{zero: P_NAN} 2, b }
enum E5 { a = 6 //{zero: P_FAIL} 0, b }
enum E6 { a = 6 //{zero: .bogus} 2, b }
enum E7 { a = bad_str(), b }
enum E8 { a = 6 +{bad: 1} 2, b }
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 type/enum.value TYPE-7",
            "m.hgl:6:19 operator/operator.no_candidate OPS-1",
            "m.hgl:7:17 operator/operator.no_candidate OPS-1",
            "m.hgl:8:17 operator/operator.no_candidate OPS-1",
            "m.hgl:9:15 type/constant.failure TYPE-7",
            "m.hgl:10:17 operator/operator.no_candidate OPS-1",
            "m.hgl:11:15 type/enum.value TYPE-7",
            "m.hgl:12:19 name/argument.unknown EXPR-10",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-16, GEN-10c: count the spread in a field only in a composed arm or pass.
#[test]
fn a_written_struct_counts_spreads_only_where_selected() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const SECOND: i64 = 1
struct Pair<A, B> { a: A
    b: B }
struct Duo<...Ts> { v: Pair<...Ts> }
const fn guarded<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) {
        let held: Duo<...Us>? = null
        return 1
    }
    return 0
}
const fn every<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) { let held: Duo<...Us>? = null }
    return 0
}
const fn a() -> i64 => guarded(1)
const fn b() -> i64 => guarded(1, 2)
const fn c() -> i64 => guarded(1, 2, 3) #! type/generic.argument_count GEN-10
const fn d() -> i64 => every()
const fn e() -> i64 => every(1) #! type/generic.argument_count GEN-10
"#,
    )]);
}

/// CTRL-16, GEN-7a condition 5, GEN-3: a concrete requirement waits for
/// the instance that selects its arm or supplies a loop pass.
#[test]
fn a_written_struct_requires_only_where_selected() {
    for phase in ["fn", "const fn"] {
        let source = r#"module m
struct Need<T> requires T in {str} { a: T }
const SECOND: i64 = 1
PHASE guarded<...Us>(items: ...Us) -> i64 {
    if SECOND in arg_keys(Us) {
        let held: Need<i64>? = null
        return 1
    }
    return 0
}
PHASE every<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) { let held: Need<i64>? = null }
    return 0
}
PHASE always<...Us>(items: ...Us) -> i64 {
    let held: Need<i64>? = null #! constraint/requires.unmet GEN-3
    return 0
}
PHASE a() -> i64 => guarded(1)
PHASE b() -> i64 => guarded(1, 2) #! constraint/requires.unmet GEN-3
PHASE c() -> i64 => every()
PHASE d() -> i64 => every(1) #! constraint/requires.unmet GEN-3
"#
        .replace("PHASE", phase);
        crate::common::marked(&[("m.hgl", &source)]);
    }
}

/// CTRL-16, GEN-7j, GEN-10c: selecting a type branch still leaves the
/// inner pack guard to select its own arm in the same pass.
#[test]
fn a_type_branch_counts_only_the_spreads_its_pack_guard_selects() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const ZERO: i64 = 0
const SECOND: i64 = 1
struct Pair<A, B> { a: A
    b: B }
struct Duo<...Ts> { v: Pair<...Ts> }
const fn guarded<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        if SECOND in arg_keys(Us) { let held: Duo<...Us>? = null }
    }
    return 0
}
const fn first<...Us>(items: ...Us) -> i64 {
    for k in arg_keys(Us) {
        if Us[k] is i64 {
            if k == ZERO { let held: Duo<...Us>? = null }
        }
    }
    return 0
}
const fn a() -> i64 => guarded(1, true)
const fn b() -> i64 => guarded(1, true, 2)
const fn c() -> i64 => guarded(1, true, 2, 3) #! type/generic.argument_count GEN-10
const fn d() -> i64 => guarded(false, true, 2, 3)
const fn e() -> i64 => first(true, 1, false)
const fn f() -> i64 => first(1, true, false) #! type/generic.argument_count GEN-10
"#,
    )]);
}

/// CTRL-16, GEN-7j, GEN-3: the outer type test can select a loop that
/// has no passes. Only a pass makes the concrete application.
#[test]
fn a_type_branch_checks_requirements_only_in_actual_pack_passes() {
    for phase in ["fn", "const fn"] {
        let source = r#"module m
struct Need<T> requires T in {str} { a: T }
PHASE every<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        for k in arg_keys(Us) { let held: Need<i64>? = null }
    }
    return 0
}
PHASE a() -> i64 => every(1)
PHASE b() -> i64 => every(1, true) #! constraint/requires.unmet GEN-3
PHASE c() -> i64 => every(false, true)
"#
        .replace("PHASE", phase);
        crate::common::marked(&[("m.hgl", &source)]);
    }
}

/// CTRL-16, GEN-7j: a selected type branch can still contain a loop
/// with no pass. Its annotations are checked once a key is supplied.
#[test]
fn a_type_branch_checks_annotations_only_in_actual_pack_passes() {
    for (annotation, fault) in [
        ("list<i64, N - 3>", "type/list.size TYPE-10"),
        ("set<T>", "type/key.unstable TYPE-1"),
    ] {
        let source = r#"module m
const fn check<T, const N: i64, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 { return 0 } else {
        for k in arg_keys(Us) { let xs: ANNOTATION? = null }
    }
    return 0
}
const fn empty() -> i64 => check<f64, 2>(1.5)
const fn one() -> i64 => check<f64, 2>(1.5, true) #! FAULT
"#
        .replace("ANNOTATION", annotation)
        .replace("FAULT", fault);
        crate::common::marked(&[("m.hgl", &source)]);
    }

    let source = r#"module m
const fn check<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 { return 0 } else {
        for k in arg_keys(Us) { let xs: delta<T>? = null }
    }
    return 0
}
const fn empty() -> i64 => check(type(1))
const fn one() -> i64 => check(type(1), true) #! shape/delta.unsupported_shape TYPE-16
"#;
    crate::common::marked(&[("m.hgl", source)]);
}

/// CTRL-16, GEN-7j, GEN-17: a loop inside the selected branch supplies
/// the key for both a size expression and a pack member type.
/// UNIT-12: the branch local must not hide the module function d.
#[test]
fn branch_annotations_use_the_key_of_the_reaching_pass() {
    crate::common::marked(&[(
        "m.hgl",
        r#"module m
const fn widths<T, const N: i64, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        for k in arg_keys(Us) { let xs: list<i64, (N - 2 * k)>? = null }
    }
    return 0
}
const fn changes<T, ...Us>(x: T, items: ...Us) -> i64 {
    if T is i64 {
        for k in arg_keys(Us) { if k == 1 { let change: delta<Us[k]>? = null } }
    }
    return 0
}
const fn a() -> i64 => widths<i64, 1>(1, true)
const fn b() -> i64 => widths<i64, 1>(1, true, false) #! type/list.size TYPE-10
const fn c() -> i64 => changes(1, type(1), 2)
const fn d() -> i64 => changes(1, 2, type(1)) #! shape/delta.unsupported_shape TYPE-16
"#,
    )]);
}

/// TYPE-4, GEN-17: a wrapper and a function pass on the whole pack even
/// when the shared field kept the concrete parent's type.
#[test]
fn forwarded_packs_settle_parent_agreements() {
    for arguments in ["1,", "1, true", "1, 2"] {
        let checked = module(&format!(
            "const SECOND: i64 = 1
abstract struct Left<...Ts> {{ value: Ts[SECOND] }}
abstract struct Right {{ value: bool }}
struct Both<...Us> : Right, Left<...Us, str> {{}}
struct Wrap<...Vs> {{ inner: Both<...Vs>? }}
const fn hidden<...Vs>(items: tuple<...Vs>) {{ let held: Wrap<...Vs>? = null }}
const fn call() {{ hidden(({arguments})) }}"
        ));
        if arguments == "1, true" {
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
        } else {
            assert!(
                checked.judging().any(|f| f.code == "type/field.conflict"),
                "{}",
                checked.report
            );
        }
    }
}

/// TYPE-6, TYPE-1, TYPE-10, GEN-10c: types supplied after a forwarded
/// pack still contribute recursive edges, keys, sizes and applications.
#[test]
fn inherited_pack_sequences_keep_structural_checks() {
    for (declaration, application, code) in [
        (
            "Cycle<...Us> : Base<...Us, Cycle<...Us>>",
            "Cycle<i64>",
            "field.recursive",
        ),
        (
            "Growing<...Us> : Optional<...Us, Growing<...list<Us>>>",
            "Growing<i64>",
            "field.recursive",
        ),
        (
            "Keys<T, ...Us> : Base<...Us, set<T>>",
            "Keys<f64, i64>",
            "key.unstable",
        ),
        (
            "Sized<const N: i64, ...Us> : Base<...Us, list<i64, N>>",
            "Sized<-1, i64>",
            "list.size",
        ),
        (
            "Arity<...Us> : Base<...Us, Pair<...Us>>",
            "Arity<i64>",
            "generic.argument_count",
        ),
    ] {
        let checked = module(&format!(
            "const SECOND: i64 = 1
abstract struct Base<...Ts> {{ second: Ts[SECOND] }}
abstract struct Optional<...Ts> {{ next: Ts[SECOND]? = null }}
struct Pair<A, B> {{ a: A
    b: B }}
struct {declaration} {{}}
const fn use_field(x: {application}?) -> i64 => 0"
        ));
        assert!(
            checked.judging().any(|f| f.code == format!("type/{code}")),
            "{application}\n{}",
            checked.report
        );
    }
}

/// GEN-10d, GEN-17, TYPE-6: an optional selected type can end a cycle and an
/// entry beyond the index cannot make one.
#[test]
fn only_selectable_recursive_fields_need_an_exit() {
    let checked = module(
        "const SECOND: i64 = 1
abstract struct Base<...Ts> { second: Ts[SECOND] }
struct Link<...Us> : Base<...Us, Link<...Us>?> {}
struct Last<...Us> : Base<...Us, i64, bool, Last<...Us>> {}
struct Repeated<...Us> : Base<...Us, ...Us, Repeated<...Us>, bool> {}
abstract struct Snapshot<...Ts> { next: atomic<Ts[SECOND]> }
struct Boxed<...Us> : Snapshot<...Us, Boxed<...Us>?> {}
abstract struct Optional<...Ts> { next: Ts[SECOND]? = null }
struct Stable<...Us> : Optional<...Us, Stable<...Us>, bool, Stable<...list<Us>>> {}",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}
