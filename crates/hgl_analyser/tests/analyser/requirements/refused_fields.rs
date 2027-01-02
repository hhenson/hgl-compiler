//! The field that a rejected call's `requires` is false of (GEN-3, GEN-10f,
//! GEN-10g), named in the message of `requires.unmet`. Part of [`super`].

use super::*;

/// What a line of CSV takes: flat fields.
const CSV: &str = "native const fn from_csv<R>(line: str) -> str\n\
    \x20   requires R in struct && each T in field_types(R) {\n\
    \x20       strip_null(T) in {i64, f64, bool, str, date, time, datetime, duration} || strip_null(T) in enum\n\
    \x20   }\n\
    enum Side { buy, sell }\n\
    struct Leg { price: f64 }\n\
    abstract struct Event { at: datetime }\n";

/// The message of the one finding in `source`, which is `requires.unmet`.
#[track_caller]
fn unmet(source: &str) -> String {
    let checked = module(source);
    let [found] = checked.findings.as_slice() else {
        panic!("one finding: {}", checked.report);
    };
    assert_eq!(
        found.code, "constraint/requires.unmet",
        "{}",
        checked.report
    );
    found.message.clone()
}

/// GEN-10f: the first field, in the order of the view, whose type the body of
/// the `each` is false of.
#[test]
fn a_false_each_names_the_first_field_it_is_false_of() {
    let flat = "struct Flat : Event {\n    side: Side\n    lots: i64?\n}\n\
        const fn read() -> str => from_csv<Flat>(\"x\")\n";
    let checked = module(&format!("{CSV}{flat}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (fields, field) in [
        ("legs: list<Leg>", "`Fill.legs` is a `list<Leg>`"),
        ("zone: timezone", "`Fill.zone` is a `timezone`"),
        (
            "side: Side\n    leg: Leg?\n    zone: timezone",
            "`Fill.leg` is a `Leg?`",
        ),
    ] {
        let message = unmet(&format!(
            "{CSV}struct Fill : Event {{\n    {fields}\n}}\n\
             const fn read() -> str => from_csv<Fill>(\"x\")\n"
        ));
        let wanted = format!("the `requires` of `from_csv` does not hold for this call: {field}");
        assert_eq!(message, wanted);
    }
    // GEN-10f (#6023): nullable `f64?` takes "an", matching `f64` and `i64?`.
    refused_for(
        "struct Root { x: f64? }\n",
        "R in struct && each T in field_types(R) { T == i64 }",
        "`Root.x` is an `f64?`",
    );
}

/// GEN-10f: a type that is no struct has no field, so the function alone is
/// named. So it is where no one conjunct is false of a field.
#[test]
fn a_condition_that_is_false_of_no_field_names_none() {
    let wanted = "the `requires` of `from_csv` does not hold for this call";
    let message = unmet(&format!(
        "{CSV}const fn read() -> str => from_csv<i64>(\"x\")\n"
    ));
    assert_eq!(message, wanted);
    let message = unmet(
        "struct Row { id: str }\n\
         const fn any_number<S>(value: S) -> i64 requires any T in field_types(S) { T == i64 } => 1\n\
         const fn read() -> i64 => any_number(Row(id: \"a\"))\n",
    );
    assert_eq!(
        message,
        "the `requires` of `any_number` does not hold for this call"
    );
}

/// GEN-10g: a requirement on an operator that recurses over `field_types` goes
/// through the one candidate that takes each type, to the one that none takes.
#[test]
fn a_recursing_requirement_names_the_field_at_depth() {
    let plain = "operator plain<T>(value: T) -> bool\n\
        impl const fn plain<T>(value: T) -> bool requires T in {i64, f64, str} => true\n\
        impl const fn plain<T>(value: T?) -> bool requires plain(T) -> bool => true\n\
        impl const fn plain<T>(value: list<T>) -> bool requires plain(T) -> bool => true\n\
        impl const fn plain<S>(value: S) -> bool\n\
        \x20   requires S in struct && each T in field_types(S) { plain(T) -> bool } => true\n\
        struct Good { price: f64 }\n\
        struct Leg {\n    price: f64\n    zone: timezone\n}\n\
        struct Node {\n    next: Node?\n    zone: timezone?\n}\n\
        struct Fill {\n    first: Good\n    legs: list<Leg>\n}\n";
    for (requires, name, field) in [
        (
            "each T in field_types(R) { plain(T) -> bool }",
            "Fill",
            "`Fill.legs[].zone` is a `timezone`",
        ),
        (
            "plain(R) -> bool",
            "Fill",
            "`Fill.legs[].zone` is a `timezone`",
        ),
        // The struct inside itself is refused for its other field.
        ("plain(R) -> bool", "Node", "`Node.zone` is a `timezone?`"),
    ] {
        let message = unmet(&format!(
            "{plain}native const fn to_json<R>() -> str requires {requires}\n\
             const fn shown() -> str => to_json<{name}>()\n"
        ));
        let wanted = format!("the `requires` of `to_json` does not hold for this call: {field}");
        assert_eq!(message, wanted);
    }
}

/// Asserts that a call with `Root` of `to_json`, which requires `requires` and
/// is declared with `declared`, is refused for `field`.
#[track_caller]
fn refused_for(declared: &str, requires: &str, field: &str) {
    let message = unmet(&format!(
        "{declared}native const fn to_json<R>() -> str requires {requires}\n\
         const fn shown() -> str => to_json<Root>()\n"
    ));
    let wanted = format!("the `requires` of `to_json` does not hold for this call: {field}");
    assert_eq!(message, wanted);
}

/// GEN-10f, GEN-10g: a candidate can take a part of the field's type apart, and
/// ask of the part. Two parts of one type are told by where they are written.
#[test]
fn the_path_follows_the_part_that_a_candidate_asks_of() {
    let each = "each T in field_types(R) { flat(T) -> bool }";
    let flat = "operator flat<T>(value: T) -> bool\n\
        operator number<T>(value: T) -> bool\n\
        impl const fn number(value: i64) -> bool => true\n";
    for (candidate, root, field) in [
        (
            "impl const fn flat<S>(value: list<S>) -> bool\n\
             \x20   requires each F in field_types(S) { F == i64 } => true\n\
             struct Leg { zone: timezone }\n",
            "legs: list<Leg>",
            "`Root.legs[].zone` is a `timezone`",
        ),
        // The view is of a struct that the candidate names, and takes.
        (
            "impl const fn flat(value: Leg) -> bool\n\
             \x20   requires each F in field_types(Leg) { F == i64 } => true\n\
             struct Leg { zone: timezone }\n",
            "leg: Leg",
            "`Root.leg.zone` is a `timezone`",
        ),
        (
            "impl const fn flat<K, V>(value: dict<K, V>) -> bool requires number(K) -> bool => true\n",
            "book: dict<str, str>",
            "`keys(Root.book)[]` is a `str`",
        ),
        (
            "impl const fn flat<K, V>(value: dict<K, V>) -> bool requires number(V) -> bool => true\n",
            "book: dict<str, str>",
            "`Root.book[]` is a `str`",
        ),
        (
            "impl const fn flat<A, B>(value: tuple<A, B>) -> bool requires number(B) -> bool => true\n",
            "pair: tuple<str, str>",
            "`Root.pair[1]` is a `str`",
        ),
    ] {
        let declared = format!("{flat}{candidate}struct Root {{ {root} }}\n");
        refused_for(&declared, each, field);
    }
}

/// GEN-10f, GEN-16: the message has the type of the field, and not the one that
/// an operand written of it asks of.
#[test]
fn the_message_has_the_fields_own_type() {
    let number = "operator number<T>(value: T) -> bool\n\
        impl const fn number(value: i64) -> bool => true\n";
    for (operand, root, field) in [
        ("T?", "id: i64", "`Root.id` is an `i64`"),
        ("strip_null(T)", "note: str?", "`Root.note` is a `str?`"),
        ("T", "note: str?", "`Root.note` is a `str?`"),
    ] {
        refused_for(
            &format!("{number}struct Root {{ {root} }}\n"),
            &format!("each T in field_types(R) {{ number({operand}) -> bool }}"),
            field,
        );
    }
}

/// GEN-10b, GEN-10f: an `any` that leaves a parameter with no value does not
/// keep the field of a false `each` from the message.
#[test]
fn a_parameter_left_open_does_not_hide_the_field() {
    let message = unmet(
        "struct Other { x: i64 }\n\
         struct Seen<S, const N: i64> requires each F in field_types(S) { F == str } && any T in field_types(S) { T == list<i64, N> } { value: S }\n\
         const fn number() -> i64 {\n    let c = Seen(value: Other(x: 1))\n    return 1\n}\n",
    );
    assert_eq!(
        message,
        "the `requires` of `Seen` does not hold for this application: `Other.x` is an `i64`"
    );
}

/// GEN-10g: the repeat is of one requirement. Another `each` over a struct that
/// is on the way already is no repeat.
#[test]
fn another_requirement_of_the_same_struct_is_no_repeat() {
    refused_for(
        "operator check<T>(value: T) -> bool\n\
         impl const fn check<S>(value: S?) -> bool\n\
         \x20   requires each U in field_types(S) { U == i64 } => true\n\
         struct Root { next: Root? }\n",
        "each T in field_types(R) { check(T) -> bool }",
        "`Root.next.next` is a `Root?`",
    );
}

/// GEN-10g, OPS-14: a requirement of two operands that are one field, as a
/// comparison's, is followed as one of a single operand is.
#[test]
fn two_operands_of_one_field_are_followed() {
    let declared = "operator paired<L, R>(lhs: L, rhs: R) -> bool\n\
        impl const fn paired(lhs: i64, rhs: i64) -> bool => true\n\
        impl const fn paired<S>(lhs: S, rhs: S) -> bool\n\
        \x20   requires S in struct && each T in field_types(S) { paired(T, T) -> bool } => true\n\
        struct Leg {\n    size: i64\n    zone: timezone\n}\n\
        struct Root { leg: Leg }\n";
    let field = "`Root.leg.zone` is a `timezone`";
    refused_for(declared, "paired(R, R) -> bool", field);
    let each = "each T in field_types(R) { paired(T, T) -> bool }";
    refused_for(declared, each, field);
}

/// GEN-13: the solver bounds the requirements of one operator, and no chain
/// through two. So a path through more of both than that is named to its end.
#[test]
fn a_long_path_is_named_to_its_end() {
    const LINKS: usize = 130;
    let mut declared = String::new();
    for (operator, other) in [("even", "odd"), ("odd", "even")] {
        declared.push_str(&format!(
            "operator {operator}<T>(value: T) -> bool\n\
             impl const fn {operator}<S>(value: S) -> bool\n\
             \x20   requires S in struct && each T in field_types(S) {{ {other}(T) -> bool }} => true\n"
        ));
    }
    declared.push_str("struct Root { next: Link1 }\n");
    for link in 1..LINKS {
        declared.push_str(&format!("struct Link{link} {{ next: Link{} }}\n", link + 1));
    }
    declared.push_str(&format!("struct Link{LINKS} {{ zone: timezone }}\n"));
    let field = format!("`Root{}.zone` is a `timezone`", ".next".repeat(LINKS));
    refused_for(&declared, "even(R) -> bool", &field);
}

/// GEN-10f (#6023): when an existential leaves a result generic parameter
/// unresolved, `pack_requires_rejects` still names the refused struct field.
#[test]
fn an_unresolved_existential_result_still_names_the_refused_field() {
    let header = "struct Fill {\n    id: i64\n    zone: timezone\n}\n\
        native const fn first_string<R, U>(row: R) -> U\n\
        \x20   requires R in struct\n\
        \x20       && each T in field_types(R) { T in {i64, str} }\n\
        \x20       && any F in field_types(R) { F == str && U == F }\n";
    let wanted =
        "the `requires` of `first_string` does not hold for this call: `Fill.zone` is a `timezone`";
    for body in [
        "const fn placed(row: Fill) -> i64 {\n    let x: str = first_string(row)\n    return 0\n}\n",
        "const fn unplaced(row: Fill) -> i64 {\n    let x = first_string(row)\n    return 0\n}\n",
    ] {
        assert_eq!(unmet(&format!("{header}{body}")), wanted);
    }
}
