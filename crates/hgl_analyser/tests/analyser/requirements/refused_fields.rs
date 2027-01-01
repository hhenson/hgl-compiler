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
        ("plain(R) -> bool", "Node", "`Node.zone` is a `timezone`"),
    ] {
        let message = unmet(&format!(
            "{plain}native const fn to_json<R>() -> str requires {requires}\n\
             const fn shown() -> str => to_json<{name}>()\n"
        ));
        let wanted = format!("the `requires` of `to_json` does not hold for this call: {field}");
        assert_eq!(message, wanted);
    }
}
