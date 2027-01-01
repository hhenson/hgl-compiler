//! Canonical identity and the fields and whole-read requirements of types.

use hgl_analyser::{Argument, Scalar, Type};

use hgl_lower::canonical::{canonical, canonical_argument};
use hgl_lower::types::{
    KeyBy, ancestors, empty_struct, fields_of, has_key_parts, holds_atomic, holds_itself,
    holds_window, inherited, inherits, key_by, parent_structs, plain_arguments, property_type,
    read_whole_all_valid, recursive_struct, structs_in,
};

use super::{declaration, program, signature};

/// UNIT-4, TYPE-3, UNIT-13: the origin and the complete canonical
/// arguments identify a struct. Its import spelling and how a constant
/// argument is written do not affect the key.
#[test]
fn nominal_keys_preserve_origin_and_canonical_arguments() {
    let program = program(&[
        (
            "left.hgl",
            "module left\nexport struct Box<T, const N: i64> { values: list<T, N> }\n",
        ),
        (
            "right.hgl",
            "module right\nexport struct Box<T, const N: i64> { values: list<T, N> }\n",
        ),
        (
            "m.hgl",
            r#"module m
use left as l
use left::{Box}
use right as r
fn read(aliased: l::Box<i64, 2 + 3>, imported: Box<i64, 5>,
        other_origin: r::Box<i64, 5>, other_type: Box<bool, 5>,
        other_size: Box<i64, 6>) {}
"#,
        ),
    ]);
    let signature = signature(&program, "m", "read");
    let keys: Vec<_> = signature
        .parameters
        .iter()
        .map(|parameter| canonical(&program, &parameter.ty).expect("concrete type key"))
        .collect();
    assert_eq!(
        keys,
        [
            "left::Box<i64, 5>",
            "left::Box<i64, 5>",
            "right::Box<i64, 5>",
            "left::Box<bool, 5>",
            "left::Box<i64, 6>",
        ]
    );
    let Type::Named { arguments, .. } = &signature.parameters[0].ty else {
        panic!("a named application");
    };
    assert_eq!(
        canonical_argument(&program, &arguments[1]).as_deref(),
        Some("5")
    );
}

/// TYPE-10, TYPE-11: fixed lists use their evaluated size, growing
/// lists and tuples have their own identities, and writing a window's
/// minimum equal to its maximum is equivalent to leaving it out.
#[test]
fn canonical_keys_distinguish_composite_shapes() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn read(folded: list<i64, 1 + 1>, fixed: list<i64, 2>, growing: list<i64>,
        tupled: tuple<i64, i64>, omitted: rolling_window<i64, 2>,
        same: rolling_window<i64, 2, 2>, other: rolling_window<i64, 2, 1>) {}
fn generic<T>(value: list<T>) {}
"#,
    )]);
    let keys: Vec<_> = signature(&program, "m", "read")
        .parameters
        .iter()
        .map(|parameter| canonical(&program, &parameter.ty).expect("concrete type key"))
        .collect();
    assert_eq!(
        keys,
        [
            "list<i64, 2>",
            "list<i64, 2>",
            "list<i64>",
            "tuple<i64, i64>",
            "rolling_window<i64, 2>",
            "rolling_window<i64, 2>",
            "rolling_window<i64, 2, 1>",
        ]
    );
    let unresolved = &signature(&program, "m", "generic").parameters[0].ty;
    assert_eq!(canonical(&program, unresolved), None);
}

/// TYPE-3, TYPE-4: inheritance keeps a parent's ordered fields with
/// concrete types, including optionality, in each application.
#[test]
fn fields_follow_the_concrete_struct_identity() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Base<T> { value: T }
struct Row : Base<i64?> { enabled: bool }
struct Box<T> { value: T }
fn read(derived: Row, optional: Box<i64?>, required: Box<i64>) {}
"#,
    )]);
    let read = signature(&program, "m", "read");
    let fields = |index: usize| {
        fields_of(&program, &read.parameters[index].ty)
            .expect("fixture parameter is a struct")
            .into_iter()
            .map(|(member, ty)| (member.name.as_str(), ty))
            .collect::<Vec<_>>()
    };
    let integer = Type::Scalar(Scalar::I64);
    let optional = Type::Nullable(Box::new(integer.clone()));
    assert_eq!(
        fields(0),
        [
            ("value", optional.clone()),
            ("enabled", Type::Scalar(Scalar::Bool))
        ]
    );
    assert_eq!(fields(1), [("value", optional)]);
    assert_eq!(fields(2), [("value", integer)]);
    let module = program.module_index("m").expect("fixture module");
    let base = declaration(&program.modules[module], "Base");
    let row = declaration(&program.modules[module], "Row");
    assert!(inherited(&program, module, base));
    assert!(!inherited(&program, module, row));
}

