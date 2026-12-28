//! How a field of an abstract parent widens the struct that another field
//! of a constructor decided, where one of them settles in the graph
//! instance (GEN-1c, GEN-2e, GEN-7, #2384).

use super::{NONE, body, instance_called_by, module};

/// GEN-1c, GEN-2e: a later field of an abstract parent widens what an
/// earlier one decided, also where that one settles in the graph instance.
#[test]
fn a_field_that_settles_late_is_widened_by_a_later_one() {
    for made in [
        "Pair(first: chosen, second: as_base())",
        "Pair(second: as_base(), first: chosen)",
    ] {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Pair<U> {{
    first: U
    second: U
}}
const fn as_base() -> Base => Child(count: 2)

fn wide<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ Child(count: 1) }}
    let pair = {made}
    return 0
}}

fn widened() -> i64 => wide(1)"#
        ));
        assert_eq!(checked.summary(), NONE, "{made}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        assert_eq!(instance.locals[2].ty.to_string(), "Pair<Base>", "{made}");
    }
}

/// GEN-1c, GEN-2e, GEN-7: a field whose type settles in the graph instance
/// widens what an earlier one decided, whichever is written first. Where it
/// does not, the parameter is what the earlier one decided.
#[test]
fn a_field_that_settles_late_widens_an_earlier_one() {
    for (chosen, made, result) in [
        (
            "as_base()",
            "Pair(second: chosen, first: Child(count: 1))",
            "Pair<Base>",
        ),
        (
            "as_base()",
            "Pair(first: Child(count: 1), second: chosen)",
            "Pair<Base>",
        ),
        (
            "Child(count: 2)",
            "Pair(first: Child(count: 1), second: chosen)",
            "Pair<Child>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: chosen, c: Child(count: 3))",
            "Three<Base>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: chosen, c: as_base())",
            "Three<Base>",
        ),
    ] {
        let source = |chosen: &str, made: &str| {
            format!(
                r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Other {{ count: i64 }}
struct Pair<U> {{
    first: U
    second: U
}}
struct Three<U> {{
    a: U
    b: U
    c: U
}}
const fn as_base() -> Base => Child(count: 2)

fn wide<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ {chosen} }}
    let made = {made}
    return 0
}}

fn widened() -> i64 => wide(1)"#
            )
        };
        let checked = module(&source(chosen, made));
        assert_eq!(
            checked.summary(),
            NONE,
            "{chosen} {made}: {}",
            checked.report
        );
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        assert_eq!(instance.locals[2].ty.to_string(), result, "{chosen} {made}");

        // A field that settles as an unrelated struct is still reported.
        let checked = module(&source("Other(count: 2)", made));
        assert!(
            checked.findings.len() == 1 && checked.findings[0].code == "type/type.mismatch",
            "{made}: {}",
            checked.report
        );
    }
}

/// GEN-1c, GEN-7, TYPE-5: while a later field can still widen the struct
/// that an earlier one decided, the others are read as that struct, and
/// again as the one the instance decides. A keyed literal takes its fields
/// from it, though a local has the name of one, and a constructor its
/// generic arguments.
#[test]
fn a_field_takes_the_struct_that_a_late_field_can_widen() {
    let found = |chosen: &str, made: &str| {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Other : Base {{}}
struct Box<V> : Base {{ value: V }}
struct Three<U> {{
    a: U
    b: U
    c: U
}}
struct NullableThree<U> {{
    a: U
    b: U?
    c: U
}}
const fn as_base() -> Base => Child(count: 2)
const fn as_box() -> Box<f64> => Box<f64>(count: 1, value: 1.5)
const fn no_box() -> Box<i64?> => Box<i64?>(count: 1, value: null)

fn wide<T>(const input: T, const outcome: result<i64, error>) -> i64 {{
    let count = 7
    let chosen = if predicate(input) {{ {chosen} }}
    let made = {made}
    return 0
}}

fn widened(const outcome: result<i64, error>) -> i64 => wide(1, outcome)"#
        ));
        let codes: Vec<String> = checked
            .findings
            .iter()
            .map(|finding| finding.code.clone())
            .collect();
        if !codes.is_empty() {
            return codes.join(" ");
        }
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        let mut made = instance.locals.iter().filter(|local| local.name == "made");
        made.next().unwrap().ty.to_string()
    };
    for (chosen, made, result) in [
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: {count: 3}, c: chosen)",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(c: chosen, b: {count: 3}, a: Child(count: 1))",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: chosen, c: {count: 3})",
            "Three<Child>",
        ),
        (
            "as_box()",
            "Three(a: as_box(), b: Box(count: 1, value: 1), c: chosen)",
            "Three<Box<f64>>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: Box(count: 1, value: 1), c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: Box(count: 1, value: \"x\"), c: chosen)",
            "Three<Base>",
        ),
        (
            "no_box()",
            "Three(a: no_box(), b: Box(count: 1, value: null), c: chosen)",
            "Three<Box<i64?>>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: Other(count: 3), c: chosen)",
            "Three<Base>",
        ),
        // CTRL-10: the value of a block with statements waits likewise.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n Other(count: n) }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(c: chosen, b: { let n = 3\n Other(count: n) }, a: Child(count: 1))",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: chosen, c: { let n = 3\n Other(count: n) })",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: { let n = 3\n Box(count: n, value: \"x\") }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_box()",
            "Three(a: as_box(), b: { let n = 3\n Box(count: n, value: 1) }, c: chosen)",
            "Three<Box<f64>>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n Other(count: n) }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n n }, c: chosen)",
            "type/type.mismatch",
        ),
        // GEN-2e: declared first, the literal decides, and is a dictionary.
        (
            "Child(count: 2)",
            "Three(b: Child(count: 1), a: {count: 3}, c: chosen)",
            "type/type.mismatch type/type.mismatch",
        ),
        // TYPE-3, CTRL-10: the wider struct is abstract, including
        // where a keyed literal takes it from the place of a block.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: {count: 3}, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "NullableThree(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        // ERR-3: guarding an ordinary result proves the success projection.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if is_ok(outcome) { {count: outcome.value} } else { {count: n} } }, c: chosen)",
            "type/struct.abstract type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(c: chosen, b: { let n = 3\n { let m = n\n {count: m} } }, a: Child(count: 1))",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: as_base())",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three<Base>(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: Other(count: 3), c: chosen)",
            "type/type.mismatch",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: 3, c: chosen)",
            "type/type.mismatch",
        ),
    ] {
        assert_eq!(found(chosen, made), result, "{chosen}: {made}");
    }
}