/// TYPE-9, TIME-1: a whole value with child fields or fixed positions
/// needs all of them valid. An empty concrete struct publishes whole.
#[test]
fn whole_read_requirements_distinguish_temporal_shapes() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Empty {}
struct Data { value: i64 }
fn read(empty: Empty, data: Data, fixed: list<i64, 2>, growing: list<i64>,
        pair: tuple<i64, bool>, atom: atomic<Data>) {}
"#,
    )]);
    let read = signature(&program, "m", "read");
    let found: Vec<_> = read
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.name.as_str(),
                empty_struct(&program, &parameter.ty),
                read_whole_all_valid(&program, &parameter.ty),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("empty", true, false),
            ("data", false, true),
            ("fixed", false, true),
            ("growing", false, false),
            ("pair", false, true),
            ("atom", false, false),
        ]
    );
}

/// TYPE-6: recursion can end with an empty atomic list or a null field.
/// Reaching someone else's cycle does not make the owner recursive.
#[test]
fn self_holding_follows_lists_nullable_fields_and_other_structs() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Tree { children: atomic<list<Tree>> = [] }
struct Link { next: Link? }
struct Left { children: atomic<list<Right>> = [] }
struct Right { left: Left? }
struct Holder { first: Left? }
struct Box<T> { value: T }
fn read(link: Link, nested: tuple<Box<Link?>, list<Tree>, Link>, holder: Holder) {}
"#,
    )]);
    let module = program.module_index("m").unwrap();
    let decl = |name| (module, declaration(&program.modules[module], name));
    for name in ["Tree", "Link", "Left", "Right"] {
        assert!(holds_itself(&program, decl(name)), "{name}");
    }
    let args = &signature(&program, "m", "read").parameters;
    assert!(recursive_struct(&program, &args[0].ty));
    assert!(!recursive_struct(&program, &args[1].ty));
    assert!(!recursive_struct(&program, &args[2].ty));
    assert_eq!(
        structs_in(&args[1].ty),
        [decl("Box"), decl("Link"), decl("Tree"), decl("Link")]
    );
}

/// TYPE-3: substitute each parent's arguments before going up another level.
#[test]
fn ancestors_compose_two_levels_of_generic_arguments() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Base<T> { value: T }
abstract struct Mid<U> : Base<list<U>> {}
abstract struct Unused {}
struct Leaf<V> : Mid<V?> {}
fn read(leaf: Leaf<i64>, mid: Mid<i64?>, base: Base<list<i64?>>, other: Base<list<i64>>) {}
"#,
    )]);
    let module = program.module_index("m").unwrap();
    let decl = |name| (module, declaration(&program.modules[module], name));
    let parents = parent_structs(&program);
    // TYPE-3, GEN-39f: even an abstract struct without a known leaf
    // needs an abstract schema for incoming values.
    assert!(parents.contains(&decl("Unused")));
    assert!(inherited(&program, module, decl("Unused").1));
    assert!(parents.contains(&decl("Base")));
    assert!(parents.contains(&decl("Mid")));
    assert!(!parents.contains(&decl("Leaf")));
    assert_eq!(ancestors(&program, decl("Leaf")).len(), 2);
    let args = &signature(&program, "m", "read").parameters;
    let leaf = &args[0].ty;
    assert!(inherits(&program, leaf, &args[1].ty));
    assert!(inherits(&program, leaf, &args[2].ty));
    assert!(!inherits(&program, leaf, &args[3].ty));
}

/// TYPE-3, GEN-10d: lowering projects the same parent as the field reader.
#[test]
fn inferred_packs_give_the_parent_only_the_first_sequence() {
    let program = program(&[(
        "m.hgl",
        "module m
        abstract struct Base<...Ts> { left: tuple<...Ts> }
        struct Child<...As, ...Ps> : Base<...As> { right: tuple<...Ps> }
        const fn make() -> bool {
            let child = Child(left: (true,), right: (1, 1.5))
            return true
        }
        fn read(one: Base<bool>, two: Base<bool, i64>) {}
        ",
    )]);
    let unit = program.module("m").unwrap();
    let body = unit.bodies[declaration(unit, "make")].as_ref().unwrap();
    let child = &body
        .locals
        .iter()
        .find(|local| local.name == "child")
        .unwrap()
        .ty;
    let args = &signature(&program, "m", "read").parameters;
    assert!(inherits(&program, child, &args[0].ty));
    assert!(!inherits(&program, child, &args[1].ty));
}

/// TYPE-9, TYPE-11, TYPE-16: a window publishes an arrival, an atomic
/// publishes its whole payload, and a list publishes its own delta.
#[test]
fn nested_windows_and_atomics_keep_distinct_delta_properties() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Box<T> { value: T }
fn read(w: Box<rolling_window<i64, 3>>, a: Box<atomic<list<i64>>>, l: Box<list<i64>>,
        arrival: i64?, whole: list<i64>?, change: delta<list<i64>>?) {}
"#,
    )]);
    let args = &signature(&program, "m", "read").parameters;
    let [window, atomic, list, arrival, whole, change] = args.as_slice() else {
        panic!("three boxes and their delta property types");
    };
    assert!(holds_window(&window.ty));
    assert!(!holds_atomic(&window.ty));
    assert!(holds_atomic(&atomic.ty));
    assert!(!holds_window(&atomic.ty));
    assert!(!holds_window(&list.ty) && !holds_atomic(&list.ty));
    for (boxed, expected) in [(window, arrival), (atomic, whole), (list, change)] {
        let fields = fields_of(&program, &boxed.ty).unwrap();
        assert_eq!(property_type(&program, &fields[0].1), expected.ty);
    }
}

/// TYPE-25.1,2,9,10: a key's parts as positions of fields, a parent's first,
/// whatever order they are written in. A collection in a key goes by its own.
#[test]
fn a_key_goes_by_the_places_of_its_parts() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Asset { id: str }
struct Bond : Asset { rate: f64
    kind: i64 }
struct Leg { size: i64
    what: Bond? }
const fn read(a: set<Bond with key {.kind, type, .id}>, b: set<Leg with key {.what.kind}>,
        c: set<tuple<str, Bond? with key {.id}>>, d: set<dict<str, list<Bond with key {.id}>>>,
        e: set<set<Bond with key {.id}>>, f: set<str>) {}
"#,
    )]);
    let read = signature(&program, "m", "read");
    let by = |index: usize| {
        let Type::Set(element) = &read.parameters[index].ty else {
            panic!("a set");
        };
        (has_key_parts(element), key_by(&program, element).unwrap())
    };
    let parts = |actual, paths: &[&[usize]]| KeyBy::Parts {
        actual,
        paths: paths.iter().map(|path| path.to_vec()).collect(),
    };
    let inside = |by| KeyBy::Inside(Box::new(by));
    assert_eq!(by(0), (true, parts(true, &[&[0], &[2]])));
    assert_eq!(by(1), (true, parts(false, &[&[1, 2]])));
    assert_eq!(
        by(2),
        (
            true,
            KeyBy::Positions(vec![KeyBy::Whole, inside(parts(false, &[&[0]]))])
        )
    );
    assert_eq!(
        by(3),
        (
            true,
            KeyBy::Entries(Box::new(inside(parts(false, &[&[0]]))))
        )
    );
    assert_eq!(by(4), (false, KeyBy::Whole));
    assert_eq!(by(5), (false, KeyBy::Whole));
}

/// TYPE-25.7: a type parameter has a key's parts where it stands in a key of
/// the function, and is the plain struct in any other.
#[test]
fn an_argument_is_plain_where_its_parameter_is_no_key() {
    let program = program(&[(
        "m.hgl",
        r#"module m
struct Bond { id: str
    rate: f64 }
const fn given(held: set<Bond with key {.id}>) {}
const fn kept<T>(held: set<T>, item: T) {}
const fn listed<T>(items: list<T>, item: T) {}
const fn paired<K, V>(book: dict<tuple<str, K>, V>, value: V) {}
"#,
    )]);
    let Type::Set(keyed) = &signature(&program, "m", "given").parameters[0].ty else {
        panic!("a set");
    };
    let plain = keyed.without_key_parts();
    let given = Argument::Type((**keyed).clone());
    let types = |name: &str, count: usize| {
        plain_arguments(signature(&program, "m", name), &vec![given.clone(); count])
    };
    assert_eq!(types("kept", 1), std::slice::from_ref(&given));
    assert_eq!(types("listed", 1), [Argument::Type(plain.clone())]);
    assert_eq!(types("paired", 2), [given.clone(), Argument::Type(plain)]);
}
